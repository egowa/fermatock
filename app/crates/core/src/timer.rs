//! 타이머 상태 기계와 순환 카운터.
//!
//! - 남은 시간 = 세션 길이 − (Running이던 "깨어 있는 시간"의 합). 1초 tick을 세지 않는다(FR-T04).
//! - 완료는 상태가 아니라 한 번 일어나는 사건이다(P-01). 완료 순간 다음 모드의 Ready(또는 자동 시작이면
//!   Running)로 넘어가므로 같은 세션이 두 번 완료될 길이 없다.
//! - 모든 동작은 먼저 [`Timer::advance`]로 지금 시각까지의 완료·절전을 처리한 뒤에 적용한다.

use crate::settings::valid_user_length;
use crate::{Mode, Now, Settings, SettingsError, Status};

/// 절전 감지 안전망 기준: 두 관찰 사이 `boot − mono`가 이만큼 넘게 벌어지면 절전이 있었다고 보고
/// 일시정지한다(01 문서 2.2절 "기준 30초", D-04).
pub const SLEEP_GAP_MS: i64 = 30_000;
/// C3-(d): 마지막 집중 완료 후 이 시간을 넘겨 새 집중을 시작하면 순환을 새로 시작한다(D-03).
pub const CYCLE_IDLE_RESET_MS: i64 = 2 * 60 * 60 * 1000;
/// 한 번의 advance에서 이어서 처리할 완료의 최대 수(자동 시작이 켜진 채 오래 멈춘 경우의 안전장치).
const MAX_CHAIN: usize = 16;

/// Running일 때만 있는 실행 중 정보. 저장하지 않는다(재부팅하면 시계 기준이 바뀌므로 의미가 없다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunAnchor {
    /// 이 시점에 남은 시간이 `TimerState::remaining_ms`였다.
    pub anchor_mono_ms: i64,
    /// 마지막으로 본 시계 값(절전 감지용).
    pub seen_mono_ms: i64,
    pub seen_boot_ms: i64,
}

