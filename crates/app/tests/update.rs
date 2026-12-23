//! Update notice: when the check runs, what is shown and when, and that turning it off really stops the check. No network is
//! used (the request is tested by https in platform, the real executable by tools/test_update.py).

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

/// A version newer than the current one by `up`.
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
    /// Waits until the check is due, starts it and gives `got` as the answer.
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
    assert_eq!(t.c.next_update(), Next::Wait(FIRST_DELAY_MS), "does not check right at startup");
    t.clock.advance(FIRST_DELAY_MS);
    assert_eq!(t.c.next_update(), Next::Start);
    assert_eq!(t.c.next_update(), Next::Idle, "does not check again while a check is running");
    t.c.update_finished(None);
    assert_eq!((t.found(), t.answer()), (None, Manual::None), "a failed automatic check is silent");
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS));
    // Only once a day, even when the app is started several times or was killed during a check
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
    t.set_wall(-5_000); // the clock was set back a little by a time correction
    assert!(matches!(t.c.next_update(), Next::Wait(ms) if ms >= EVERY_MS));
    t.set_wall(-400 * 24 * HOUR); // the recorded time is now far in the future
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
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "shown after a restart without checking again");
    t.ask(None);
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "stays when a later check fails");
    t.ask(Some(Release::current()));
    assert_eq!(t.found(), None, "when the release is withdrawn, the notice goes too");
}

#[test]
fn news_waits_until_the_focus_is_over() {
    let mut t = T::new();
    t.c.handle(Cmd::Toggle);
    t.ask(Some(newer(1)));
    assert_eq!(t.found(), None, "during focus");
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.found(), None, "while focus is paused");
    t.c.handle(Cmd::Toggle);
    t.clock.advance(25 * MIN);
    t.c.tick();
    assert_eq!(t.found().as_deref(), Some("99.1.0"), "after the focus session ends");
    // A notice that was already showing stays during the next focus session
    t.c.handle(Cmd::SwitchMode(takt_core::Mode::Focus));
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
    t.c.handle(Cmd::Reset);
    t.c.handle(Cmd::ConfirmYes);
    // During a break it is shown at once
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
    assert_eq!(t.found(), None, "even after a restart and another check");
    t.ask(Some(newer(2)));
    assert_eq!(t.found().as_deref(), Some("99.2.0"), "a newer version is announced");
    t.c.handle(Cmd::SkipUpdate);
    t.c.handle(Cmd::CheckUpdate);
    assert_eq!(t.c.next_update(), Next::Start);
    t.c.update_finished(Some(newer(2)));
    assert_eq!(t.found().as_deref(), Some("99.2.0"), "a manual check shows a skipped version too");
}

#[test]
fn check_now_answers_at_once() {
    let mut t = T::new();
    t.c.handle(Cmd::Page(Page::Settings));
    let now = |t: &mut T, got| {
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!(t.answer(), Manual::Checking);
        assert_eq!(t.c.next_update(), Next::Start, "does not wait");
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!(t.c.next_update(), Next::Idle, "pressed several times, checked once");
        t.c.update_finished(got);
        t.answer()
    };
    assert_eq!(now(&mut t, None), Manual::Failed);
    assert_eq!(now(&mut t, Some(Release::current())), Manual::UpToDate);
    assert_eq!(t.c.next_update(), Next::Wait(EVERY_MS), "a manual check restarts the one-day wait");
    t.c.handle(Cmd::Page(Page::Tasks));
    assert_eq!(t.answer(), Manual::None, "leaving the screen clears the answer");
    // The answer to a manual check is shown even during focus
    t.c.handle(Cmd::Toggle);
    assert_eq!(now(&mut t, Some(newer(1))), Manual::None);
    assert_eq!(t.found().as_deref(), Some("99.1.0"));
    // Pressing it while an automatic check is running uses that check's answer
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
    assert!(t.c.prefs().update_on, "on at first");
    t.ask(Some(newer(1)));
    assert!(t.found().is_some());
    t.c.handle(Cmd::SetUpdateCheck(false));
    assert_eq!(t.found(), None, "turning it off removes the notice too");
    for _ in 0..3 {
        t.clock.advance(3 * EVERY_MS);
        t.c.handle(Cmd::CheckUpdate);
        assert_eq!((t.c.next_update(), t.answer()), (Next::Idle, Manual::None), "pressing Check now does not check either");
        t.restart();
    }
    assert!(!t.c.prefs().update_on, "turning it off is remembered");
    // Turning it off during a check discards the answer that arrives late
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
