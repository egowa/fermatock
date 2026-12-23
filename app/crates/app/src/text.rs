//! 값이 들어가는 화면 문구(한국어·영어). 고정 문구는 `ui/strings.slint`.
//! 두 언어를 한 자리에 나란히 적는다([`takt_core::lang`]). 앱 이름은 [`APP_NAME`]만 쓴다.

use crate::update::Manual;
use takt_core::lang::pick;
use takt_core::{tr, Lang, Mode, Status, APP_NAME};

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

/// 누적 시간: "25분", "1시간 15분" / "25 min", "1 h 15 min".
pub fn duration(ms: i64) -> String {
    let m = (ms.max(0) + 30_000) / 60_000; // 반올림
    if m >= 60 {
        if m % 60 == 0 {
            tr!("{}시간", "{} h", m / 60)
        } else {
            tr!("{}시간 {}분", "{} h {} min", m / 60, m % 60)
        }
    } else if ms > 0 && m == 0 {
        // 초 단위 개발 세션도 0분으로 보이지 않게
        tr!("{}초", "{} s", (ms + 999) / 1000)
    } else {
        tr!("{}분", "{} min", m)
    }
}

pub fn minutes(ms: i64) -> String {
    tr!("{}분", "{} min", ms / 60_000)
}

pub fn mode(m: Mode) -> &'static str {
    m.label()
}

pub fn status(s: Status) -> &'static str {
    s.label()
}

pub fn primary_button(s: Status) -> &'static str {
    match s {
        Status::Ready => pick("시작", "Start"),
        Status::Running => pick("일시정지", "Pause"),
        Status::Paused => pick("재개", "Resume"),
    }
}

/// 타이머 아래 한 줄. 직전 완료가 있으면 "집중 완료 · 짧은 휴식 준비"(P-01).
pub fn status_line(m: Mode, s: Status, last_completed: Option<Mode>) -> String {
    match (last_completed, s) {
        (Some(done), Status::Ready) => tr!("{} 완료 · {} 준비", "{} done · {} ready", done.label(), m.label()),
        (Some(done), Status::Running) => tr!("{} 완료 · {} 진행 중", "{} done · {} running", done.label(), m.label()),
        _ => format!("{} · {}", m.label(), s.label()),
    }
}

/// D-06: 이번 세션만 길이를 바꿨을 때.
pub fn length_note(target_ms: i64, default_ms: i64) -> String {
    if target_ms == default_ms {
        String::new()
    } else {
        tr!("이번 세션만 {} · 기본 {}", "{} this time · default {}", minutes(target_ms), minutes(default_ms))
    }
}

/// `:timer`로 정해 둔 다음 집중 한 번의 길이(P-07, 6단계).
pub fn next_focus_note(ms: i64, default_ms: i64) -> String {
    tr!("다음 집중만 {} · 기본 {}", "Next focus {} · default {}", minutes(ms), minutes(default_ms))
}

/// 팔레트에서 `:timer`를 실행한 뒤의 안내(지금 세션에 바로 쓰이지 않을 때).
pub fn next_focus_set(ms: Option<i64>, default_ms: i64) -> String {
    match ms {
        Some(ms) => tr!(
            "다음 집중부터 한 번만 {}으로 합니다. 지금 세션은 그대로입니다.",
            "Your next focus session will be {}, just once. The current session stays the same.",
            minutes(ms)
        ),
        None => tr!("다음 집중은 기본 길이({})로 합니다.", "Your next focus session is back to the default ({}).", minutes(default_ms)),
    }
}

pub fn not_running() -> &'static str {
    pick("진행 중이 아니라서 멈출 것이 없습니다", "Nothing is running")
}

pub fn already_running() -> &'static str {
    pick("이미 진행 중입니다", "Already running")
}

pub fn bad_color() -> &'static str {
    pick("색은 #2f6b5b처럼 여섯 자리로 적으세요", "Enter a six-digit color code, like #2f6b5b")
}

pub fn autostart_failed(msg: &str) -> String {
    tr!("자동 실행 설정을 바꾸지 못했습니다. ({})", "Couldn't change the startup setting. ({})", msg)
}

