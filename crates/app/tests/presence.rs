//! What Discord shows: no wrong time is left behind in any state of the timer, and nothing that must not be sent gets in.
//! The strings of each language are checked by language.rs.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::presence::{config, DISCORD_APP_ID, ENV_APP_ID, ENV_PIPE};
use takt_app::{Cmd, Controller};
use takt_core::{Action, Mode, Now};
use takt_platform::discord::{activity_json, PIPE_PREFIX};
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

const MIN: i64 = 60_000;
/// 2026-12-22 03:00 UTC (seconds)
const T0: i64 = 1_797_908_400;

struct T {
    dir: PathBuf,
    clock: ManualClock,
    c: Controller<ManualClock>,
}

impl T {
    /// A new app with Discord status turned on.
    fn on() -> T {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("takt-presence-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).unwrap();
        let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: T0 * 1000 });
        let mut c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), |_| LocalTime::default()).unwrap();
        c.handle(Cmd::SetDiscord(true));
        T { dir, clock, c }
    }
    fn pass(&mut self, ms: i64) {
        self.clock.advance(ms);
        self.c.tick();
    }
    fn shown(&mut self) -> Option<(String, String, Option<i64>)> {
        self.c.activity().map(|a| (a.details, a.state, a.end_unix_s.map(|e| e - T0)))
    }
    #[track_caller]
    fn check(&mut self, details: &str, state: &str, end: Option<i64>) {
        assert_eq!(self.shown(), Some((details.into(), state.into(), end)));
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn off_by_default_and_remembered() {
    let mut t = T::on();
    t.c.handle(Cmd::Toggle);
    assert!(t.c.activity().is_some());
    t.c.handle(Cmd::SetDiscord(false));
    assert_eq!(t.c.activity(), None, "nothing when turned off");
    t.c.handle(Cmd::SetDiscord(true));
    let open = |p: &str| Controller::open(&t.dir.join(p), t.clock.clone(), Options::default(), |_| LocalTime::default()).unwrap();
    assert!(!open("new.db").prefs().discord_on, "off at first");
    assert!(open("takt.db").prefs().discord_on, "turning it on is remembered");
}

#[test]
fn follows_start_pause_resume_and_reset() {
    let mut t = T::on();
    assert_eq!(t.shown(), None, "ready");
    t.c.handle(Cmd::Toggle);
    t.check("집중 중", "4회 중 0회 완료", Some(25 * 60));
    // The end time stays the same as time passes (there is nothing to send again)
    let first = t.c.activity().unwrap();
    for _ in 0..90 {
        t.pass(997);
        assert!(first.same_as(&t.c.activity().unwrap()));
    }
    t.c.handle(Cmd::Toggle);
    t.check("집중 일시정지", "4회 중 0회 완료", None);
    t.pass(10 * MIN);
    t.check("집중 일시정지", "4회 중 0회 완료", None);
    // The end time moves back by the length of the pause
    t.c.handle(Cmd::Toggle);
    t.check("집중 중", "4회 중 0회 완료", Some(35 * 60));
    // Reset (still running until the confirmation prompt is answered)
    t.c.handle(Cmd::Reset);
    assert!(t.shown().is_some());
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.shown(), None);
}

#[test]
fn done_count_matches_the_screen() {
    let mut t = T::on();
    t.c.handle(Cmd::SettingAutoBreaks(true));
    t.c.handle(Cmd::SettingAutoFocus(true));
    t.c.handle(Cmd::Toggle);
    let mut end = 0;
    let same = |t: &mut T, name: &str, n: u32, end: Option<i64>| {
        t.check(name, &format!("4회 중 {}회 완료", n), end);
        assert_eq!(t.c.view().cycle, format!("{} / 4", n), "the same count as the app shows");
    };
    for n in 1..=4 {
        end += 25 * 60;
        same(&mut t, "집중 중", n - 1, Some(end));
        t.pass(25 * MIN);
        let (name, len) = if n == 4 { ("긴 휴식 중", 15) } else { ("휴식 중", 5) };
        end += len * 60;
        same(&mut t, name, n, Some(end));
        t.pass(len * MIN);
    }
    // A new cycle once the long break ends
    same(&mut t, "집중 중", 0, Some(end + 25 * 60));
    t.pass(25 * MIN);
    t.pass(5 * MIN);
    end += 55 * 60;
    same(&mut t, "집중 중", 1, Some(end));
    // Discarding the focus session and skipping to a break gives the ready state: the earlier time is not left behind, and the
    // finished count stays as it is
    t.c.handle(Cmd::SwitchMode(Mode::LongBreak));
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.shown(), None);
    t.c.handle(Cmd::Toggle);
    same(&mut t, "긴 휴식 중", 1, Some(end - 25 * 60 + 15 * 60));
    t.c.handle(Cmd::Toggle);
    same(&mut t, "긴 휴식 일시정지", 1, None);
}

