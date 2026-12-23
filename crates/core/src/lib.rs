//! core: the pure rules.
//!
//! The shape is `(state, action, current time) → (new state, list of things to do)`.
//! It never touches files, windows, sound or the real clock. The caller passes the time in as a [`Now`].
//!
//! The rules come from `docs/behavior.md` and `docs/decisions.md`.

pub mod lang;
pub mod settings;
pub mod timer;

/// The app name. To change it, edit only `APP_NAME` in `.cargo/config.toml` (to update the documents as well: `tools/set_name.py`).
pub const APP_NAME: &str = env!("APP_NAME");
/// The name used for the data folder (under `%APPDATA%`) and for the start with Windows entry.
pub const APP_ID: &str = env!("APP_ID");

/// Earlier values of [`APP_ID`], most recent first. Records and the start with Windows entry under these names are carried over.
pub fn old_app_ids() -> impl Iterator<Item = &'static str> {
    env!("APP_OLD_IDS").split(',').filter(|s| !s.is_empty())
}
/// The GitHub repository (`owner/name`).
pub const APP_REPO: &str = env!("APP_REPO");

pub use lang::Lang;
pub use settings::{Settings, SettingsError};
pub use timer::{Action, Effect, FocusRecord, Rejected, RunAnchor, SoundCue, Timer, TimerState, CYCLE_IDLE_RESET_MS, SLEEP_GAP_MS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Focus, Mode::ShortBreak, Mode::LongBreak];

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Focus => "focus",
            Mode::ShortBreak => "short_break",
            Mode::LongBreak => "long_break",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "focus" => Some(Mode::Focus),
            "short_break" | "short" => Some(Mode::ShortBreak),
            "long_break" | "long" => Some(Mode::LongBreak),
            _ => None,
        }
    }

    /// The name shown in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Focus => lang::pick("집중", "Focus"),
            Mode::ShortBreak => lang::pick("짧은 휴식", "Short break"),
            Mode::LongBreak => lang::pick("긴 휴식", "Long break"),
        }
    }

    pub fn is_break(self) -> bool {
        self != Mode::Focus
    }
}

/// These three are the only states that are saved. Completion is an event, not a state (docs/behavior.md, P-01).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Ready,
    Running,
    Paused,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ready => "ready",
            Status::Running => "running",
            Status::Paused => "paused",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        match s {
            "ready" => Some(Status::Ready),
            "running" => Some(Status::Running),
            "paused" => Some(Status::Paused),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Ready => lang::pick("준비", "Ready"),
            Status::Running => lang::pick("진행 중", "Running"),
            Status::Paused => lang::pick("일시정지", "Paused"),
        }
    }
}

/// The values of the three clocks at one moment (all in ms).
///
/// - `mono_ms`: a clock that does not count time spent in sleep or hibernation (Windows `QueryUnbiasedInterruptTime`).
///   The remaining time is computed from this clock only (P-19).
/// - `boot_ms`: a monotonic clock that includes time spent asleep (`GetTickCount64`). The amount by which
///   `boot − mono` grows is the time spent asleep in between. Used only as a safety net for detecting sleep.
/// - `wall_ms`: the UTC wall clock (Unix time). Used only to record completion times and for the cycle counter's
///   two-hour rule. The remaining time is not affected when the user changes the system time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Now {
    pub mono_ms: i64,
    pub boot_ms: i64,
    pub wall_ms: i64,
}

/// The clock. In a real run it is `SystemClock` from takt-platform; in tests it is a virtual clock.
/// core does not use this trait and only receives [`Now`] values (so it stays pure). The service reads the clock and passes the value in.
pub trait Clock {
    fn now(&self) -> Now;
}
