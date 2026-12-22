//! Takt 타이머 서비스: 프로세스에 하나(03 문서 1절의 가운데 상자).
//!
//! core(규칙)와 store(저장)를 묶는다. 화면·트레이·명령줄은 모두 이 서비스에 [`Action`]을 보내고
//! [`Snapshot`]을 읽기만 한다. 그래서 창이 몇 개든 타이머는 하나다(FR-T02, NFR-02).
//!
//! 저장 시점
//! - 상태 전이(시작·일시정지·재개·초기화·모드 전환·완료·설정)는 그 즉시 저장한다.
//! - Running 중에는 `checkpoint_every_ms`(기본 30초)마다 남은 시간을 저장한다(D-04).
//! - 완료는 "기록 + 다음 상태(카운터 포함)"를 한 트랜잭션으로 커밋한 뒤에 소리 사건을 낸다.
//!
//! 깨어나는 때: [`Service::next_wake_mono`]가 알려 준다(완료 예정 시각과 다음 checkpoint 중 이른 것).
//! 초마다 깨어날 필요가 없다. 화면이 보일 때만 화면 쪽이 초 단위로 다시 그린다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use takt_core::timer::CycleReset;
use takt_core::{tr, Action, Effect, FocusRecord, Mode, Now, Rejected, Settings, SoundCue, Status, Timer, TimerState};
use takt_store::{OpenReport, Store, StoreError};

pub use takt_core;
pub use takt_store;

/// Running 중 checkpoint 주기(D-04: 30초).
pub const CHECKPOINT_EVERY_MS: i64 = 30_000;

pub use takt_core::Clock;

/// 시험용 가상 시계. 복제해도 같은 시각을 공유한다.
#[derive(Clone, Default)]
pub struct ManualClock(Arc<Mutex<Now>>);

impl ManualClock {
    pub fn new(start: Now) -> ManualClock {
        ManualClock(Arc::new(Mutex::new(start)))
    }
    /// 깨어 있는 시간이 흐른다.
    pub fn advance(&self, ms: i64) {
        let mut n = self.0.lock().unwrap();
        n.mono_ms += ms;
        n.boot_ms += ms;
        n.wall_ms += ms;
    }
    /// 절전(절전 제외 시계는 멈춤).
    pub fn sleep(&self, ms: i64) {
        let mut n = self.0.lock().unwrap();
        n.boot_ms += ms;
        n.wall_ms += ms;
    }
    pub fn set(&self, now: Now) {
        *self.0.lock().unwrap() = now;
    }
    pub fn get(&self) -> Now {
        *self.0.lock().unwrap()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Now {
        self.get()
    }
}

/// 화면·트레이·명령줄에 알릴 사건.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Completed {
        finished: Mode,
        next: Mode,
        auto_started: bool,
    },
    /// 알림음. 완료 기록이 커밋된 뒤에만 나온다. 세션당 한 번.
    Sound(SoundCue),
    SleepDetected {
        slept_ms: i64,
    },
    CycleReset(CycleReset),
    /// 저장에 실패했다(무음 실패 금지, NFR-02). 완료 기록은 메모리에 남겨 두고 다음 저장 때 다시 넣는다.
    StoreError(String),
}

#[derive(Debug)]
pub enum ServiceError {
    Rejected(Rejected),
    Store(StoreError),
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceError::Rejected(r) => write!(f, "{}", r),
            ServiceError::Store(e) => write!(f, "{}", e),
        }
    }
}
impl std::error::Error for ServiceError {}
impl From<Rejected> for ServiceError {
    fn from(r: Rejected) -> Self {
        ServiceError::Rejected(r)
    }
}
impl From<StoreError> for ServiceError {
    fn from(e: StoreError) -> Self {
        ServiceError::Store(e)
    }
}

/// 화면이 그리는 데 필요한 모든 것.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: Mode,
    pub status: Status,
    pub remaining_ms: i64,
    pub target_ms: i64,
    pub override_ms: Option<i64>,
    pub next_focus_ms: Option<i64>,
    pub cycle_count: u32,
    pub long_break_interval: u32,
    pub selected_task: Option<i64>,
    pub last_completed: Option<Mode>,
    pub session_id: Option<String>,
    pub store_error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub checkpoint_every_ms: Option<i64>,
    /// 하루 한 번 백업: (백업 폴더, 오늘 현지 날짜 `YYYY-MM-DD`).
    pub backup: Option<(PathBuf, String)>,
}

/// 열 때 알게 된 것(화면이 한 번 알린다).
#[derive(Clone, Debug, Default)]
pub struct OpenInfo {
    pub report: OpenReport,
    /// Running으로 저장돼 있었다 → 비정상 종료(또는 종료 통지 없음)였고 Paused로 복원했다.
    pub recovered_from_running: bool,
    pub backup_made: Option<PathBuf>,
    pub backup_error: Option<String>,
}