/// 저장되는 타이머 상태(`timer_state` 표 한 줄)와 실행 중 정보.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerState {
    pub mode: Mode,
    pub status: Status,
    /// 시작할 때 만든 세션 ID. Ready에는 없다. 완료 기록의 유일 키(중복 방지).
    pub session_id: Option<String>,
    /// 이 세션의 길이. 시작한 뒤에는 설정을 바꿔도 변하지 않는다(P-05).
    pub target_ms: i64,
    /// Ready·Paused: 남은 시간. Running: `run.anchor_mono_ms` 시점의 남은 시간.
    pub remaining_ms: i64,
    /// D-06 / P-07: 이번 세션만의 길이. Reset에는 유지, 완료·모드 전환 때 지운다.
    pub override_ms: Option<i64>,
    /// `:timer`(P-07, 6단계): 다음 집중 세션 한 번만의 길이. 집중이 준비되는 순간 `override_ms`로 옮겨 가고 지운다.
    pub next_focus_ms: Option<i64>,
    /// 순환 카운터(C1~C6).
    pub cycle_count: u32,
    /// 마지막 집중 완료 시각(UTC ms). C3-(d)에 쓴다.
    pub last_focus_completed_wall_ms: Option<i64>,
    /// 이번 세션을 기록할 할 일(D-02: 완료 순간에 선택된 할 일).
    pub selected_task: Option<i64>,
    /// 직전에 완료된 모드. 화면의 "집중 완료 · 짧은 휴식 준비" 문구용. 사용자가 다음 동작을 하면 지운다.
    pub last_completed: Option<Mode>,
    /// Running일 때만 `Some`.
    pub run: Option<RunAnchor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusRecord {
    pub session_id: String,
    pub task_id: Option<i64>,
    /// 세션 목표 길이(P-06). 일시정지 시간은 들어가지 않는다.
    pub duration_ms: i64,
    pub completed_at_wall_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCue {
    FocusDone,
    BreakDone,
}

/// 순환 카운터가 0이 된 이유(C3의 (a)~(d)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleReset {
    /// (a) 긴 휴식 완료
    LongBreakDone,
    /// (b) 간격에 도달한 채 새 집중 시작(긴 휴식을 건너뜀)
    SkippedLongBreak,
    /// (c) 사용자가 직접 초기화
    Manual,
    /// (d) 마지막 집중 완료 후 2시간 넘게 지나 새 집중 시작
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ready → Running. Paused에서는 재개와 같다.
    Start,
    Pause,
    Resume,
    /// Space: Ready → 시작, Running → 일시정지, Paused → 재개.
    Toggle,
    /// 진행 중 세션을 버리고 같은 모드의 Ready로. 기록 없음.
    Reset,
    /// 수동 모드 전환. 진행 중 세션은 버린다. 같은 모드면 아무 일도 없다.
    SwitchMode(Mode),
    /// 시간 경과 확인(완료·절전 감지). 깨어날 때마다 부른다.
    Tick,
    /// D-06: Ready에서 이번 세션 길이만 바꾼다(1~180분 정수).
    SetSessionLength(i64),
    /// `:timer`(P-07): 집중 준비 상태면 이번 세션 길이를, 아니면(집중 진행 중·일시정지, 휴식) 다음 집중 한 번의 길이를
    /// 정한다. 진행 중인 세션과 저장된 기본값은 바뀌지 않는다. `None`이면 정해 둔 "다음 집중"을 거둔다.
    SetNextFocusLength(Option<i64>),
    /// 설정 변경(검증 후 반영). 진행 중 세션의 길이는 바뀌지 않는다.
    UpdateSettings(Settings),
    /// C3-(c) 순환 표시를 눌러 직접 초기화.
    ResetCycle,
    /// 이번 세션을 기록할 할 일 선택·해제.
    SelectTask(Option<i64>),
    /// 할 일이 완료 처리되거나 삭제됨(D-02 규칙 4: 선택돼 있었다면 선택을 푼다).
    TaskUnavailable(i64),
    /// platform: 절전·최대절전 진입 통지 → 일시정지로 저장(D-04).
    SystemSuspend,
    /// platform: 절전 복귀 통지. 자동으로 재개하지 않는다(D-04).
    SystemResume,
    /// 명시적 종료 또는 Windows 종료·로그오프 통지: 일시정지로 저장(FR-P02).
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 상태를 즉시 저장한다(상태 전이). `RecordFocus`가 함께 있으면 같은 트랜잭션으로.
    SaveState,
    /// 완료 집중 기록 추가.
    RecordFocus(FocusRecord),
    /// 알림음. 저장 트랜잭션이 끝난 뒤 한 번 재생한다.
    Sound(SoundCue),
    /// 완료 사건(화면 문구, 트레이 아이콘 변경용).
    Completed {
        finished: Mode,
        next: Mode,
        auto_started: bool,
        session_id: String,
    },
    /// 절전 감지 안전망이 동작해 일시정지했다.
    SleepDetected {
        slept_ms: i64,
    },
    CycleReset(CycleReset),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejected {
    /// 길이 조정은 Ready에서만(D-06). Running·Paused에서는 다음 세션부터라고 안내한다.
    NotReady,
    InvalidLength(i64),
    InvalidSettings(SettingsError),
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Rejected::NotReady => f.write_str(crate::lang::pick(
                "진행 중인 세션의 길이는 바꿀 수 없습니다(준비 상태에서만)",
                "The length can only be changed before the session starts",
            )),
            Rejected::InvalidLength(ms) => f.write_str(&crate::tr!(
                "세션 길이는 1~180분 사이의 정수여야 합니다(받은 값 {} ms)",
                "A session must be a whole number from 1 to 180 minutes (got {} ms)",
                ms
            )),
            Rejected::InvalidSettings(e) => write!(f, "{}", e),
        }
    }
}

