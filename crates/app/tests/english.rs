//! English interface: no Korean is left in the text the user sees, and every string exists in both languages.
//! The language is one per process, so every test in this file runs in English (tests that change the language are in language.rs).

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
    assert!(!s.trim().is_empty(), "{}: empty string", what);
    assert!(!hangul(s), "{}: Korean left over: {}", what, s);
}

/// Everything that would be drawn now (all the text of View) and the text that changes every second.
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
    check_view("initial", &mut c);
    assert_eq!(c.view().status_line, "Focus · Ready");
    c.handle(Cmd::AddTask("Write the report".into()));
    let id = c.view().tasks[0].id;
    c.handle(Cmd::ClickTask(id));
    c.handle(Cmd::BeginEdit(id));
    c.handle(Cmd::EditEstimate(2));
    check_view("editing", &mut c);
    c.handle(Cmd::SaveEdit { title: String::new() });
    check_view("empty title error", &mut c);
    c.handle(Cmd::CancelEdit);
    c.handle(Cmd::AdjustLength(5));
    assert_eq!(c.view().length_note, "30 min this time · default 25 min");
    c.handle(Cmd::Toggle);
    check_view("running", &mut c);
    assert_eq!(c.timer_view().title, format!("30:00 · Focus — {}", takt_core::APP_NAME));
    c.handle(Cmd::AdjustLength(1));
    check_view("length change refused while running", &mut c);
    c.handle(Cmd::Reset);
    assert!(c.view().confirm.is_some());
    check_view("discard confirmation", &mut c);
    c.handle(Cmd::ConfirmNo);
    c.handle(Cmd::Toggle);
    check_view("paused", &mut c);
    c.handle(Cmd::Toggle);
    for _ in 0..61 {
        tick(&mut c, 30_000);
    }
    assert_eq!(c.view().status_line, "Focus done · Short break ready");
    check_view("focus finished", &mut c);
    c.handle(Cmd::Page(Page::Records));
    c.handle(Cmd::RecordFilter { unassigned_only: false });
    let v = c.view();
    assert_eq!((v.records[0].when.as_str(), v.records[0].length.as_str()), ("Today 12:00", "30 min"));
    c.handle(Cmd::AssignRecord { record: v.records[0].id, task: None });
    check_view("unassigned record", &mut c);
    c.handle(Cmd::DeleteRecord(v.records[0].id));
    check_view("record deleted", &mut c);
    c.handle(Cmd::SetDone(id, true));
    c.handle(Cmd::ShowDone(true));
    check_view("completed task", &mut c);
    c.handle(Cmd::DeleteTask(id));
    assert_eq!(c.view().undo.as_deref(), Some("Deleted “Write the report”"));
    c.handle(Cmd::Help(true));
    check_view("key help", &mut c);
    c.handle(Cmd::Help(false));
    c.handle(Cmd::Palette(true));
    for line in ["", ":t", ":zzz", ":s", ":timer x", ":add", ":quit now", ":stop"] {
        c.handle(Cmd::PaletteEdit(line.into()));
        c.handle(Cmd::PaletteRun(line.into()));
        check_view(line, &mut c);
    }
    c.handle(Cmd::Palette(false));
    c.close_requested();
    check_view("first close notice", &mut c);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tables_and_notices_are_in_english() {
    lang::set(Lang::En);
    for c in COMMANDS {
        english(c.name, &format!("{} {}", c.usage(), c.help.get()));
    }
    for r in keymap::help_rows(None) {
        english("key help", &format!("{} {} {}", r.group, r.label, r.standard));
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
        english("error", &s);
    }
    for m in [Manual::Checking, Manual::UpToDate, Manual::Failed] {
        english("check now", text::update_answer(m));
    }
    english("new version", &text::update_found("0.2.0"));
    english("carry over", &text::import_failed(std::path::Path::new("C:/x"), "disk full"));
    english("old app", text::old_app_running());
    english("db file", &text::data_file_failed(std::path::Path::new("C:/x"), &takt_store::StoreError::TooNew { found: 9, supported: 1 }.to_string()));
    for m in Mode::ALL {
        for s in [Status::Ready, Status::Running, Status::Paused] {
            for done in [None, Some(Mode::Focus)] {
                english("status", &text::status_line(m, s, done));
                english("tray", &format!("{} {}", text::tray_tip(m, s, 90_000, done), text::tray_status(m, s, 90_000)));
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

/// The English command list shows the unit as "min", so typing it the same way must work too.
#[test]
fn timer_command_accepts_units() {
    lang::set(Lang::En);
    for line in [":timer 5", ":timer 5 min", ":timer 5min", ":timer 5m", ":timer 5분"] {
        assert_eq!(command::parse(line), Ok(Some(command::Command::Timer(5))), "{}", line);
    }
    assert!(command::parse(":timer min").is_err());
}

/// The table of fixed strings (strings.slint): both languages are present, no Korean is mixed into the English side, and the
/// other interface files hold no strings of their own.
#[test]
fn slint_strings_have_both_languages() {
    let src = include_str!("../ui/strings.slint");
    let mut pairs = 0;
    for line in src.lines().map(str::trim).filter(|l| l.starts_with("out property <string>")) {
        let (name, value) = line["out property <string>".len()..].split_once(':').unwrap();
        let q: Vec<&str> = value.split('"').collect();
        assert!(["t(", "f("].contains(&q[0].trim()) && q.len() >= 5 && q[2].trim() == ",", "not t(\"Korean\", \"English\"): {}", line);
        assert!(hangul(q[1]), "no Korean: {}", line);
        english(name, q[3]);
        pairs += 1;
    }
    assert!(pairs > 90, "{}", pairs);
    for (file, src) in [("main.slint", include_str!("../ui/main.slint")), ("widgets.slint", include_str!("../ui/widgets.slint"))] {
        for (i, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            // Only the test tools read FocusTrack.name.
            let shown = code.split('"').skip(1).step_by(2).any(hangul) && !code.contains("FocusTrack.name");
            assert!(!shown, "{}:{} interface strings belong in strings.slint: {}", file, i + 1, line);
        }
    }
}