/// 설정 맨 위의 새 버전 알림.
pub fn update_found(number: &str) -> String {
    tr!("새 버전이 나왔습니다: {}", "Version {} is available", number)
}

/// "지금 확인"의 답. 아직 누르지 않았으면 빈 글자.
pub fn update_answer(m: Manual) -> &'static str {
    match m {
        Manual::None => "",
        Manual::Checking => pick("확인하는 중", "Checking"),
        Manual::UpToDate => pick("최신 버전입니다", "You're up to date"),
        Manual::Failed => pick("확인하지 못했습니다. 나중에 다시 해 보세요.", "Couldn't check. Try again later."),
    }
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
        pick("이번 집중이 끝나면 긴 휴식", "Long break after this focus").into()
    } else {
        pick("이번 집중이 끝나면 짧은 휴식", "Short break after this focus").into()
    }
}

/// D-02: "이번 세션 → 할 일".
pub fn session_target(mode: Mode, task_title: Option<&str>) -> String {
    if mode != Mode::Focus {
        return pick("휴식 중에는 기록하지 않습니다", "Breaks aren't recorded").into();
    }
    match task_title {
        Some(t) => tr!("이번 세션 → {}", "This session → {}", t),
        None => pick("이번 세션 → 할 일 없음(미할당으로 기록)", "This session → no task (saved as unassigned)").into(),
    }
}

/// 창 제목(P-12): "12:34 · 집중 — 앱". 준비 상태에서는 시간 없이.
pub fn window_title(m: Mode, s: Status, remaining_ms: i64) -> String {
    match s {
        Status::Ready => APP_NAME.into(),
        Status::Running => format!("{} · {} — {}", clock(remaining_ms), m.label(), APP_NAME),
        Status::Paused => tr!("{} · {} 일시정지 — {}", "{} · {} paused — {}", clock(remaining_ms), m.label(), APP_NAME),
    }
}

fn about_left(ms: i64) -> String {
    tr!("약 {}분 남음", "about {} min left", minutes_left(ms))
}

/// 트레이 툴팁(P-11, 분 단위).
pub fn tray_tip(m: Mode, s: Status, remaining_ms: i64, last_completed: Option<Mode>) -> String {
    match s {
        Status::Running => format!("{} · {} · {}", APP_NAME, m.label(), about_left(remaining_ms)),
        Status::Paused => tr!("{} · {} 일시정지 · {} 남음", "{} · {} paused · {} left", APP_NAME, m.label(), clock(remaining_ms)),
        Status::Ready => match last_completed {
            Some(done) => tr!("{} · {} 완료 · {} 준비", "{} · {} done · {} ready", APP_NAME, done.label(), m.label()),
            None => tr!("{} · {} 준비", "{} · {} ready", APP_NAME, m.label()),
        },
    }
}

/// 트레이 메뉴 맨 위 상태 줄. 창이 숨어 있으면 30초마다만 깨어나므로 진행 중에는 분 단위로 쓴다(P-11).
pub fn tray_status(m: Mode, s: Status, remaining_ms: i64) -> String {
    match s {
        Status::Running => format!("{} · {} · {}", m.label(), s.label(), about_left(remaining_ms)),
        _ => format!("{} · {} · {}", m.label(), s.label(), clock(remaining_ms)),
    }
}

/// 할 일 한 줄의 진행: "2 / 4"(예상이 있을 때) 또는 "2회". 0이면 예상만.
pub fn task_progress(count: i64, estimate: Option<u32>) -> String {
    match estimate {
        Some(e) => format!("{} / {}", count, e),
        None if count > 0 => tr!("{}회", "{}×", count),
        None => String::new(),
    }
}

/// 수정 중인 예상 세션 수.
pub fn estimate(n: Option<u32>) -> String {
    match n {
        Some(n) => tr!("{}회", "{}", n),
        None => pick("없음", "None").into(),
    }
}

