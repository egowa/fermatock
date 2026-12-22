//! 화면 문구(D-07: 한국어, 한곳에 모음). 고정 문구는 `ui/strings.slint`, 값이 들어가는 문구는 여기.
//! 영어를 더할 때는 이 파일과 `ui/strings.slint`만 바꾼다.

use takt_core::{Mode, Status};

/// 남은 시간 표시. 초는 올림(시작 직후 25:00, 끝나기 직전 00:01). 한 시간이 넘으면 h:mm:ss.
pub fn clock(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// 분 단위 올림(트레이 툴팁, P-11).
pub fn minutes_left(ms: i64) -> i64 {
    (ms.max(0) + 59_999) / 60_000
}

/// 누적 시간: "25분", "1시간 15분".
pub fn duration(ms: i64) -> String {
    let m = (ms.max(0) + 30_000) / 60_000; // 반올림
    if m >= 60 {
        if m % 60 == 0 {
            format!("{}시간", m / 60)
        } else {
            format!("{}시간 {}분", m / 60, m % 60)
        }
    } else if ms > 0 && m == 0 {
        // 초 단위 개발 세션도 0분으로 보이지 않게
        format!("{}초", (ms + 999) / 1000)
    } else {
        format!("{}분", m)
    }
}

pub fn minutes(ms: i64) -> String {
    format!("{}분", ms / 60_000)
}

pub fn mode(m: Mode) -> &'static str {
    m.label()
}

pub fn status(s: Status) -> &'static str {
    s.label()
}

pub fn primary_button(s: Status) -> &'static str {
    match s {
        Status::Ready => "시작",
        Status::Running => "일시정지",
        Status::Paused => "재개",
    }
}

/// 타이머 아래 한 줄. 직전 완료가 있으면 "집중 완료 · 짧은 휴식 준비"(P-01).
pub fn status_line(m: Mode, s: Status, last_completed: Option<Mode>) -> String {
    match (last_completed, s) {
        (Some(done), Status::Ready) => format!("{} 완료 · {} 준비", done.label(), m.label()),
        (Some(done), Status::Running) => format!("{} 완료 · {} 진행 중", done.label(), m.label()),
        _ => format!("{} · {}", m.label(), s.label()),
    }
}

/// D-06: 이번 세션만 길이를 바꿨을 때.
pub fn length_note(target_ms: i64, default_ms: i64) -> String {
    if target_ms == default_ms {
        String::new()
    } else {
        format!("이번 세션만 {} · 기본 {}", minutes(target_ms), minutes(default_ms))
    }
}

/// `:timer`로 정해 둔 다음 집중 한 번의 길이(P-07, 6단계).
pub fn next_focus_note(ms: i64, default_ms: i64) -> String {
    format!("다음 집중만 {} · 기본 {}", minutes(ms), minutes(default_ms))
}

/// 팔레트에서 `:timer`를 실행한 뒤의 안내(지금 세션에 바로 쓰이지 않을 때).
pub fn next_focus_set(ms: Option<i64>, default_ms: i64) -> String {
    match ms {
        Some(ms) => format!("다음 집중부터 한 번만 {}으로 합니다. 지금 세션은 그대로입니다.", minutes(ms)),
        None => format!("다음 집중은 기본 길이({})로 합니다.", minutes(default_ms)),
    }
}

/// 위 안내의 앞부분(새로 정하면 앞의 안내를 거둔다).
pub const NEXT_FOCUS_PREFIX: &str = "다음 집중";

pub const NOT_RUNNING: &str = "진행 중이 아니라서 멈출 것이 없습니다";
pub const ALREADY_RUNNING: &str = "이미 진행 중입니다";
pub const BAD_COLOR: &str = "색은 #2f6b5b처럼 여섯 자리로 적으세요";

pub fn autostart_failed(msg: &str) -> String {
    format!("자동 실행 설정을 바꾸지 못했습니다. ({})", msg)
}

