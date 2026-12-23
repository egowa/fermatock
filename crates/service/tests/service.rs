//! Integration tests of the service (core + store). A virtual clock and temporary files.

use std::path::PathBuf;
use takt_core::{Action, Mode, Now, Settings, SoundCue, Status};
use takt_service::{Event, ManualClock, Options, Service, CHECKPOINT_EVERY_MS};

const MIN: i64 = 60_000;
const T0: Now = Now { mono_ms: 10_000_000, boot_ms: 20_000_000, wall_ms: 1_798_243_200_000 };

struct TempDir(PathBuf);
impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("takt-svc-test-{}-{}-{}", std::process::id(), name, n));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn db(&self) -> PathBuf {
        self.0.join("takt.db")
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(d: &TempDir, c: &ManualClock) -> Service<ManualClock> {
    Service::open(&d.db(), c.clone(), Options::default()).unwrap()
}

/// Reads the timer state saved by the service straight from the file.
fn saved_remaining(d: &TempDir) -> (String, i64) {
    let c = rusqlite::Connection::open(d.db()).unwrap();
    c.query_row("SELECT status, remaining_ms FROM timer_state WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn record_count(d: &TempDir) -> i64 {
    let c = rusqlite::Connection::open(d.db()).unwrap();
    c.query_row("SELECT COUNT(*) FROM focus_records", [], |r| r.get(0)).unwrap()
}

#[test]
fn first_open_is_focus_ready_25min_and_saved() {
    let d = TempDir::new("first");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    let snap = s.snapshot();
    assert_eq!((snap.mode, snap.status, snap.remaining_ms), (Mode::Focus, Status::Ready, 25 * MIN));
    assert!(s.open_info().report.created);
    assert_eq!(saved_remaining(&d), ("ready".into(), 25 * MIN));
}

#[test]
fn transitions_are_saved_immediately() {
    let d = TempDir::new("transitions");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    assert_eq!(saved_remaining(&d).0, "running");
    c.advance(MIN);
    s.dispatch(Action::Pause).unwrap();
    assert_eq!(saved_remaining(&d), ("paused".into(), 24 * MIN));
    s.dispatch(Action::Reset).unwrap();
    assert_eq!(saved_remaining(&d), ("ready".into(), 25 * MIN));
}

#[test]
fn checkpoint_every_30s_while_running_and_wake_schedule() {
    let d = TempDir::new("checkpoint");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    assert_eq!(s.next_wake_mono(), Some(T0.mono_ms + CHECKPOINT_EVERY_MS), "next wake-up = checkpoint");
    c.advance(29_000);
    s.tick();
    assert_eq!(saved_remaining(&d).1, 25 * MIN, "nothing is saved before 30 seconds");
    c.advance(1_000);
    s.tick();
    assert_eq!(saved_remaining(&d), ("running".into(), 25 * MIN - 30_000));
    // Just before the end it wakes at the completion time
    c.advance(25 * MIN - 30_000 - 10_000);
    s.tick();
    assert_eq!(s.next_wake_mono(), Some(c.get().mono_ms + 10_000));
    s.dispatch(Action::Pause).unwrap();
    assert_eq!(s.next_wake_mono(), None, "nothing to wake for unless Running");
}

#[test]
fn completion_is_committed_before_sound_and_only_once() {
    let d = TempDir::new("complete");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(25 * MIN);
    let ev = s.tick();
    assert!(ev.contains(&Event::Sound(SoundCue::FocusDone)));
    assert_eq!(record_count(&d), 1, "the record is already in the file when the sound event comes out");
    assert_eq!(saved_remaining(&d), ("ready".into(), 5 * MIN));
    for _ in 0..50 {
        c.advance(1_000);
        assert!(!s.tick().iter().any(|e| matches!(e, Event::Sound(_))));
    }
    assert_eq!(record_count(&d), 1);
    let cycle: i64 =
        rusqlite::Connection::open(d.db()).unwrap().query_row("SELECT cycle_count FROM timer_state", [], |r| r.get(0)).unwrap();
    assert_eq!(cycle, 1, "the counter is in the same transaction too");
}

#[test]
fn quit_then_reopen_restores_paused_with_same_remaining() {
    let d = TempDir::new("quit");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(7 * MIN + 1_234);
    s.shutdown();
    drop(s);
    c.advance(3 * 60 * MIN); // 3 hours while the app was off
    let mut s = open(&d, &c);
    assert!(!s.open_info().recovered_from_running);
    let snap = s.snapshot();
    assert_eq!((snap.status, snap.remaining_ms), (Status::Paused, 18 * MIN - 1_234));
    s.dispatch(Action::Resume).unwrap();
    c.advance(18 * MIN - 1_234);
    s.tick();
    assert_eq!(record_count(&d), 1);
}

#[test]
fn crash_restores_last_checkpoint_as_paused_and_persists_it() {
    let d = TempDir::new("crash");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    for _ in 0..5 {
        c.advance(30_000);
        s.tick();
    }
    c.advance(20_000); // 20 seconds after the last checkpoint
    drop(s); // gone without a shutdown = abnormal exit
    c.advance(10 * MIN); // downtime
    let mut s = open(&d, &c);
    assert!(s.open_info().recovered_from_running);
    let snap = s.snapshot();
    assert_eq!((snap.status, snap.remaining_ms), (Status::Paused, 25 * MIN - 150_000), "at most 30 seconds lost; downtime is not credited");
    assert_eq!(saved_remaining(&d).0, "paused", "saved as Paused right after the restore");
    assert_eq!(record_count(&d), 0);
}

#[test]
fn crash_right_after_completion_does_not_duplicate() {
    let d = TempDir::new("crash2");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.set_settings_unchecked(Settings { auto_start_breaks: true, auto_start_focus: true, ..Settings::default() }).unwrap();
    s.dispatch(Action::Start).unwrap();
    c.advance(25 * MIN);
    s.tick();
    drop(s);
    let mut s = open(&d, &c);
    let snap = s.snapshot();
    assert_eq!((snap.mode, snap.status), (Mode::ShortBreak, Status::Paused), "the auto-started break is restored as paused");
    c.advance(10 * MIN);
    s.tick();
    assert_eq!(record_count(&d), 1, "the completion is not recorded again");
}

#[test]
fn virtual_suspend_notice_pauses_and_survives_restart() {
    // When a platform notification arrives as an Action (a virtual notification)
    let d = TempDir::new("suspend");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(2 * MIN);
    s.dispatch(Action::SystemSuspend).unwrap();
    assert_eq!(saved_remaining(&d), ("paused".into(), 23 * MIN), "saved immediately on the sleep notification");
    c.sleep(60 * MIN);
    s.dispatch(Action::SystemResume).unwrap();
    assert_eq!(s.snapshot().status, Status::Paused, "still paused after waking (D-04)");
    drop(s);
    let mut s = open(&d, &c);
    assert_eq!(s.snapshot().remaining_ms, 23 * MIN);
}

#[test]
fn missed_suspend_notice_is_caught_by_safety_net() {
    let d = TempDir::new("missed");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(MIN);
    s.tick();
    c.sleep(45 * MIN); // sleep without a notification
    c.advance(5_000);
    let ev = s.tick();
    assert!(ev.iter().any(|e| matches!(e, Event::SleepDetected { .. })));
    assert_eq!(saved_remaining(&d), ("paused".into(), 24 * MIN - 5_000));
}

#[test]
fn clock_going_backwards_is_clamped() {
    let d = TempDir::new("backwards");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(5 * MIN);
    let r1 = s.snapshot().remaining_ms;
    let mut back = c.get();
    back.mono_ms -= 3 * MIN;
    c.set(back);
    assert_eq!(s.snapshot().remaining_ms, r1);
}

#[test]
fn settings_update_persists_and_invalid_is_rejected() {
    let d = TempDir::new("settings");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    let new = Settings { focus_ms: 5 * MIN, ..Settings::default() };
    s.dispatch(Action::UpdateSettings(new.clone())).unwrap();
    assert_eq!(s.snapshot().remaining_ms, 5 * MIN, "the new focus length applies to the ready session");
    assert!(s.dispatch(Action::UpdateSettings(Settings { long_break_interval: 0, ..Settings::default() })).is_err());
    drop(s);
    let s = open(&d, &c);
    assert_eq!(s.settings(), &new);
}

#[test]
fn d02_task_selection_rules_through_service() {
    let d = TempDir::new("tasks");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    let a = s.store_mut().add_task("보고서", None, T0.wall_ms).unwrap();
    let b = s.store_mut().add_task("메일", None, T0.wall_ms).unwrap();
    assert!(s.select_task(Some(999)).is_err(), "a task that does not exist");
    s.select_task(Some(a)).unwrap();
    s.dispatch(Action::Start).unwrap();
    s.set_task_done(a, true).unwrap(); // marked completed midway → the selection is cleared
    assert_eq!(s.snapshot().selected_task, None);
    assert!(s.select_task(Some(a)).is_err(), "a completed task cannot be selected");
    s.select_task(Some(b)).unwrap();
    s.delete_task(b).unwrap(); // deleted midway → the selection is cleared
    assert_eq!(s.snapshot().selected_task, None);
    c.advance(25 * MIN);
    s.tick();
    let rows = s.store().list_records(true, 10).unwrap();
    assert_eq!(rows.len(), 1, "recorded as unassigned");
}

#[test]
fn completion_with_selected_task_counts_for_that_task() {
    let d = TempDir::new("selected-task");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    let a = s.store_mut().add_task("공부", Some(3), T0.wall_ms).unwrap();
    s.select_task(Some(a)).unwrap();
    s.dispatch(Action::Start).unwrap();
    c.advance(10 * MIN);
    s.dispatch(Action::Pause).unwrap();
    c.advance(10 * MIN);
    s.dispatch(Action::Resume).unwrap();
    c.advance(15 * MIN);
    s.tick();
    let t = &s.store().list_tasks(false).unwrap()[0];
    assert_eq!((t.focus_count, t.focus_ms), (1, 25 * MIN));
}

#[test]
fn store_failure_is_reported_and_record_is_retried() {
    let d = TempDir::new("busy");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.store().set_busy_timeout(50).unwrap();
    s.dispatch(Action::Start).unwrap();
    // The completion happens while another connection holds the write lock.
    let blocker = rusqlite::Connection::open(d.db()).unwrap();
    blocker.execute_batch("BEGIN EXCLUSIVE;").unwrap();
    c.advance(25 * MIN);
    let ev = s.tick();
    assert!(ev.iter().any(|e| matches!(e, Event::StoreError(_))), "a failure must not be silent: {:?}", ev);
    assert!(s.snapshot().store_error.is_some());
    blocker.execute_batch("ROLLBACK;").unwrap();
    drop(blocker);
    s.dispatch(Action::Start).unwrap(); // the next save writes the pending record along with it
    assert_eq!(record_count(&d), 1);
    assert!(s.snapshot().store_error.is_none());
}

#[test]
fn daily_backup_on_open() {
    let d = TempDir::new("backup");
    let c = ManualClock::new(T0);
    let dir = d.0.join("backups");
    let opts = Options { backup: Some((dir.clone(), "2026-12-21".into())), ..Default::default() };
    let s = Service::open(&d.db(), c.clone(), opts.clone()).unwrap();
    assert!(s.open_info().backup_made.is_some());
    drop(s);
    let s = Service::open(&d.db(), c.clone(), opts).unwrap();
    assert!(s.open_info().backup_made.is_none(), "the second start of the day makes no backup");
    assert!(dir.join("takt-2026-12-21.db").exists());
}

#[test]
fn c6_record_assignment_does_not_touch_cycle() {
    let d = TempDir::new("c6");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    let a = s.store_mut().add_task("A", None, T0.wall_ms).unwrap();
    s.dispatch(Action::Start).unwrap();
    c.advance(25 * MIN);
    s.tick();
    let id = s.store().list_records(false, 1).unwrap()[0].id;
    s.store().assign_record(id, Some(a)).unwrap();
    s.store().delete_record(id, T0.wall_ms).unwrap();
    assert_eq!(s.snapshot().cycle_count, 1);
}

/// No backup on the day a damaged file was quarantined and the app started fresh (so that the empty file does not push out an old backup).
#[test]
fn no_backup_right_after_quarantine() {
    let d = TempDir::new("quarantine-backup");
    let c = ManualClock::new(T0);
    let dir = d.0.join("backups");
    std::fs::write(d.db(), b"garbage garbage garbage garbage garbage").unwrap();
    let opts = Options { backup: Some((dir.clone(), "2026-12-21".into())), ..Default::default() };
    let s = Service::open(&d.db(), c.clone(), opts.clone()).unwrap();
    assert!(s.open_info().report.quarantined.is_some());
    assert!(s.open_info().backup_made.is_none());
    assert!(!dir.join("takt-2026-12-21.db").exists());
}
