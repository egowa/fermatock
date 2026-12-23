//! The timer state machine and the cycle counter.
//!
//! - Remaining time = session length − (the sum of "awake time" spent Running). One-second ticks are not counted.
//! - Completion is not a state but an event that happens once (P-01). At the moment of completion the timer moves to
//!   Ready in the next mode (or Running, with auto-start), so the same session cannot complete twice.
//! - Every action is applied only after [`Timer::advance`] has handled completions and sleep up to the current time.

use crate::settings::valid_user_length;
use crate::{Mode, Now, Settings, SettingsError, Status};

/// Threshold of the safety net for detecting sleep: when `boot − mono` grows by more than this between two observations,
/// the timer assumes the system slept and pauses (the 30-second threshold in docs/behavior.md, D-04).
pub const SLEEP_GAP_MS: i64 = 30_000;
/// C3-(d): starting a new focus session more than this long after the last finished focus session starts a new cycle (D-03).
pub const CYCLE_IDLE_RESET_MS: i64 = 2 * 60 * 60 * 1000;
/// The most completions handled in a row by one advance (a safeguard for a long stop with auto-start on).
const MAX_CHAIN: usize = 16;

/// Run-time information that exists only while Running. It is not saved (after a reboot the clocks start over, so it would mean nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunAnchor {
    /// At this point in time the remaining time was `TimerState::remaining_ms`.
    pub anchor_mono_ms: i64,
    /// The clock values last seen (for detecting sleep).
    pub seen_mono_ms: i64,
    pub seen_boot_ms: i64,
}

/// The saved timer state (the single row of the `timer_state` table) plus the run-time information.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerState {
    pub mode: Mode,
    pub status: Status,
    /// The session ID created at start. Ready has none. It is the unique key of the session record (prevents duplicates).
    pub session_id: Option<String>,
    /// The length of this session. Once started, it does not change even if the settings change (P-05).
    pub target_ms: i64,
    /// Ready, Paused: the remaining time. Running: the remaining time at `run.anchor_mono_ms`.
    pub remaining_ms: i64,
    /// D-06 / P-07: a length for this session only. Kept on Reset, cleared on completion and on a mode switch.
    pub override_ms: Option<i64>,
    /// `:timer` (P-07): a length for the next focus session only. The moment Focus becomes ready it moves to `override_ms` and is cleared.
    pub next_focus_ms: Option<i64>,
    /// The cycle counter (C1 to C6).
    pub cycle_count: u32,
    /// When the last focus session finished (UTC ms). Used by C3-(d).
    pub last_focus_completed_wall_ms: Option<i64>,
    /// The task this session is recorded under (D-02: the task selected at the moment of completion).
    pub selected_task: Option<i64>,
    /// The mode that just finished. For the "Focus done · Short break ready" text in the interface. Cleared on the user's next action.
    pub last_completed: Option<Mode>,
    /// `Some` only while Running.
    pub run: Option<RunAnchor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusRecord {
    pub session_id: String,
    pub task_id: Option<i64>,
    /// The target length of the session (P-06). Paused time is not included.
    pub duration_ms: i64,
    pub completed_at_wall_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCue {
    FocusDone,
    BreakDone,
}

/// Why the cycle counter became 0 ((a) to (d) of C3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleReset {
    /// (a) A long break finished
    LongBreakDone,
    /// (b) A new focus session started with the interval reached (the long break was skipped)
    SkippedLongBreak,
    /// (c) The user reset it by hand
    Manual,
    /// (d) A new focus session started more than 2 hours after the last finished focus session
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ready → Running. From Paused it is the same as resume.
    Start,
    Pause,
    Resume,
    /// Space: Ready → start, Running → pause, Paused → resume.
    Toggle,
    /// Discards the session in progress and goes to Ready in the same mode. No record.
    Reset,
    /// Manual mode switch. The session in progress is discarded. Nothing happens if the mode is the same.
    SwitchMode(Mode),
    /// Checks the passage of time (completion, sleep detection). Called on every wake-up.
    Tick,
    /// D-06: in Ready, changes the length of this session only (a whole number of minutes from 1 to 180).
    SetSessionLength(i64),
    /// `:timer` (P-07): sets the length of this session when Focus is ready, and otherwise (Focus running or paused, a break)
    /// the length of the next focus session only. The session in progress and the saved default do not change. `None` withdraws
    /// the "next focus" length that was set.
    SetNextFocusLength(Option<i64>),
    /// Settings change (applied after validation). The length of the session in progress does not change.
    UpdateSettings(Settings),
    /// C3-(c): manual reset by clicking the cycle indicator.
    ResetCycle,
    /// Selects or clears the task this session is recorded under.
    SelectTask(Option<i64>),
    /// The task was marked completed or deleted (D-02 rule 4: if it was selected, the selection is cleared).
    TaskUnavailable(i64),
    /// platform: notification of entering sleep or hibernation → saved as paused (D-04).
    SystemSuspend,
    /// platform: notification of waking from sleep. The timer does not resume automatically (D-04).
    SystemResume,
    /// Explicit quit, or a Windows shutdown or sign-out notification: saved as paused.
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Save the state immediately (a state transition). In the same transaction when a `RecordFocus` comes with it.
    SaveState,
    /// Add a record of a finished focus session.
    RecordFocus(FocusRecord),
    /// Notification sound. Played once, after the save transaction has finished.
    Sound(SoundCue),
    /// The completion event (for the interface text and for changing the tray icon).
    Completed {
        finished: Mode,
        next: Mode,
        auto_started: bool,
        session_id: String,
    },
    /// The safety net for detecting sleep fired and paused the timer.
    SleepDetected {
        slept_ms: i64,
    },
    CycleReset(CycleReset),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejected {
    /// The length can be adjusted only in Ready (D-06). In Running and Paused the user is told it applies from the next session.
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
    /// First run: Focus, ready.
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

    /// The remaining time now. Even while Running it only decreases and never grows: if the clock goes back behind the last
    /// value seen, the last value seen is used (the real clock does not go backwards, but this guards against it; the service
    /// also keeps the clock monotonic).
    pub fn remaining_at(&self, now: Now) -> i64 {
        match (self.status, self.run) {
            (Status::Running, Some(r)) => {
                let mono = now.mono_ms.max(r.seen_mono_ms);
                (self.remaining_ms - (mono - r.anchor_mono_ms).max(0)).max(0)
            }
            _ => self.remaining_ms,
        }
    }

    /// The time (mono) at which the session will complete, if Running.
    pub fn deadline_mono(&self) -> Option<i64> {
        match (self.status, self.run) {
            (Status::Running, Some(r)) => Some(r.anchor_mono_ms + self.remaining_ms),
            _ => None,
        }
    }

    /// The form to save: the remaining time is fixed at its current value and the run-time information is removed. Running is
    /// saved as Running (a checkpoint). Seeing Running on the next start means the app did not exit normally.
    pub fn checkpoint_view(&self, now: Now) -> TimerState {
        let mut s = self.clone();
        s.remaining_ms = self.remaining_at(now);
        s.run = None;
        s
    }

    /// Restores the state read from the database file. The bool in the return value means "it was saved as Running" (the app
    /// did not exit normally, or received no shutdown notification). Such a session is restored as Paused with the remaining
    /// time of the last checkpoint (D-04).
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
                // Ready (or a broken in-progress state without a session ID): the settings may have changed, so match the current settings.
                s.status = Status::Ready;
                s.session_id = None;
                s.target_ms = s.override_ms.unwrap_or(settings.length(s.mode));
                s.remaining_ms = s.target_ms;
            }
        }
        (s, was_running)
    }
}