struct IdGen {
    base: String,
    n: u64,
}

impl IdGen {
    fn new(wall_ms: i64) -> IdGen {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_i64(wall_ms);
        h.write_u32(std::process::id());
        IdGen { base: format!("{:x}-{:x}-{:016x}", wall_ms, std::process::id(), h.finish()), n: 0 }
    }
    fn next(&mut self) -> String {
        self.n += 1;
        format!("{}-{:x}", self.base, self.n)
    }
}

pub struct Service<C: Clock> {
    clock: C,
    store: Store,
    timer: Timer,
    last_now: Now,
    last_save_mono: i64,
    checkpoint_every_ms: i64,
    ids: IdGen,
    pending_records: Vec<FocusRecord>,
    store_error: Option<String>,
    open_info: OpenInfo,
}

impl<C: Clock> Service<C> {
    /// 저장 파일을 열고 마지막 상태를 복원한다.
    pub fn open(path: &Path, clock: C, opts: Options) -> Result<Service<C>, StoreError> {
        let (mut store, report) = Store::open(path)?;
        let settings = store.load_settings()?;
        let (state, recovered) = match store.load_timer()? {
            Some(saved) => TimerState::restore(saved, &settings),
            None => (TimerState::initial(&settings), false),
        };
        let now = clock.now();
        // 복원한 모습을 곧바로 저장한다(Running으로 남아 있지 않게, 처음 실행이면 첫 줄을 만든다).
        store.save_timer(&state)?;
        let mut info = OpenInfo { report, recovered_from_running: recovered, ..Default::default() };
        // 손상 파일을 격리하고 새로 시작한 때는 백업하지 않는다. 빈 새 파일의 백업이 멀쩡한 옛 백업을
        // 밀어내면 "백업에서 되살리기"를 할 수 없게 된다.
        if let (Some((dir, today)), None) = (&opts.backup, &info.report.quarantined) {
            match store.backup_if_due(dir, today, takt_store::BACKUPS_TO_KEEP) {
                Ok(made) => info.backup_made = made,
                Err(e) => info.backup_error = Some(e.to_string()),
            }
        }
        Ok(Service {
            clock,
            store,
            timer: Timer { state, settings },
            last_now: now,
            last_save_mono: now.mono_ms,
            checkpoint_every_ms: opts.checkpoint_every_ms.unwrap_or(CHECKPOINT_EVERY_MS).max(1),
            ids: IdGen::new(now.wall_ms),
            pending_records: Vec::new(),
            store_error: None,
            open_info: info,
        })
    }

    pub fn open_info(&self) -> &OpenInfo {
        &self.open_info
    }

    /// 시계를 읽는다. 혹시 뒤로 가도 앞서 읽은 값보다 작게 내놓지 않는다(벽시계는 그대로 둔다).
    pub fn now(&mut self) -> Now {
        let n = self.clock.now();
        self.last_now =
            Now { mono_ms: n.mono_ms.max(self.last_now.mono_ms), boot_ms: n.boot_ms.max(self.last_now.boot_ms), wall_ms: n.wall_ms };
        self.last_now
    }

    /// 동작을 적용하고 사건 목록을 돌려준다. 거절되면 아무것도 바뀌지 않는다.
    pub fn dispatch(&mut self, action: Action) -> Result<Vec<Event>, Rejected> {
        let now = self.now();
        let seed = self.ids.next();
        let settings_change = match &action {
            Action::UpdateSettings(s) => Some(s.clone()),
            _ => None,
        };
        let effects = self.timer.apply(action, now, &seed)?;
        let mut events = Vec::new();
        if let Some(s) = settings_change {
            if let Err(e) = self.store.save_settings(&s) {
                self.note_store_error(e, &mut events);
            }
        }
        self.handle(effects, now, &mut events);
        Ok(events)
    }

    /// 깨어날 때 부른다: 완료·절전 감지, 그리고 checkpoint 시각이 됐으면 저장.
    pub fn tick(&mut self) -> Vec<Event> {
        let mut events = self.dispatch(Action::Tick).unwrap_or_default();
        let now = self.last_now;
        if self.timer.state.status == Status::Running && now.mono_ms - self.last_save_mono >= self.checkpoint_every_ms {
            self.save(now, Vec::new(), &mut events);
        }
        events
    }

    /// 명시적 종료·Windows 종료: 일시정지로 저장(FR-P02).
    pub fn shutdown(&mut self) -> Vec<Event> {
        self.dispatch(Action::Shutdown).unwrap_or_default()
    }

    /// 다음에 깨어나야 할 시각(mono). Running이 아니면 깨어날 일이 없다.
    pub fn next_wake_mono(&self) -> Option<i64> {
        let deadline = self.timer.state.deadline_mono()?;
        Some(deadline.min(self.last_save_mono + self.checkpoint_every_ms))
    }