pub fn cycle(count: u32, interval: u32) -> String {
    format!("{} / {}", count, interval)
}

/// 다음 휴식 안내(C2와 같은 판단).
pub fn next_break(count: u32, interval: u32, mode: Mode) -> String {
    if mode != Mode::Focus {
        return String::new();
    }
    // 간격에 도달한 채 새 집중을 시작하면 먼저 0이 된다(C3-(b)).
    let base = if count >= interval { 0 } else { count };
    if base + 1 >= interval {
        "이번 집중이 끝나면 긴 휴식".into()
    } else {
        "이번 집중이 끝나면 짧은 휴식".into()
    }
}

/// D-02: "이번 세션 → 할 일".
pub fn session_target(mode: Mode, task_title: Option<&str>) -> String {
    if mode != Mode::Focus {
        return "휴식 중에는 기록하지 않습니다".into();
    }
    match task_title {
        Some(t) => format!("이번 세션 → {}", t),
        None => "이번 세션 → 할 일 없음(미할당으로 기록)".into(),
    }
}

/// 창 제목(P-12): "12:34 · 집중 — Takt". 준비 상태에서는 시간 없이.
pub fn window_title(m: Mode, s: Status, remaining_ms: i64) -> String {
    match s {
        Status::Ready => "Takt".into(),
        Status::Running => format!("{} · {} — Takt", clock(remaining_ms), m.label()),
        Status::Paused => format!("{} · {} 일시정지 — Takt", clock(remaining_ms), m.label()),
    }
}

/// 트레이 툴팁(P-11, 분 단위).
pub fn tray_tip(m: Mode, s: Status, remaining_ms: i64, last_completed: Option<Mode>) -> String {
    match s {
        Status::Running => format!("Takt · {} · 약 {}분 남음", m.label(), minutes_left(remaining_ms)),
        Status::Paused => format!("Takt · {} 일시정지 · {} 남음", m.label(), clock(remaining_ms)),
        Status::Ready => match last_completed {
            Some(done) => format!("Takt · {} 완료 · {} 준비", done.label(), m.label()),
            None => format!("Takt · {} 준비", m.label()),
        },
    }
}

/// 트레이 메뉴 맨 위 상태 줄. 창이 숨어 있으면 30초마다만 깨어나므로 진행 중에는 분 단위로 쓴다(P-11).
pub fn tray_status(m: Mode, s: Status, remaining_ms: i64) -> String {
    match s {
        Status::Running => format!("{} · 진행 중 · 약 {}분 남음", m.label(), minutes_left(remaining_ms)),
        _ => format!("{} · {} · {}", m.label(), s.label(), clock(remaining_ms)),
    }
}

/// 할 일 한 줄의 진행: "2 / 4"(예상이 있을 때) 또는 "2회". 0이면 예상만.
pub fn task_progress(count: i64, estimate: Option<u32>) -> String {
    match estimate {
        Some(e) => format!("{} / {}", count, e),
        None if count > 0 => format!("{}회", count),
        None => String::new(),
    }
}