#[test]
fn completion_without_auto_start_clears() {
    let mut t = T::on();
    t.c.handle(Cmd::Toggle);
    t.pass(25 * MIN);
    assert_eq!(t.shown(), None);
}

#[test]
fn sleep_and_clock_change_leave_no_wrong_time() {
    let mut t = T::on();
    t.c.handle(Cmd::Toggle);
    t.pass(5 * MIN);
    t.c.system(Action::SystemSuspend);
    t.check("집중 일시정지", "4회 중 0회 완료", None);
    t.clock.sleep(60 * MIN);
    t.c.system(Action::SystemResume);
    t.check("집중 일시정지", "4회 중 0회 완료", None);
    t.c.handle(Cmd::Toggle);
    t.check("집중 중", "4회 중 0회 완료", Some(85 * 60));
    // Sleep without a notification: paused at the first check after waking up
    t.clock.sleep(10 * MIN);
    t.c.tick();
    t.check("집중 일시정지", "4회 중 0회 완료", None);
    // Setting the PC clock 1 hour ahead moves the end time with it
    t.c.handle(Cmd::Toggle);
    let before = t.c.activity().unwrap();
    let now = t.clock.get();
    t.clock.set(Now { wall_ms: now.wall_ms + 60 * MIN, ..now });
    let after = t.c.activity().unwrap();
    assert!(!before.same_as(&after));
    assert_eq!(after.end_unix_s.unwrap() - before.end_unix_s.unwrap(), 3600);
}

#[test]
fn task_names_never_leave_the_app() {
    let mut t = T::on();
    t.c.handle(Cmd::AddTask("비밀 프로젝트".into()));
    let id = t.c.view().tasks[0].id;
    t.c.handle(Cmd::ClickTask(id));
    t.c.handle(Cmd::Toggle);
    assert!(t.c.view().session_target.contains("비밀 프로젝트"));
    let sent = activity_json(1, t.c.activity().as_ref(), 1);
    let expect = format!(
        r#"{{"cmd":"SET_ACTIVITY","nonce":"1","args":{{"pid":1,"activity":{{"details":"집중 중","state":"4회 중 0회 완료","timestamps":{{"end":{}}}}}}}}}"#,
        T0 + 25 * 60
    );
    assert_eq!(sent, expect, "this is all that is sent");
}

#[test]
fn needs_an_id_and_test_runs_stay_away_from_the_real_discord() {
    let env = |id: Option<&'static str>, pipe: Option<&'static str>| {
        move |k: &str| match k {
            ENV_APP_ID => id.map(String::from),
            ENV_PIPE => pipe.map(String::from),
            _ => None,
        }
    };
    let get = |other, id, pipe| config(other, env(id, pipe)).map(|c| (c.app_id, c.pipe));
    assert_eq!(get(false, None, None), Some((DISCORD_APP_ID.into(), PIPE_PREFIX.into())));
    assert_eq!(get(true, None, None), None, "a test or demo run with another data folder");
    assert_eq!(get(true, None, Some("")), None);
    assert_eq!(get(true, Some("12"), Some("fake-")), Some(("12".into(), "fake-".into())));
    assert_eq!(get(false, Some(""), None), None, "no ID, no feature");
    assert_eq!(get(false, Some("abc"), Some("fake-")), None);
}
