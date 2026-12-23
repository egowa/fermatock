//! 새 버전 알림: 언제 묻는지, 무엇을 언제 보이는지, 끄면 정말 묻지 않는지. 네트워크는 쓰지 않는다
//! (요청은 platform의 https, 실제 실행 파일은 tools/test_update.py가 본다).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::update::{Manual, Next, Release, EVERY_MS, FIRST_DELAY_MS};
use takt_app::{Cmd, Controller, Page};
use takt_core::Now;
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;

struct T {
    dir: PathBuf,
    clock: ManualClock,
    c: Controller<ManualClock>,
}

fn open(dir: &std::path::Path, clock: &ManualClock) -> Controller<ManualClock> {
    let mut c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), |_| LocalTime::default()).unwrap();
    c.enable_updates(FIRST_DELAY_MS);
    c
}

/// 지금보다 `up`만큼 새로운 버전.
fn newer(up: u32) -> Release {
    Release::parse(&format!("v99.{}.0", up)).unwrap()
}

impl T {
    fn new() -> T {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("takt-update-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).unwrap();
        let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
        T { c: open(&dir, &clock), dir, clock }
    }
    fn set_wall(&self, by: i64) {
        let now = self.clock.get();
        self.clock.set(Now { wall_ms: now.wall_ms + by, ..now });
    }
    fn restart(&mut self) {
        self.c = open(&self.dir, &self.clock);
    }
    /// 때가 될 때까지 기다렸다가 묻고 `got`을 답으로 준다.
    fn ask(&mut self, got: Option<Release>) {
        if let Next::Wait(ms) = self.c.next_update() {
            self.clock.advance(ms);
            assert_eq!(self.c.next_update(), Next::Start);
        }
        self.c.update_finished(got);
    }
    fn found(&mut self) -> Option<String> {
        self.c.view().update.unwrap().found.map(|r| r.number())
    }
    fn answer(&mut self) -> Manual {
        self.c.view().update.unwrap().manual
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn asks_a_while_after_start_and_then_once_a_day_even_after_failures() {
    let mut t = T::new();
    assert_eq!(t.c.next_update(), Next::Wait(FIRST_DELAY_MS), "켜자마자 묻지 않는다");
    t.clock.advance(FIRST_DELAY_MS);
    assert_eq!(t.c.next_update(), Next::Start);
    assert_eq!(t.c.next_update(), Next::Idle, "묻는 동안 또 묻지 않는다");
    t.c.update_finished(None);
    assert_eq!((t.found(), t.answer()), (None, Manual::None), "저절로 한 확인의 실패는 조용하다");
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS));
    // 하루 안에 여러 번 켜도, 묻다가 죽었어도 한 번뿐이다
    for _ in 0..5 {
        t.clock.advance(HOUR);
        t.restart();
        assert!(matches!(t.c.next_update(), Next::Wait(ms) if ms > 18 * HOUR));
    }
    t.clock.advance(EVERY_MS);
    assert_eq!(t.c.next_update(), Next::Start);
    t.restart();
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS));
}

#[test]
fn a_wrong_clock_does_not_stop_or_repeat_the_check() {
    let mut t = T::new();
    t.ask(None);
    t.set_wall(-5_000); // 시각 맞추기로 조금 돌아감
    assert!(matches!(t.c.next_update(), Next::Wait(ms) if ms >= EVERY_MS));
    t.set_wall(-400 * 24 * HOUR); // 적힌 때가 먼 앞날이 됨
    assert_eq!(t.c.next_update(), Next::Start);
    t.c.update_finished(None);
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS));
}

#[test]
fn only_a_newer_version_is_shown_and_it_is_remembered() {
    let mut t = T::new();
    for same_or_old in [Release::current(), Release::parse("v0.0.9").unwrap()] {
        t.ask(Some(same_or_old));
        assert_eq!(t.found(), None);
    }
    t.ask(Some(newer(1)));
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
    t.restart();
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "다시 켜도 묻지 않고 보인다");
    t.ask(None);
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "그 뒤 확인에 실패해도 남는다");
    t.ask(Some(Release::current()));
    assert_eq!(t.found(), None, "릴리스를 거둬들이면 알림도 거둔다");
}

