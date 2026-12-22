//! core: 순수 규칙.
//!
//! `(상태, 동작, 현재 시각) → (새 상태, 해야 할 일 목록)` 형태다(03 문서 1.1절).
//! 파일, 창, 소리, 실제 시계에 손대지 않는다. 시각은 호출하는 쪽이 [`Now`]로 넘긴다.
//!
//! 규칙의 출처는 `docs/01-behavior-rules.md`(절 번호를 주석에 적었다)와 `docs/decisions.md`.

pub mod lang;
pub mod settings;
pub mod timer;

/// 앱 이름. 바꿀 때는 `.cargo/config.toml`의 `APP_NAME` 한 곳만 고친다(문서까지 함께: `tools/set_name.py`).
pub const APP_NAME: &str = env!("APP_NAME");
/// 데이터 폴더(`%APPDATA%` 아래)와 자동 실행 등록에 쓰는 이름.
pub const APP_ID: &str = env!("APP_ID");

/// 전에 쓰던 [`APP_ID`]들, 최근 것부터. 이 이름의 기록과 자동 실행 등록을 이어받는다.
pub fn old_app_ids() -> impl Iterator<Item = &'static str> {
    env!("APP_OLD_IDS").split(',').filter(|s| !s.is_empty())
}
/// GitHub 저장소(`주인/이름`).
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

    /// 화면 이름.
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

/// 저장되는 상태는 이 셋뿐이다. 완료는 상태가 아니라 사건이다(01 문서 1.3절, P-01).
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

/// 한 순간의 세 시계 값(모두 ms).
///
/// - `mono_ms`: 절전·최대절전 시간을 세지 않는 시계(Windows `QueryUnbiasedInterruptTime`).
///   남은 시간은 이것으로만 계산한다(03 문서 1.2절, P-19).
/// - `boot_ms`: 절전 시간을 포함하는 단조 시계(`GetTickCount64`). `boot − mono`가 커진 만큼이
///   그 사이 절전한 시간이다. 절전 감지 안전망에만 쓴다.
/// - `wall_ms`: UTC 벽시계(유닉스 시각). 완료 시각 기록과 순환 카운터의 2시간 규칙에만 쓴다.
///   사용자가 시스템 시각을 바꿔도 남은 시간에는 영향이 없다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Now {
    pub mono_ms: i64,
    pub boot_ms: i64,
    pub wall_ms: i64,
}

/// 시계. 실제 실행에서는 takt-platform의 `SystemClock`, 시험에서는 가상 시계.
/// core는 이 트레이트를 쓰지 않고 [`Now`] 값만 받는다(순수 함수 유지). 서비스가 읽어서 넘긴다.
pub trait Clock {
    fn now(&self) -> Now;
}