/// State + settings. `apply` is a pure computation without input or output.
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

    /// Applies one action. `id_seed` is a unique string used when this call creates new sessions (it must differ on every call).
    /// When the action is rejected the state is unchanged.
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

    /// The interface asks once for confirmation when the action discards a **focus** session in progress (docs/behavior.md, P-03).
    /// Breaks and Ready are not confirmed.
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
                    // P-07: back to the beginning, keeping the temporary length.
                    self.enter_ready(self.state.mode, true);
                    st.push(Effect::SaveState);
                }
            }
            Action::SwitchMode(m) => {
                if m != self.state.mode {
                    // C4: a manual switch does not change the counter.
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
                // C5: changing the interval leaves cycle_count as it is; the new value applies from the next C2 decision.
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

    /// Handles what has happened up to the current time: completion (continuing with auto-start), then sleep detection.
    fn advance(&mut self, st: &mut Step) {
        let Some(run) = self.state.run.filter(|_| self.state.status == Status::Running) else {
            return;
        };
        // If the clock goes back behind the last value seen, use the last value.
        if st.now.mono_ms < run.seen_mono_ms {
            st.now.mono_ms = run.seen_mono_ms;
        }
        if st.now.boot_ms < run.seen_boot_ms {
            st.now.boot_ms = run.seen_boot_ms;
        }
        let now = st.now;
        // Time spent asleep since the last observation (the clock that includes sleep − the clock that excludes it). The wall
        // clock is not used, so a change of the system time by the user is not mistaken for sleep.
        let slept = (now.boot_ms - run.seen_boot_ms) - (now.mono_ms - run.seen_mono_ms);

        let mut chain = 0;
        while self.state.status == Status::Running && self.state.remaining_at(now) == 0 && chain < MAX_CHAIN {
            self.complete(st);
            chain += 1;
        }

        if self.state.status == Status::Running {
            if slept > SLEEP_GAP_MS {
                // Safety net for when no sleep notification arrived. The remaining time is already computed without the sleep.
                self.pause(st);
                st.push(Effect::SleepDetected { slept_ms: slept });
            } else if let Some(r) = self.state.run.as_mut() {
                r.seen_mono_ms = now.mono_ms;
                r.seen_boot_ms = now.boot_ms;
            }
        }
    }

    /// The completion event. Emits the new record, the counter and the next mode as one group of effects (saved in one transaction).
    fn complete(&mut self, st: &mut Step) {
        let now = st.now;
        let run = self.state.run.expect("a Running timer has `run`");
        // The moment the session really ended. Even when the tick arrives late this time is the reference, so no error accumulates.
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
            Mode::ShortBreak => {} // C4: finishing a short break does not affect the counter
            Mode::LongBreak => {
                if self.state.cycle_count != 0 {
                    st.push(Effect::CycleReset(CycleReset::LongBreakDone)); // C3-(a)
                }
                self.state.cycle_count = 0;
            }
        }

        // C2: the kind of break is decided right after a focus session finishes.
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
        // The length set with `:timer` is used for the one focus session that becomes ready next (a focus session made ready
        // again by a reset is also the "next focus").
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
