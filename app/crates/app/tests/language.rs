//! 언어 설정: 저장, 다시 열기, 보이던 안내까지 바로 바뀌는지. 언어가 프로세스에 하나라 시험 하나로 둔다.

use takt_app::{Cmd, Controller};
use takt_core::{lang, Lang, Now};
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

fn utc(_: i64) -> LocalTime {
    LocalTime::default()
}

#[test]
fn language_setting_is_saved_and_applies_at_once() {
    let dir = std::env::temp_dir().join(format!("takt-lang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("takt.db");
    let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
    let open = || Controller::open(&db, clock.clone(), Options::default(), utc).unwrap();

    let mut c = open();
    assert_eq!(c.prefs().lang, None, "처음은 시스템 언어");
    assert_eq!(lang::current(), Lang::Ko, "시스템을 따를 때 controller는 언어를 바꾸지 않는다");
    c.handle(Cmd::AddTask("보고서".into()));
    let id = c.view().tasks[0].id;
    c.handle(Cmd::DeleteTask(id));
    c.close_requested();
    let ko = c.view();
    assert_eq!((ko.primary.as_str(), ko.undo.as_deref()), ("시작", Some("‘보고서’을(를) 지웠습니다")));
    assert!(ko.notice.unwrap().starts_with("창을 닫아도"));

    c.handle(Cmd::SetLang(Some(Lang::En)));
    let en = c.view();
    assert_eq!((en.primary.as_str(), en.undo.as_deref()), ("Start", Some("Deleted “보고서”")), "할 일 제목은 그대로");
    assert!(en.notice.unwrap().starts_with("Closing the window"), "이미 떠 있던 안내도 바뀐다");
    assert!(c.has_close_hint(), "안내의 단추도 그대로");
    drop(c);

    lang::set(Lang::Ko);
    let mut c = open();
    assert_eq!((c.prefs().lang, lang::current()), (Some(Lang::En), Lang::En), "다시 열어도 고른 언어");
    c.handle(Cmd::SetLang(Some(Lang::Ko)));
    assert_eq!(c.view().primary, "시작");
    c.handle(Cmd::SetLang(None));
    // 한 칸씩 넘기면 시스템과 가진 언어를 모두 한 번씩 지나 제자리로 온다.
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
