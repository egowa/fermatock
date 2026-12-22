//! 영어 화면: 사용자가 보는 글자에 한국어가 남지 않는지, 모든 문구가 두 언어로 있는지.
//! 언어는 프로세스에 하나라, 이 파일의 시험은 모두 영어로 돌린다(언어를 바꾸는 시험은 language.rs).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::command::{self, COMMANDS};
use takt_app::text::{self, Notice};
use takt_app::update::Manual;
use takt_app::{colors, keymap, Cmd, Controller, Page};
use takt_core::{lang, Lang, Mode, Now, Status};
use takt_platform::sound::Voice;
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

static N: AtomicU32 = AtomicU32::new(0);
const MIN: i64 = 60_000;

fn noon(_: i64) -> LocalTime {
    LocalTime { year: 2026, month: 12, day: 22, hour: 12, minute: 0 }
}

fn open(tag: &str) -> (PathBuf, ManualClock, Controller<ManualClock>) {
    lang::set(Lang::En);
    let dir = std::env::temp_dir().join(format!("takt-en-{}-{}-{}", tag, std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
    let c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), noon).unwrap();
    (dir, clock, c)
}

fn hangul(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ'))
}

#[track_caller]
fn english(what: &str, s: &str) {
    assert!(!s.trim().is_empty(), "{}: 빈 문구", what);
    assert!(!hangul(s), "{}: 한국어가 남음: {}", what, s);
}

/// 지금 화면에 그릴 것 전부(View의 모든 글자)와 초마다 바뀌는 글자.
#[track_caller]
fn check_view(what: &str, c: &mut Controller<ManualClock>) {
    english(what, &format!("{:?} {:?}", c.view(), c.timer_view()));
}