    pub fn snapshot(&mut self) -> Snapshot {
        let now = self.now();
        let s = &self.timer.state;
        Snapshot {
            mode: s.mode,
            status: s.status,
            remaining_ms: s.remaining_at(now),
            target_ms: s.target_ms,
            override_ms: s.override_ms,
            next_focus_ms: s.next_focus_ms,
            cycle_count: s.cycle_count,
            long_break_interval: self.timer.settings.long_break_interval,
            selected_task: s.selected_task,
            last_completed: s.last_completed,
            session_id: s.session_id.clone(),
            store_error: self.store_error.clone(),
        }
    }

    pub fn needs_confirmation(&self, action: &Action) -> bool {
        self.timer.needs_confirmation(action)
    }

    pub fn settings(&self) -> &Settings {
        &self.timer.settings
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// 할 일 추가·이름 바꾸기·순서·기록 할당처럼 타이머 상태와 무관한 저장 작업용.
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    /// 개발용: 검증 없이 설정을 바꾼다(명령줄 실행기의 초 단위 세션). 화면에서는 쓰지 않는다.
    pub fn set_settings_unchecked(&mut self, s: Settings) -> Result<(), StoreError> {
        self.store.save_settings(&s)?;
        self.timer.settings = s;
        let st = &mut self.timer.state;
        if st.status == Status::Ready && st.override_ms.is_none() {
            st.target_ms = self.timer.settings.length(st.mode);
            st.remaining_ms = st.target_ms;
        }
        let view = self.timer.state.clone();
        self.store.save_timer(&view)
    }

    // ---- 할 일과 타이머가 맞물리는 동작(D-02) ----

    /// 이번 세션을 기록할 할 일 선택. 삭제됐거나 완료된 할 일은 고를 수 없다.
    pub fn select_task(&mut self, task: Option<i64>) -> Result<Vec<Event>, ServiceError> {
        if let Some(id) = task {
            if !self.store.task_is_selectable(id)? {
                return Err(StoreError::Invalid(tr!(
                    "할 일 {}은(는) 고를 수 없습니다(없음·삭제·완료)",
                    "Task {} can't be selected (missing, deleted or done)",
                    id
                )).into());
            }
        }
        Ok(self.dispatch(Action::SelectTask(task))?)
    }

    /// 할 일 완료 처리. 선택돼 있었다면 선택이 풀린다(D-02 규칙 4).
    pub fn set_task_done(&mut self, id: i64, done: bool) -> Result<Vec<Event>, ServiceError> {
        let wall = self.now().wall_ms;
        self.store.set_task_done(id, done, wall)?;
        Ok(if done { self.dispatch(Action::TaskUnavailable(id))? } else { Vec::new() })
    }

    /// 할 일 삭제(실행 취소 가능). 선택돼 있었다면 선택이 풀린다.
    pub fn delete_task(&mut self, id: i64) -> Result<Vec<Event>, ServiceError> {
        let wall = self.now().wall_ms;
        self.store.delete_task(id, wall)?;
        Ok(self.dispatch(Action::TaskUnavailable(id))?)
    }

    fn handle(&mut self, effects: Vec<Effect>, now: Now, events: &mut Vec<Event>) {
        let mut records = Vec::new();
        let mut save = false;
        let mut after_save = Vec::new();
        for e in effects {
            match e {
                Effect::SaveState => save = true,
                Effect::RecordFocus(r) => records.push(r),
                Effect::Sound(c) => after_save.push(Event::Sound(c)),
                Effect::Completed { finished, next, auto_started, .. } => {
                    after_save.push(Event::Completed { finished, next, auto_started })
                }
                Effect::SleepDetected { slept_ms } => after_save.push(Event::SleepDetected { slept_ms }),
                Effect::CycleReset(r) => after_save.push(Event::CycleReset(r)),
            }
        }
        if save || !records.is_empty() {
            self.save(now, records, events);
        }
        // 소리와 완료 사건은 저장(커밋) 뒤에.
        events.extend(after_save);
    }

    fn save(&mut self, now: Now, new_records: Vec<FocusRecord>, events: &mut Vec<Event>) {
        let view = self.timer.state.checkpoint_view(now);
        let mut records = std::mem::take(&mut self.pending_records);
        records.extend(new_records);
        let result =
            if records.is_empty() { self.store.save_timer(&view) } else { self.store.commit_completion(&records, &view).map(|_| ()) };
        match result {
            Ok(()) => {
                self.last_save_mono = now.mono_ms;
                self.store_error = None;
            }
            Err(e) => {
                // 기록을 잃지 않도록 메모리에 두고 다음 저장 때 다시 넣는다(세션 ID가 유일 키라 중복은 없다).
                self.pending_records = records;
                self.note_store_error(e, events);
            }
        }
    }

    fn note_store_error(&mut self, e: StoreError, events: &mut Vec<Event>) {
        let msg = e.to_string();
        self.store_error = Some(msg.clone());
        events.push(Event::StoreError(msg));
    }
}
