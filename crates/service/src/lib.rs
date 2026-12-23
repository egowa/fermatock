//! The timer service: one per process.
//!
//! It ties core (the rules) and store (the storage) together. The interface, the tray and the command line all just send
//! an [`Action`] to this service and read a [`Snapshot`]. So there is one timer no matter how many windows there are.
//!
//! When it saves
//! - A state transition (start, pause, resume, reset, mode switch, completion, settings) is saved immediately.
//! - While Running, the remaining time is saved every `checkpoint_every_ms` (30 seconds by default) (D-04).
//! - A completion commits "the record + the next state (including the counter)" in one transaction and only then emits
//!   the sound event.
//!
//! When it wakes: [`Service::next_wake_mono`] tells (the earlier of the expected completion time and the next checkpoint).
//! It does not need to wake every second. Only while the window is visible does the interface redraw every second.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use takt_core::timer::CycleReset;
use takt_core::{tr, Action, Effect, FocusRecord, Mode, Now, Rejected, Settings, SoundCue, Status, Timer, TimerState};
use takt_store::{OpenReport, Store, StoreError};

pub use takt_core;
pub use takt_store;

/// Checkpoint interval while Running (D-04: 30 seconds).
pub const CHECKPOINT_EVERY_MS: i64 = 30_000;

pub use takt_core::Clock;

/// A virtual clock for tests. Clones share the same time.
#[derive(Clone, Default)]
pub struct ManualClock(Arc<Mutex<Now>>);

impl ManualClock {
    pub fn new(start: Now) -> ManualClock {
        ManualClock(Arc::new(Mutex::new(start)))
    }
    /// Awake time passes.
    pub fn advance(&self, ms: i64) {
        let mut n = self.0.lock().unwrap();
        n.mono_ms += ms;
        n.boot_ms += ms;
        n.wall_ms += ms;
    }
    /// Sleep (the clock that excludes sleep stops).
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

/// Events to report to the interface, the tray and the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Completed {
        finished: Mode,
        next: Mode,
        auto_started: bool,
    },
    /// Notification sound. Emitted only after the session record has been committed. Once per session.
    Sound(SoundCue),
    SleepDetected {
        slept_ms: i64,
    },
    CycleReset(CycleReset),
    /// Saving failed (a failure must never be silent). The session records stay in memory and are written again on the next save.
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

/// Everything the interface needs to draw.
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
    /// One backup a day: (backup folder, today's local date as `YYYY-MM-DD`).
    pub backup: Option<(PathBuf, String)>,
}

/// What was learned while opening (the interface reports it once).
#[derive(Clone, Debug, Default)]
pub struct OpenInfo {
    pub report: OpenReport,
    /// It was saved as Running → the app did not exit normally (or got no shutdown notification), and it was restored as Paused.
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
    /// Opens the database file and restores the last state.
    pub fn open(path: &Path, clock: C, opts: Options) -> Result<Service<C>, StoreError> {
        let (mut store, report) = Store::open(path)?;
        let settings = store.load_settings()?;
        let (state, recovered) = match store.load_timer()? {
            Some(saved) => TimerState::restore(saved, &settings),
            None => (TimerState::initial(&settings), false),
        };
        let now = clock.now();
        // Save the restored form right away (so that it does not stay Running; on the first run this creates the first row).
        store.save_timer(&state)?;
        let mut info = OpenInfo { report, recovered_from_running: recovered, ..Default::default() };
        // No backup when a damaged file was quarantined and the app started fresh. If a backup of the empty new file pushed
        // out a sound old backup, "restore from a backup" would no longer be possible.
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

    /// Reads the clock. Even if it goes backwards, the value returned is never smaller than one read earlier (the wall clock
    /// is left as it is).
    pub fn now(&mut self) -> Now {
        let n = self.clock.now();
        self.last_now =
            Now { mono_ms: n.mono_ms.max(self.last_now.mono_ms), boot_ms: n.boot_ms.max(self.last_now.boot_ms), wall_ms: n.wall_ms };
        self.last_now
    }

    /// Applies an action and returns the list of events. Nothing changes when it is rejected.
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

    /// Called on wake-up: detects completion and sleep, and saves when the checkpoint time has come.
    pub fn tick(&mut self) -> Vec<Event> {
        let mut events = self.dispatch(Action::Tick).unwrap_or_default();
        let now = self.last_now;
        if self.timer.state.status == Status::Running && now.mono_ms - self.last_save_mono >= self.checkpoint_every_ms {
            self.save(now, Vec::new(), &mut events);
        }
        events
    }

    /// Explicit quit or Windows shutdown: saved as paused.
    pub fn shutdown(&mut self) -> Vec<Event> {
        self.dispatch(Action::Shutdown).unwrap_or_default()
    }

    /// The next time (mono) to wake up. There is nothing to wake for unless Running.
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

    /// For storage work that has nothing to do with the timer state, such as adding, renaming or reordering tasks and assigning records.
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    /// For development: changes the settings without validation (sessions in seconds for the command-line runner). Not used
    /// by the interface.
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

    // ---- Actions where tasks and the timer meet (D-02) ----

    /// Selects the task this session is recorded under. A deleted or completed task cannot be selected.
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

    /// Marks a task completed. If it was selected, the selection is cleared (D-02 rule 4).
    pub fn set_task_done(&mut self, id: i64, done: bool) -> Result<Vec<Event>, ServiceError> {
        let wall = self.now().wall_ms;
        self.store.set_task_done(id, done, wall)?;
        Ok(if done { self.dispatch(Action::TaskUnavailable(id))? } else { Vec::new() })
    }

    /// Deletes a task (can be undone). If it was selected, the selection is cleared.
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
        // The sound and the completion event come after the save (commit).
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
                // Keep the records in memory so they are not lost and write them again on the next save (the session ID is the
                // unique key, so there are no duplicates).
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