#[test]
fn news_waits_until_the_focus_is_over() {
    let mut t = T::new();
    t.c.handle(Cmd::Toggle);
    t.ask(Some(newer(1)));
    assert_eq!(t.found(), None, "집중 중");
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.found(), None, "집중을 잠깐 멈춘 동안");
    t.c.handle(Cmd::Toggle);
    t.clock.advance(25 * MIN);
    t.c.tick();
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "집중이 끝난 뒤");
    // 이미 보이던 것은 다음 집중 동안에도 그대로
    t.c.handle(Cmd::SwitchMode(takt_core::Mode::Focus));
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
    t.c.handle(Cmd::Reset);
    t.c.handle(Cmd::ConfirmYes);
    // 휴식 중에는 바로 보인다
    let mut t = T::new();
    t.c.handle(Cmd::SwitchMode(takt_core::Mode::ShortBreak));
    t.c.handle(Cmd::Toggle);
    t.ask(Some(newer(1)));
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
}

#[test]
fn skipping_hides_only_that_version() {
    let mut t = T::new();
    t.ask(Some(newer(1)));
    assert!(t.found().is_some());
    t.c.handle(Cmd::SkipUpdate);
    assert_eq!(t.found(), None);
    t.restart();
    t.ask(Some(newer(1)));
    assert_eq!(t.found(), None, "다시 켜고 다시 물어도");
    t.ask(Some(newer(2)));
    assert_eq!(t.found().as_deref(), Some("99.2.0"), "더 새로운 버전은 알린다");
    t.c.handle(Cmd::SkipUpdate);
    t.c.handle(Cmd::CheckUpdate);
    assert_eq!(t.c.next_update(), Next::Start);
    t.c.update_finished(Some(newer(2)));
    assert_eq!(t.found().as_deref(), Some("99.2.0"), "직접 물으면 건너뛴 버전도 보인다");
}

#[test]
fn check_now_answers_at_once() {
    let mut t = T::new();
    t.c.handle(Cmd::Page(Page::Settings));
    let now = |t: &mut T, got| {
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!(t.answer(), Manual::Checking);
        assert_eq!(t.c.next_update(), Next::Start, "기다리지 않는다");
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!(t.c.next_update(), Next::Idle, "여러 번 눌러도 한 번");
        t.c.update_finished(got);
        t.answer()
    };
    assert_eq!(now(&mut t, None), Manual::Failed);
    assert_eq!(now(&mut t, Some(Release::current())), Manual::UpToDate);
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS), "직접 확인하면 하루를 새로 센다");
    t.c.handle(Cmd::Page(Page::Tasks));
    assert_eq!(t.answer(), Manual::None, "화면을 옮기면 답을 거둔다");
    // 집중 중이어도 직접 물은 답은 보인다
    t.c.handle(Cmd::Toggle);
    assert_eq!(now(&mut t, Some(newer(1))), Manual::None);
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
    // 저절로 묻는 중에 누르면 그 답을 쓴다
    let mut t = T::new();
    t.clock.advance(FIRST_DELAY_MS);
    assert_eq!(t.c.next_update(), Next::Start);
    t.c.handle(Cmd::CheckUpdate);
    assert_eq!(t.c.next_update(), Next::Idle);
    t.c.update_finished(None);
    assert_eq!((t.answer(), t.c.next_update()), (Manual::Failed, Next::Wait(EVERY_MS)));
}

#[test]
fn off_means_never() {
    let mut t = T::new();
    assert!(t.c.prefs().update_on, "처음에는 켜짐");
    t.ask(Some(newer(1)));
    assert!(t.found().is_some());
    t.c.handle(Cmd::SetUpdateCheck(false));
    assert_eq!(t.found(), None, "끄면 알림도 없다");
    for _ in 0..3 {
        t.clock.advance(3 * EVERY_MS);
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!((t.c.next_update(), t.answer()), (Next::Idle, Manual::None), "지금 확인을 눌러도 묻지 않는다");
        t.restart();
    }
    assert!(!t.c.prefs().update_on, "끈 것을 기억한다");
    // 묻는 중에 끄면 늦게 온 답을 버린다
    let mut t = T::new();
    t.c.handle(Cmd::CheckUpdate);
    assert_eq!(t.c.next_update(), Next::Start);
    t.c.handle(Cmd::SetUpdateCheck(false));
    t.c.update_finished(Some(newer(1)));
    t.c.handle(Cmd::SetUpdateCheck(true));
    assert_eq!((t.found(), t.answer()), (None, Manual::None));
}

#[test]
fn test_and_demo_runs_have_no_check_at_all() {
    let mut t = T::new();
    t.c = Controller::open(&t.dir.join("demo.db"), t.clock.clone(), Options::default(), |_| LocalTime::default()).unwrap();
    t.clock.advance(10 * EVERY_MS);
    t.c.handle(Cmd::CheckUpdate);
    assert_eq!((t.c.next_update(), t.c.view().update), (Next::Idle, None));
}