/// 기록 시각: 오늘이면 "오늘 14:05", 올해면 "12/20 09:30", 아니면 "2025/12/20 09:30".
pub fn record_when(t: takt_platform::LocalTime, today: takt_platform::LocalTime) -> String {
    if (t.year, t.month, t.day) == (today.year, today.month, today.day) {
        format!("오늘 {:02}:{:02}", t.hour, t.minute)
    } else if t.year == today.year {
        format!("{}/{} {:02}:{:02}", t.month, t.day, t.hour, t.minute)
    } else {
        format!("{}/{}/{} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
    }
}

pub const UNASSIGNED: &str = "미할당";

// ---- 확인·안내 문구 ----

/// 진행 중 집중을 버릴 때(P-03).
pub const CONFIRM_DISCARD_FOCUS: &str = "진행 중인 집중을 버릴까요? 이 세션은 기록되지 않습니다.";
pub const CONFIRM_YES: &str = "버리기";
pub const CONFIRM_NO: &str = "계속하기";

pub fn undo_task(title: &str) -> String {
    format!("‘{}’을(를) 지웠습니다", title)
}
pub const UNDO_RECORD: &str = "기록 한 줄을 지웠습니다";

pub const CLOSE_HINT: &str = "창을 닫아도 Takt는 트레이(작업 표시줄 오른쪽 ^ 안)에서 계속 돕니다. 끝내려면 트레이 메뉴의 종료를 누르세요.";
pub const RECOVERED: &str = "지난번에 정상적으로 종료되지 않아, 마지막 저장 시점의 남은 시간으로 일시정지해 두었습니다.";
pub const SLEEP_DETECTED: &str = "절전이 감지돼 일시정지했습니다. 절전한 시간은 세지 않았습니다.";

pub const QUARANTINED_PREFIX: &str = "저장 파일을 열 수 없어";

pub fn quarantined(path: &std::path::Path, reason: Option<&str>) -> String {
    let _ = reason;
    format!("{} 따로 보관하고 새로 시작했습니다. 보관한 파일: {}", QUARANTINED_PREFIX, path.display())
}

/// D-15: 손상 격리 안내 줄의 버튼.
pub fn restore_button(date: &str) -> String {
    format!("백업({})에서 되살리기", date)
}

pub fn restored(date: &str, kept: &std::path::Path) -> String {
    format!("{} 백업에서 되살렸습니다. 되살리기 전 파일도 보관했습니다: {}", date, kept.display())
}

pub fn restore_failed(msg: &str) -> String {
    format!("백업에서 되살리지 못했습니다. 지금 파일은 그대로입니다. ({})", msg)
}

pub fn store_error(msg: &str) -> String {
    format!("저장하지 못했습니다. 다음 저장 때 다시 시도합니다. ({})", msg)
}

pub fn backup_error(msg: &str) -> String {
    format!("오늘 백업을 만들지 못했습니다. ({})", msg)
}

pub fn not_ready_length() -> &'static str {
    "진행 중인 세션의 길이는 바꿀 수 없습니다. 초기화한 뒤 바꾸세요."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_rounds_up_seconds() {
        assert_eq!(clock(25 * 60_000), "25:00");
        assert_eq!(clock(25 * 60_000 - 1), "25:00");
        assert_eq!(clock(1), "00:01");
        assert_eq!(clock(0), "00:00");
        assert_eq!(clock(-5), "00:00");
        assert_eq!(clock(90 * 60_000), "1:30:00");
    }

    #[test]
    fn durations() {
        assert_eq!(duration(25 * 60_000), "25분");
        assert_eq!(duration(75 * 60_000), "1시간 15분");
        assert_eq!(duration(120 * 60_000), "2시간");
        assert_eq!(duration(3_000), "3초");
        assert_eq!(duration(0), "0분");
        assert_eq!(minutes_left(60_001), 2);
        assert_eq!(minutes_left(60_000), 1);
    }

    #[test]
    fn progress_and_when() {
        assert_eq!(task_progress(2, Some(4)), "2 / 4");
        assert_eq!(task_progress(5, Some(4)), "5 / 4", "넘겨도 경고 없이 그대로(01 문서 5.3)");
        assert_eq!(task_progress(3, None), "3회");
        assert_eq!(task_progress(0, None), "");
        let today = takt_platform::LocalTime { year: 2026, month: 12, day: 21, hour: 15, minute: 0 };
        let t = takt_platform::LocalTime { year: 2026, month: 12, day: 21, hour: 9, minute: 5 };
        assert_eq!(record_when(t, today), "오늘 09:05");
        assert_eq!(record_when(takt_platform::LocalTime { day: 20, ..t }, today), "12/20 09:05");
        assert_eq!(record_when(takt_platform::LocalTime { year: 2025, ..t }, today), "2025/12/21 09:05");
    }
}
