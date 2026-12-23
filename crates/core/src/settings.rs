//! Timer settings and input validation (docs/behavior.md, P-05).

use crate::Mode;

pub const MINUTE_MS: i64 = 60_000;
/// The range the user may enter for focus and break lengths (whole minutes).
pub const MIN_MINUTES: i64 = 1;
pub const MAX_MINUTES: i64 = 180;
/// The range the user may enter for focus sessions per long break (a count).
pub const MIN_INTERVAL: u32 = 1;
pub const MAX_INTERVAL: u32 = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub focus_ms: i64,
    pub short_break_ms: i64,
    pub long_break_ms: i64,
    /// Focus sessions per long break (number of finished focus sessions).
    pub long_break_interval: u32,
    /// Start the break automatically when a focus session ends (off by default).
    pub auto_start_breaks: bool,
    /// Start the focus session automatically when a break ends (off by default).
    pub auto_start_focus: bool,
}

impl Default for Settings {
    /// Defaults: 25 / 5 / 15 minutes, 4 focus sessions per long break, both auto-start options off.
    fn default() -> Self {
        Settings {
            focus_ms: 25 * MINUTE_MS,
            short_break_ms: 5 * MINUTE_MS,
            long_break_ms: 15 * MINUTE_MS,
            long_break_interval: 4,
            auto_start_breaks: false,
            auto_start_focus: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// The length is not a whole number of minutes from 1 to 180. (Which mode, and the value received in ms)
    Length(Mode, i64),
    /// The interval is not from 1 to 12.
    Interval(u32),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingsError::Length(m, ms) => {
                let s = crate::tr!(
                    "{} 길이는 {}~{}분 사이의 정수여야 합니다(받은 값 {} ms)",
                    "{} must be a whole number from {} to {} minutes (got {} ms)",
                    m.label(),
                    MIN_MINUTES,
                    MAX_MINUTES,
                    ms
                );
                f.write_str(&s)
            }
            SettingsError::Interval(n) => {
                let s = crate::tr!(
                    "긴 휴식 간격은 {}~{}회여야 합니다(받은 값 {})",
                    "The long break interval must be {} to {} (got {})",
                    MIN_INTERVAL,
                    MAX_INTERVAL,
                    n
                );
                f.write_str(&s)
            }
        }
    }
}

/// Whether a length entered by the user (ms) is a whole number of minutes from 1 to 180.
pub fn valid_user_length(ms: i64) -> bool {
    ms % MINUTE_MS == 0 && (MIN_MINUTES * MINUTE_MS..=MAX_MINUTES * MINUTE_MS).contains(&ms)
}

impl Settings {
    pub fn length(&self, mode: Mode) -> i64 {
        match mode {
            Mode::Focus => self.focus_ms,
            Mode::ShortBreak => self.short_break_ms,
            Mode::LongBreak => self.long_break_ms,
        }
    }

    /// Whether to start the next mode automatically (breaks and focus are set independently).
    pub fn auto_start(&self, next: Mode) -> bool {
        match next {
            Mode::Focus => self.auto_start_focus,
            Mode::ShortBreak | Mode::LongBreak => self.auto_start_breaks,
        }
    }

    /// Validates values coming from the Settings screen. Values out of range are not saved (docs/behavior.md).
    pub fn validate(&self) -> Result<(), SettingsError> {
        for m in Mode::ALL {
            let ms = self.length(m);
            if !valid_user_length(ms) {
                return Err(SettingsError::Length(m, ms));
            }
        }
        if !(MIN_INTERVAL..=MAX_INTERVAL).contains(&self.long_break_interval) {
            return Err(SettingsError::Interval(self.long_break_interval));
        }
        Ok(())
    }

    /// The minimum conditions under which values read from the database file are usable when they are broken
    /// (lengths in seconds, used in development, are allowed).
    pub fn is_sane(&self) -> bool {
        Mode::ALL.iter().all(|m| self.length(*m) > 0 && self.length(*m) <= MAX_MINUTES * MINUTE_MS) && self.long_break_interval >= 1
    }
}
