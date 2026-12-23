//! 타이머 설정과 입력 검증 (01 문서 2.3절, P-05).

use crate::Mode;

pub const MINUTE_MS: i64 = 60_000;
/// 집중·휴식 길이의 사용자 입력 범위(분, 정수).
pub const MIN_MINUTES: i64 = 1;
pub const MAX_MINUTES: i64 = 180;
/// 긴 휴식 간격의 사용자 입력 범위(회).
pub const MIN_INTERVAL: u32 = 1;
pub const MAX_INTERVAL: u32 = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub focus_ms: i64,
    pub short_break_ms: i64,
    pub long_break_ms: i64,
    /// 긴 휴식 간격(완료한 집중 횟수).
    pub long_break_interval: u32,
    /// 집중이 끝나면 휴식을 자동으로 시작(기본 OFF, FR-T03).
    pub auto_start_breaks: bool,
    /// 휴식이 끝나면 집중을 자동으로 시작(기본 OFF, FR-T03).
    pub auto_start_focus: bool,
}

impl Default for Settings {
    /// PRD FR-T01 기본값: 25 / 5 / 15분, 간격 4회, 자동 시작 둘 다 OFF.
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
    /// 길이가 1~180분 정수가 아니다. (어느 모드인지, 받은 값 ms)
    Length(Mode, i64),
    /// 간격이 1~12회가 아니다.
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

/// 사용자가 입력한 길이(ms)가 1~180분 정수인지.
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

    /// 다음 모드를 자동으로 시작할지(FR-T03: 휴식·집중 각각 독립).
    pub fn auto_start(&self, next: Mode) -> bool {
        match next {
            Mode::Focus => self.auto_start_focus,
            Mode::ShortBreak | Mode::LongBreak => self.auto_start_breaks,
        }
    }

    /// 설정 화면에서 들어온 값을 검증한다. 범위를 벗어나면 저장하지 않는다(01 문서 2.3절).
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

    /// 저장 파일에서 읽은 값이 망가졌을 때 쓸 수 있는 최소 조건(개발용 초 단위 길이는 허용).
    pub fn is_sane(&self) -> bool {
        Mode::ALL.iter().all(|m| self.length(*m) > 0 && self.length(*m) <= MAX_MINUTES * MINUTE_MS) && self.long_break_interval >= 1
    }
}