impl TimerState {
    /// 처음 실행: 집중 준비(AC-01).
    pub fn initial(settings: &Settings) -> TimerState {
        TimerState {
            mode: Mode::Focus,
            status: Status::Ready,
            session_id: None,
            target_ms: settings.focus_ms,
            remaining_ms: settings.focus_ms,
            override_ms: None,
            next_focus_ms: None,
            cycle_count: 0,
            last_focus_completed_wall_ms: None,
            selected_task: None,
            last_completed: None,
            run: None,
        }
    }

    /// 지금 남은 시간. Running 중에도 줄기만 하고 늘지 않는다: 시계가 마지막으로 본 값보다 뒤로 가면
    /// 마지막으로 본 값을 쓴다(실제 시계는 뒤로 가지 않지만 방어. 서비스도 시계를 단조로 맞춘다).
    pub fn remaining_at(&self, now: Now) -> i64 {
        match (self.status, self.run) {
            (Status::Running, Some(r)) => {
                let mono = now.mono_ms.max(r.seen_mono_ms);
                (self.remaining_ms - (mono - r.anchor_mono_ms).max(0)).max(0)
            }
            _ => self.remaining_ms,
        }
    }

    /// Running이면 완료 예정 시각(mono).
    pub fn deadline_mono(&self) -> Option<i64> {
        match (self.status, self.run) {
            (Status::Running, Some(r)) => Some(r.anchor_mono_ms + self.remaining_ms),
            _ => None,
        }
    }

    /// 저장할 모습: 남은 시간을 지금 값으로 고정하고 실행 중 정보를 뺀다. Running은 Running 그대로 저장한다
    /// (checkpoint). 다음 실행에서 Running이 보이면 비정상 종료였다는 뜻이다.
    pub fn checkpoint_view(&self, now: Now) -> TimerState {
        let mut s = self.clone();
        s.remaining_ms = self.remaining_at(now);
        s.run = None;
        s
    }

    /// 저장 파일에서 읽은 상태를 복원한다. 반환값의 bool은 "Running으로 저장돼 있었다"(비정상 종료 또는
    /// 종료 통지를 못 받음). 그런 세션은 마지막 checkpoint의 남은 시간으로 Paused 복원한다(D-04).
    pub fn restore(saved: TimerState, settings: &Settings) -> (TimerState, bool) {
        let mut s = saved;
        let was_running = s.status == Status::Running;
        s.run = None;
        if s.target_ms <= 0 {
            s.target_ms = s.override_ms.unwrap_or(settings.length(s.mode));
        }
        if s.override_ms.is_some_and(|ms| ms <= 0) {
            s.override_ms = None;
        }
        s.next_focus_ms = s.next_focus_ms.filter(|ms| valid_user_length(*ms));
        match s.status {
            Status::Running | Status::Paused if s.session_id.as_deref().is_some_and(|id| !id.is_empty()) => {
                s.status = Status::Paused;
                s.remaining_ms = s.remaining_ms.clamp(0, s.target_ms);
            }
            _ => {
                // Ready(또는 세션 ID가 없는 망가진 진행 상태): 설정이 바뀌었을 수 있으므로 지금 설정으로 맞춘다.
                s.status = Status::Ready;
                s.session_id = None;
                s.target_ms = s.override_ms.unwrap_or(settings.length(s.mode));
                s.remaining_ms = s.target_ms;
            }
        }
        (s, was_running)
    }
}

/// 상태 + 설정. `apply`는 입출력이 없는 순수 계산이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer {
    pub state: TimerState,
    pub settings: Settings,
}

struct Step<'a> {
    now: Now,
    id_seed: &'a str,
    ids_made: u32,
    effects: Vec<Effect>,
}

impl Step<'_> {
    fn new_id(&mut self) -> String {
        self.ids_made += 1;
        format!("{}-{}", self.id_seed, self.ids_made)
    }
    fn push(&mut self, e: Effect) {
        if e == Effect::SaveState && self.effects.contains(&Effect::SaveState) {
            return;
        }
        self.effects.push(e);
    }
}