/// 기록 시각: "오늘 14:05", "12/20 09:30", "2025/12/20 09:30". 영어는 월·일 순서가 나라마다 달라
/// "Today 14:05", "Dec 20 09:30", "2025-12-20 09:30"으로 쓴다.
pub fn record_when(t: takt_platform::LocalTime, today: takt_platform::LocalTime) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let hm = format!("{:02}:{:02}", t.hour, t.minute);
    let en = takt_core::lang::current() == Lang::En;
    if (t.year, t.month, t.day) == (today.year, today.month, today.day) {
        tr!("오늘 {}", "Today {}", hm)
    } else if t.year == today.year {
        if en {
            let month = MONTHS.get((t.month as usize).wrapping_sub(1)).copied().unwrap_or("?");
            format!("{} {} {}", month, t.day, hm)
        } else {
            format!("{}/{} {}", t.month, t.day, hm)
        }
    } else if en {
        format!("{}-{:02}-{:02} {}", t.year, t.month, t.day, hm)
    } else {
        format!("{}/{}/{} {}", t.year, t.month, t.day, hm)
    }
}

pub fn unassigned() -> &'static str {
    pick("미할당", "Unassigned")
}

/// 기록을 붙일 할 일 목록의 맨 끝 줄(이미 붙어 있는 기록).
pub fn unassign() -> &'static str {
    pick("할당 해제", "Unassign")
}

/// 기록을 붙일 할 일 목록에서 완료한 할 일.
pub fn done_choice(title: &str) -> String {
    tr!("{} (완료)", "{} (done)", title)
}

// ---- 확인·안내 문구 ----

/// 진행 중 집중을 버릴 때(P-03). 단추 글자는 `ui/strings.slint`.
pub fn confirm_discard_focus() -> &'static str {
    pick("진행 중인 집중을 버릴까요? 이 세션은 기록되지 않습니다.", "Discard this focus session? It won't be recorded.")
}

pub fn undo_task(title: &str) -> String {
    tr!("‘{}’을(를) 지웠습니다", "Deleted “{}”", title)
}

pub fn undo_record() -> &'static str {
    pick("기록 한 줄을 지웠습니다", "Deleted one record")
}

pub fn no_such_task() -> &'static str {
    pick("할 일을 찾을 수 없습니다", "Task not found")
}

pub fn bad_backup() -> &'static str {
    pick("백업 파일도 열 수 없습니다", "The backup can't be opened either")
}

/// 창 아래 한 줄 안내. 보이는 동안 언어를 바꿔도 맞게 나오도록 글자가 아니라 뜻으로 들고 있는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// 첫 창 닫기 안내(P-12).
    CloseHint,
    /// 저장 파일이 망가져 따로 보관했다.
    Quarantined(std::path::PathBuf),
    /// 백업에서 되살렸다(백업 날짜, 되살리기 전 파일).
    Restored(String, std::path::PathBuf),
    Recovered,
    /// 앱 이름이 바뀌기 전의 기록을 이어받았다(옛 폴더).
    Imported(std::path::PathBuf),
    SleepDetected,
    /// `:timer`로 정한 다음 집중 길이와 기본 길이.
    NextFocus(Option<i64>, i64),
    StoreError(String),
    BackupError(String),
    /// 그 밖(동작이 거절된 까닭 등).
    Other(String),
}

