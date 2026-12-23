//! Language setting: it is saved, survives reopening, and changes even a notice that is already showing. The text sent to
//! Discord follows it too. The language is one per process, so the tests run one at a time (`ONE`).

use std::sync::Mutex;
use takt_app::{Cmd, Controller};
use takt_core::{lang, Lang, Mode, Now};
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

static ONE: Mutex<()> = Mutex::new(());

fn utc(_: i64) -> LocalTime {
    LocalTime::default()
}

#[test]
fn language_setting_is_saved_and_applies_at_once() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    lang::set(Lang::Ko);
    let dir = std::env::temp_dir().join(format!("takt-lang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("takt.db");
    let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
    let open = || Controller::open(&db, clock.clone(), Options::default(), utc).unwrap();

    let mut c = open();
    assert_eq!(c.prefs().lang, None, "starts with the system language");
    assert_eq!(lang::current(), Lang::Ko, "when following the system, the controller does not change the language");
    c.handle(Cmd::AddTask("보고서".into()));
    let id = c.view().tasks[0].id;
    c.handle(Cmd::DeleteTask(id));
    c.close_requested();
    let ko = c.view();
    assert_eq!((ko.primary.as_str(), ko.undo.as_deref()), ("시작", Some("‘보고서’을(를) 지웠습니다")));
    assert!(ko.notice.unwrap().starts_with("창을 닫아도"));

    c.handle(Cmd::SetLang(Some(Lang::En)));
    let en = c.view();
    assert_eq!((en.primary.as_str(), en.undo.as_deref()), ("Start", Some("Deleted “보고서”")), "the task title stays as it is");
    assert!(en.notice.unwrap().starts_with("Closing the window"), "a notice that was already showing changes too");
    assert!(c.has_close_hint(), "the notice keeps its button");
    drop(c);

    lang::set(Lang::Ko);
    let mut c = open();
    assert_eq!((c.prefs().lang, lang::current()), (Some(Lang::En), Lang::En), "the chosen language survives reopening");
    c.handle(Cmd::SetLang(Some(Lang::Ko)));
    assert_eq!(c.view().primary, "시작");
    c.handle(Cmd::SetLang(None));
    // Stepping one at a time passes System and every available language once and comes back to where it started.
    for l in Lang::ALL.iter().copied().map(Some).chain([None]) {
        c.handle(Cmd::LangBy(1));
        assert_eq!(c.prefs().lang, l);
    }
    c.handle(Cmd::LangBy(-1));
    assert_eq!(c.prefs().lang, Lang::ALL.last().copied());
    c.handle(Cmd::LangBy(1));
    drop(c);
    assert_eq!(open().prefs().lang, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn discord_text_follows_the_language_and_fits() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("takt-lang-discord-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
    let mut c = Controller::open(&dir.join("takt.db"), clock, Options::default(), utc).unwrap();
    c.handle(Cmd::SetDiscord(true));
    let mut seen = Vec::new();
    for m in Mode::ALL {
        c.handle(Cmd::SwitchMode(m));
        for _ in 0..2 {
            c.handle(Cmd::Toggle); // start, then pause
            for l in Lang::ALL {
                c.handle(Cmd::SetLang(Some(*l)));
                let a = c.activity().unwrap();
                for s in [&a.details, &a.state] {
                    assert!((2..=128).contains(&s.chars().count()), "not a length Discord accepts: {}", s);
                }
                if *l == Lang::En {
                    seen.push(format!("{} / {}", a.details, a.state));
                }
            }
        }
        c.handle(Cmd::Reset);
        c.handle(Cmd::ConfirmYes);
    }
    let en = ["Focusing", "Focus paused", "On a break", "Break paused", "On a long break", "Long break paused"];
    assert_eq!(seen, en.map(|d| format!("{} / 0 of 4 sessions done", d)));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