impl Timer {
    pub fn new(settings: Settings) -> Timer {
        Timer { state: TimerState::initial(&settings), settings }
    }

    /// 동작 하나를 적용한다. `id_seed`는 이 호출에서 새 세션을 만들 때 쓸 고유 문자열(호출마다 달라야 한다).
    /// 거절되면 상태는 그대로다.
    pub fn apply(&mut self, action: Action, now: Now, id_seed: &str) -> Result<Vec<Effect>, Rejected> {
        let mut next = self.clone();
        let mut st = Step { now, id_seed, ids_made: 0, effects: Vec::new() };
        next.advance(&mut st);
        next.check(&action)?;
        next.act(action, &mut st);
        next.advance(&mut st);
        *self = next;
        Ok(st.effects)
    }

    /// 진행 중인 **집중**을 버리는 동작이면 화면이 한 번 확인한다(01 문서 1.7절, P-03).
    /// 휴식과 Ready는 확인하지 않는다.
    pub fn needs_confirmation(&self, action: &Action) -> bool {
        let s = &self.state;
        if s.mode != Mode::Focus || s.status == Status::Ready {
            return false;
        }
        match action {
            Action::Reset => true,
            Action::SwitchMode(m) => *m != s.mode,
            _ => false,
        }
    }

    pub fn remaining_at(&self, now: Now) -> i64 {
        self.state.remaining_at(now)
    }

    fn check(&self, action: &Action) -> Result<(), Rejected> {
        match action {
            Action::SetSessionLength(ms) => {
                if self.state.status != Status::Ready {
                    Err(Rejected::NotReady)
                } else if !valid_user_length(*ms) {
                    Err(Rejected::InvalidLength(*ms))
                } else {
                    Ok(())
                }
            }
            Action::SetNextFocusLength(Some(ms)) if !valid_user_length(*ms) => Err(Rejected::InvalidLength(*ms)),
            Action::UpdateSettings(s) => s.validate().map_err(Rejected::InvalidSettings),
            _ => Ok(()),
        }
    }

    fn act(&mut self, action: Action, st: &mut Step) {
        let now = st.now;
        match action {
            Action::Start => match self.state.status {
                Status::Ready => self.start_new_session(st, now.mono_ms, now.wall_ms),
                Status::Paused => self.resume(st),
                Status::Running => {}
            },
            Action::Pause => {
                if self.state.status == Status::Running {
                    self.pause(st)
                }
            }
            Action::Resume => {
                if self.state.status == Status::Paused {
                    self.resume(st)
                }
            }
            Action::Toggle => match self.state.status {
                Status::Ready => self.start_new_session(st, now.mono_ms, now.wall_ms),
                Status::Running => self.pause(st),
                Status::Paused => self.resume(st),
            },
            Action::Reset => {
                if self.state.status != Status::Ready {
                    // P-07: 임시 길이는 유지한 채 처음으로.
                    self.enter_ready(self.state.mode, true);
                    st.push(Effect::SaveState);
                }
            }
            Action::SwitchMode(m) => {
                if m != self.state.mode {
                    // C4: 수동 전환은 카운터를 바꾸지 않는다.
                    self.enter_ready(m, false);
                    st.push(Effect::SaveState);
                }
            }
            Action::Tick => {}
            Action::SetSessionLength(ms) => {
                let s = &mut self.state;
                s.override_ms = if ms == self.settings.length(s.mode) { None } else { Some(ms) };
                s.target_ms = ms;
                s.remaining_ms = ms;
                st.push(Effect::SaveState);
            }
            Action::SetNextFocusLength(ms) => {
                let default = self.settings.focus_ms;
                let s = &mut self.state;
                match ms {
                    Some(ms) if s.mode == Mode::Focus && s.status == Status::Ready => {
                        s.override_ms = Some(ms).filter(|ms| *ms != default);
                        s.next_focus_ms = None;
                        s.target_ms = ms;
                        s.remaining_ms = ms;
                    }
                    _ => s.next_focus_ms = ms.filter(|ms| *ms != default),
                }
                st.push(Effect::SaveState);
            }
            Action::UpdateSettings(new) => {
                // C5: 간격을 바꿔도 cycle_count는 그대로, 다음 C2 판단부터 새 값.
                self.settings = new;
                let s = &mut self.state;
                if s.status == Status::Ready && s.override_ms.is_none() {
                    s.target_ms = self.settings.length(s.mode);
                    s.remaining_ms = s.target_ms;
                }
                st.push(Effect::SaveState);
            }
            Action::ResetCycle => {
                if self.state.cycle_count != 0 {
                    self.state.cycle_count = 0;
                    st.push(Effect::CycleReset(CycleReset::Manual));
                }
                st.push(Effect::SaveState);
            }
            Action::SelectTask(t) => {
                if self.state.selected_task != t {
                    self.state.selected_task = t;
                    st.push(Effect::SaveState);
                }
            }
            Action::TaskUnavailable(id) => {
                if self.state.selected_task == Some(id) {
                    self.state.selected_task = None;
                    st.push(Effect::SaveState);
                }
            }
            Action::SystemSuspend | Action::Shutdown => {
                if self.state.status == Status::Running {
                    self.pause(st);
                }
                st.push(Effect::SaveState);
            }
            Action::SystemResume => {}
        }
    }