impl Notice {
    pub fn text(&self) -> String {
        match self {
            Notice::CloseHint => pick(
                "창을 닫아도 트레이(작업 표시줄 오른쪽 ^ 안)에서 계속 돕니다. 끝내려면 트레이 메뉴의 종료를 누르세요.",
                "Closing the window leaves the timer running in the tray (^ on the taskbar). To quit, use the tray menu.",
            )
            .into(),
            Notice::Quarantined(p) => tr!(
                "저장 파일을 열 수 없어 따로 보관하고 새로 시작했습니다. 보관한 파일: {}",
                "The data file couldn't be opened, so it was set aside and a new one was started. Old file: {}",
                p.display()
            ),
            Notice::Restored(date, kept) => tr!(
                "{} 백업에서 되살렸습니다. 되살리기 전 파일도 보관했습니다: {}",
                "Restored the backup from {}. The file it replaced was kept: {}",
                date,
                kept.display()
            ),
            Notice::Recovered => pick(
                "지난번에 정상적으로 종료되지 않아, 마지막 저장 시점의 남은 시간으로 일시정지해 두었습니다.",
                "The app didn't close properly last time. Your session is paused where it was last saved.",
            )
            .into(),
            Notice::Imported(from) => tr!(
                "쓰던 할 일과 기록을 이어받았습니다. 전에 쓰던 폴더는 그대로 두었습니다: {}",
                "Your tasks and history were carried over. The old folder was left as it is: {}",
                from.display()
            ),
            Notice::SleepDetected => pick(
                "절전이 감지돼 일시정지했습니다. 절전한 시간은 세지 않았습니다.",
                "Paused because the PC went to sleep. Sleep time wasn't counted.",
            )
            .into(),
            Notice::NextFocus(ms, default_ms) => next_focus_set(*ms, *default_ms),
            Notice::StoreError(e) => {
                tr!("저장하지 못했습니다. 다음 저장 때 다시 시도합니다. ({})", "Couldn't save. It will try again at the next save. ({})", e)
            }
            Notice::BackupError(e) => tr!("오늘 백업을 만들지 못했습니다. ({})", "Couldn't make today's backup. ({})", e),
            Notice::Other(s) => s.clone(),
        }
    }
}

/// D-15: 손상 격리 안내 줄의 버튼.
pub fn restore_button(date: &str) -> String {
    tr!("백업({})에서 되살리기", "Restore backup ({})", date)
}

pub fn restore_failed(msg: &str) -> String {
    tr!(
        "백업에서 되살리지 못했습니다. 지금 파일은 그대로입니다. ({})",
        "Couldn't restore the backup. The current file is unchanged. ({})",
        msg
    )
}

pub fn not_ready_length() -> &'static str {
    pick(
        "진행 중인 세션의 길이는 바꿀 수 없습니다. 초기화한 뒤 바꾸세요.",
        "The length can't be changed during a session. Reset it first.",
    )
}

// ---- 실행 파일(main.rs)이 쓰는 문구 ----

pub fn float_failed(e: &str) -> String {
    tr!("플로팅 타이머 창을 만들지 못했습니다. ({})", "Couldn't create the floating timer window. ({})", e)
}

pub fn open_failed(e: &str) -> String {
    tr!("열지 못했습니다: {}", "Couldn't open it: {}", e)
}

pub fn watcher_failed(e: &str) -> String {
    tr!(
        "절전·종료 통지를 받지 못합니다({}). 절전 뒤에는 직접 확인하세요.",
        "Sleep and shutdown notices aren't available ({}). Check the timer after your PC sleeps.",
        e
    )
}

/// 옛 이름의 앱이 끝나지 않아 켜지 않는다. 함께 켜 두면 기록이 두 곳으로 갈라진다.
pub fn old_app_running() -> &'static str {
    pick(
        "이름이 바뀌기 전의 앱이 켜져 있는데 끝내지 못했습니다.\n트레이 아이콘을 오른쪽 클릭해 \"종료\"를 누른 뒤 다시 켜 주세요.",
        "The version of this app with the earlier name is still running and couldn't be closed.\nRight-click its tray icon, choose Quit, and open this app again.",
    )
}

pub fn import_failed(from: &std::path::Path, why: &str) -> String {
    tr!(
        "전에 쓰던 할 일과 기록을 옮기지 못해 앱을 켜지 않았습니다. 전에 쓰던 폴더는 그대로 있습니다.\n{}\n\n{}\n\n문제를 풀고 다시 켜면 처음부터 다시 옮깁니다.",
        "The app didn't start because your earlier tasks and history couldn't be copied. The old folder is unchanged.\n{}\n\n{}\n\nFix the problem and open the app again to retry.",
        from.display(),
        why
    )
}

pub fn data_file_failed(path: &std::path::Path, e: &str) -> String {
    tr!("저장 파일을 열 수 없습니다.\n{}\n\n{}", "The data file couldn't be opened.\n{}\n\n{}", path.display(), e)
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