#[test]
fn every_state_of_the_screen_is_in_english() {
    let (dir, clock, mut c) = open("view");
    let tick = |c: &mut Controller<ManualClock>, ms: i64| {
        clock.advance(ms);
        c.tick()
    };
    check_view("처음", &mut c);
    assert_eq!(c.view().status_line, "Focus · Ready");
    c.handle(Cmd::AddTask("Write the report".into()));
    let id = c.view().tasks[0].id;
    c.handle(Cmd::ClickTask(id));
    c.handle(Cmd::BeginEdit(id));
    c.handle(Cmd::EditEstimate(2));
    check_view("수정", &mut c);
    c.handle(Cmd::SaveEdit { title: String::new() });
    check_view("빈 제목 오류", &mut c);
    c.handle(Cmd::CancelEdit);
    c.handle(Cmd::AdjustLength(5));
    assert_eq!(c.view().length_note, "30 min this time · default 25 min");
    c.handle(Cmd::Toggle);
    check_view("진행 중", &mut c);
    assert_eq!(c.timer_view().title, format!("30:00 · Focus — {}", takt_core::APP_NAME));
    c.handle(Cmd::AdjustLength(1));
    check_view("진행 중 길이 바꾸기 거절", &mut c);
    c.handle(Cmd::Reset);
    assert!(c.view().confirm.is_some());
    check_view("버릴지 확인", &mut c);
    c.handle(Cmd::ConfirmNo);
    c.handle(Cmd::Toggle);
    check_view("일시정지", &mut c);
    c.handle(Cmd::Toggle);
    for _ in 0..61 {
        tick(&mut c, 30_000);
    }
    assert_eq!(c.view().status_line, "Focus done · Short break ready");
    check_view("집중 완료", &mut c);
    c.handle(Cmd::Page(Page::Records));
    c.handle(Cmd::RecordFilter { unassigned_only: false });
    let v = c.view();
    assert_eq!((v.records[0].when.as_str(), v.records[0].length.as_str()), ("Today 12:00", "30 min"));
    c.handle(Cmd::AssignRecord { record: v.records[0].id, task: None });
    check_view("미할당 기록", &mut c);
    c.handle(Cmd::DeleteRecord(v.records[0].id));
    check_view("기록 삭제", &mut c);
    c.handle(Cmd::SetDone(id, true));
    c.handle(Cmd::ShowDone(true));
    check_view("완료한 할 일", &mut c);
    c.handle(Cmd::DeleteTask(id));
    assert_eq!(c.view().undo.as_deref(), Some("Deleted “Write the report”"));
    c.handle(Cmd::Help(true));
    check_view("키 도움말", &mut c);
    c.handle(Cmd::Help(false));
    c.handle(Cmd::Palette(true));
    for line in ["", ":t", ":zzz", ":s", ":timer x", ":add", ":quit now", ":stop"] {
        c.handle(Cmd::PaletteEdit(line.into()));
        c.handle(Cmd::PaletteRun(line.into()));
        check_view(line, &mut c);
    }
    c.handle(Cmd::Palette(false));
    c.close_requested();
    check_view("첫 닫기 안내", &mut c);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tables_and_notices_are_in_english() {
    lang::set(Lang::En);
    for c in COMMANDS {
        english(c.name, &format!("{} {}", c.usage(), c.help.get()));
    }
    for r in keymap::help_rows() {
        english("도움말", &format!("{} {} {}", r.group, r.label, r.standard));
    }
    for (name, _) in colors::PRESETS {
        english(name.ko, name.get());
    }
    for v in Voice::ALL {
        english(v.id(), v.label());
    }
    for n in [
        Notice::CloseHint,
        Notice::Quarantined("C:/x/takt.corrupt.db".into()),
        Notice::Restored("2026-12-20".into(), "C:/x/old.db".into()),
        Notice::Recovered,
        Notice::Imported("C:/x/Old".into()),
        Notice::SleepDetected,
        Notice::NextFocus(Some(5 * MIN), 25 * MIN),
        Notice::NextFocus(None, 25 * MIN),
        Notice::StoreError("disk full".into()),
        Notice::BackupError("disk full".into()),
    ] {
        english(&format!("{:?}", n), &n.text());
    }
    for s in [text::restore_failed("x"), text::float_failed("x"), text::open_failed("x"), text::watcher_failed("x"), text::autostart_failed("x")] {
        english("오류", &s);
    }
    for m in [Manual::Checking, Manual::UpToDate, Manual::Failed] {
        english("지금 확인", text::update_answer(m));
    }
    english("새 버전", &text::update_found("0.2.0"));
    english("이어받기", &text::import_failed(std::path::Path::new("C:/x"), "disk full"));
    english("옛 앱", text::old_app_running());
    english("저장 파일", &text::data_file_failed(std::path::Path::new("C:/x"), &takt_store::StoreError::TooNew { found: 9, supported: 1 }.to_string()));
    for m in Mode::ALL {
        for s in [Status::Ready, Status::Running, Status::Paused] {
            for done in [None, Some(Mode::Focus)] {
                english("상태", &text::status_line(m, s, done));
                english("트레이", &format!("{} {}", text::tray_tip(m, s, 90_000, done), text::tray_status(m, s, 90_000)));
            }
        }
    }
}

#[test]
fn english_numbers_and_dates() {
    lang::set(Lang::En);
    assert_eq!(text::duration(75 * MIN), "1 h 15 min");
    assert_eq!(text::duration(120 * MIN), "2 h");
    assert_eq!(text::duration(3_000), "3 s");
    assert_eq!(text::task_progress(3, None), "3×");
    assert_eq!(text::estimate(None), "None");
    let today = noon(0);
    assert_eq!(text::record_when(LocalTime { day: 3, ..today }, today), "Dec 3 12:00");
    assert_eq!(text::record_when(LocalTime { year: 2025, month: 1, ..today }, today), "2025-01-22 12:00");
}

/// 영어 목록에는 단위가 "min"으로 보이므로 그대로 따라 적어도 된다.
#[test]
fn timer_command_accepts_units() {
    lang::set(Lang::En);
    for line in [":timer 5", ":timer 5 min", ":timer 5min", ":timer 5m", ":timer 5분"] {
        assert_eq!(command::parse(line), Ok(Some(command::Command::Timer(5))), "{}", line);
    }
    assert!(command::parse(":timer min").is_err());
}

/// 고정 문구 표(strings.slint): 두 언어가 다 있고, 영어 쪽에 한국어가 섞이지 않았고, 다른 화면 파일에 문구가 따로 없는지.
#[test]
fn slint_strings_have_both_languages() {
    let src = include_str!("../ui/strings.slint");
    let mut pairs = 0;
    for line in src.lines().map(str::trim).filter(|l| l.starts_with("out property <string>")) {
        let (name, value) = line["out property <string>".len()..].split_once(':').unwrap();
        let q: Vec<&str> = value.split('"').collect();
        assert!(["t(", "f("].contains(&q[0].trim()) && q.len() >= 5 && q[2].trim() == ",", "t(\"한국어\", \"영어\") 꼴이 아님: {}", line);
        assert!(hangul(q[1]), "한국어가 없음: {}", line);
        english(name, q[3]);
        pairs += 1;
    }
    assert!(pairs > 90, "{}", pairs);
    for (file, src) in [("main.slint", include_str!("../ui/main.slint")), ("widgets.slint", include_str!("../ui/widgets.slint"))] {
        for (i, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            // FocusTrack.name은 시험 도구만 읽는다.
            let shown = code.split('"').skip(1).step_by(2).any(hangul) && !code.contains("FocusTrack.name");
            assert!(!shown, "{}:{} 문구는 strings.slint에 둔다: {}", file, i + 1, line);
        }
    }
}