    /// 지금 시각까지 일어난 일을 처리한다: 완료(자동 시작이면 이어서), 그다음 절전 감지.
    fn advance(&mut self, st: &mut Step) {
        let Some(run) = self.state.run.filter(|_| self.state.status == Status::Running) else {
            return;
        };
        // 시계가 마지막으로 본 값보다 뒤로 가면 마지막 값을 쓴다.
        if st.now.mono_ms < run.seen_mono_ms {
            st.now.mono_ms = run.seen_mono_ms;
        }
        if st.now.boot_ms < run.seen_boot_ms {
            st.now.boot_ms = run.seen_boot_ms;
        }
        let now = st.now;
        // 마지막 관찰 이후 절전한 시간(절전 포함 시계 − 절전 제외 시계). 벽시계를 쓰지 않으므로
        // 사용자가 시스템 시각을 바꿔도 잘못 감지하지 않는다.
        let slept = (now.boot_ms - run.seen_boot_ms) - (now.mono_ms - run.seen_mono_ms);

        let mut chain = 0;
        while self.state.status == Status::Running && self.state.remaining_at(now) == 0 && chain < MAX_CHAIN {
            self.complete(st);
            chain += 1;
        }

        if self.state.status == Status::Running {
            if slept > SLEEP_GAP_MS {
                // 절전 통지를 못 받은 경우의 안전망. 남은 시간은 이미 절전을 빼고 계산돼 있다.
                self.pause(st);
                st.push(Effect::SleepDetected { slept_ms: slept });
            } else if let Some(r) = self.state.run.as_mut() {
                r.seen_mono_ms = now.mono_ms;
                r.seen_boot_ms = now.boot_ms;
            }
        }
    }

    /// 완료 사건. 기록 추가 + 카운터 + 다음 모드를 한 묶음의 효과로 낸다(저장은 한 트랜잭션).
    fn complete(&mut self, st: &mut Step) {
        let now = st.now;
        let run = self.state.run.expect("Running에는 run이 있다");
        // 실제로 끝난 순간. tick이 늦게 와도 이 시각을 기준으로 삼아 오차가 쌓이지 않는다(AC-12).
        let end_mono = run.anchor_mono_ms + self.state.remaining_ms;
        let end_wall = now.wall_ms - (now.mono_ms - end_mono).max(0);
        let finished = self.state.mode;
        let session_id = self.state.session_id.take().unwrap_or_default();

        match finished {
            Mode::Focus => {
                st.push(Effect::RecordFocus(FocusRecord {
                    session_id: session_id.clone(),
                    task_id: self.state.selected_task,
                    duration_ms: self.state.target_ms,
                    completed_at_wall_ms: end_wall,
                }));
                self.state.cycle_count += 1; // C1
                self.state.last_focus_completed_wall_ms = Some(end_wall);
            }
            Mode::ShortBreak => {} // C4: 짧은 휴식 완료는 카운터와 무관
            Mode::LongBreak => {
                if self.state.cycle_count != 0 {
                    st.push(Effect::CycleReset(CycleReset::LongBreakDone)); // C3-(a)
                }
                self.state.cycle_count = 0;
            }
        }

        // C2: 집중 완료 직후 휴식 종류를 정한다.
        let next = match finished {
            Mode::Focus if self.state.cycle_count >= self.settings.long_break_interval => Mode::LongBreak,
            Mode::Focus => Mode::ShortBreak,
            _ => Mode::Focus,
        };
        self.enter_ready(next, false);
        let auto = self.settings.auto_start(next);
        if auto {
            self.start_new_session(st, end_mono, end_wall);
        }
        self.state.last_completed = Some(finished);
        st.push(Effect::SaveState);
        st.push(Effect::Sound(if finished == Mode::Focus { SoundCue::FocusDone } else { SoundCue::BreakDone }));
        st.push(Effect::Completed { finished, next, auto_started: auto, session_id });
    }

    fn start_new_session(&mut self, st: &mut Step, anchor_mono: i64, start_wall: i64) {
        let interval = self.settings.long_break_interval;
        let s = &mut self.state;
        if s.mode == Mode::Focus && s.cycle_count > 0 {
            if s.cycle_count >= interval {
                s.cycle_count = 0; // C3-(b)
                st.effects.push(Effect::CycleReset(CycleReset::SkippedLongBreak));
            } else if s.last_focus_completed_wall_ms.is_some_and(|t| start_wall - t > CYCLE_IDLE_RESET_MS) {
                s.cycle_count = 0; // C3-(d)
                st.effects.push(Effect::CycleReset(CycleReset::Idle));
            }
        }
        let id = st.new_id();
        let s = &mut self.state;
        s.session_id = Some(id);
        s.remaining_ms = s.target_ms;
        s.status = Status::Running;
        s.last_completed = None;
        s.run = Some(RunAnchor { anchor_mono_ms: anchor_mono, seen_mono_ms: st.now.mono_ms, seen_boot_ms: st.now.boot_ms });
        st.push(Effect::SaveState);
    }

    fn pause(&mut self, st: &mut Step) {
        let s = &mut self.state;
        s.remaining_ms = s.remaining_at(st.now);
        s.run = None;
        s.status = Status::Paused;
        st.push(Effect::SaveState);
    }

    fn resume(&mut self, st: &mut Step) {
        let now = st.now;
        let s = &mut self.state;
        s.status = Status::Running;
        s.last_completed = None;
        s.run = Some(RunAnchor { anchor_mono_ms: now.mono_ms, seen_mono_ms: now.mono_ms, seen_boot_ms: now.boot_ms });
        st.push(Effect::SaveState);
    }

    fn enter_ready(&mut self, mode: Mode, keep_override: bool) {
        let s = &mut self.state;
        s.mode = mode;
        s.status = Status::Ready;
        s.session_id = None;
        s.run = None;
        if !keep_override {
            s.override_ms = None;
        }
        // `:timer`로 정해 둔 길이는 다음에 준비되는 집중 한 번에 쓴다(초기화해 다시 준비된 집중도 "다음 집중"이다).
        if mode == Mode::Focus {
            if let Some(ms) = s.next_focus_ms.take() {
                s.override_ms = Some(ms).filter(|ms| *ms != self.settings.focus_ms);
            }
        }
        s.target_ms = s.override_ms.unwrap_or(self.settings.length(mode));
        s.remaining_ms = s.target_ms;
        s.last_completed = None;
    }
}
