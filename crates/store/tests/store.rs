//! Integration tests of the storage layer (against temporary files).
//! The forced-termination test needs a real process, so it is in `tests/kill.rs` of takt-cli.

use std::path::{Path, PathBuf};
use takt_core::{FocusRecord, Mode, Settings, Status, Timer, TimerState};
use takt_store::{Store, StoreError, MIGRATIONS, SCHEMA_VERSION};

/// A temporary folder of its own for each test. Deleted at the end.
struct TempDir(PathBuf);
impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("takt-store-test-{}-{}-{}", std::process::id(), name, n));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn db(&self) -> PathBuf {
        self.0.join("takt.db")
    }
    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> =
            std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NOW: i64 = 1_798_243_200_000;

fn open(p: &Path) -> Store {
    Store::open(p).unwrap().0
}

fn rec(id: &str, task: Option<i64>) -> FocusRecord {
    FocusRecord { session_id: id.into(), task_id: task, duration_ms: 25 * 60_000, completed_at_wall_ms: NOW }
}

fn state_with_cycle(cycle: u32) -> TimerState {
    let mut s = TimerState::initial(&Settings::default());
    s.mode = Mode::ShortBreak;
    s.target_ms = 5 * 60_000;
    s.remaining_ms = s.target_ms;
    s.cycle_count = cycle;
    s.last_completed = Some(Mode::Focus);
    s
}

// ---------- Schema and opening ----------

#[test]
fn fresh_open_creates_schema_with_wal_and_foreign_keys() {
    let d = TempDir::new("fresh");
    let (s, rep) = Store::open(&d.db()).unwrap();
    assert!(rep.created);
    assert_eq!(rep.version, SCHEMA_VERSION);
    assert_eq!(rep.migrated_from, None);
    assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
    let jm: String = s.conn().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(jm, "wal");
    let fk: i64 = s.conn().query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
    assert_eq!(fk, 1);
    let sync: i64 = s.conn().query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap();
    assert_eq!(sync, 2, "synchronous=FULL");
    for t in ["settings", "tasks", "focus_records", "timer_state"] {
        let n: i64 = s.conn().query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1", [t], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "table {}", t);
    }
    assert_eq!(s.integrity_check().unwrap(), "ok");
    assert_eq!(s.load_timer().unwrap(), None, "there is no saved timer state at first");
    assert_eq!(s.get_setting(takt_store::K_VIM).unwrap().as_deref(), Some("0"), "Vim keys are off in a new file");
}

#[test]
fn reopen_does_not_migrate_again() {
    let d = TempDir::new("reopen");
    drop(open(&d.db()));
    let (_, rep) = Store::open(&d.db()).unwrap();
    assert!(!rep.created);
    assert_eq!(rep.migrated_from, None);
    assert!(rep.quarantined.is_none());
}

// ---------- Migrations ----------

const TEST_V2: &str = "ALTER TABLE tasks ADD COLUMN note TEXT; CREATE TABLE v2_marker(x INTEGER);";

#[test]
fn migration_from_older_version_keeps_data() {
    let d = TempDir::new("migrate");
    {
        let (mut s, _) = Store::open_with(&d.db(), &MIGRATIONS[..1]).unwrap();
        s.add_task("마이그레이션 전 할 일", None, NOW).unwrap();
        s.commit_completion(&[rec("s-1", None)], &state_with_cycle(1)).unwrap();
    }
    let migrations = [MIGRATIONS[0], TEST_V2];
    let (s, rep) = Store::open_with(&d.db(), &migrations).unwrap();
    assert_eq!(rep.migrated_from, Some(1));
    assert_eq!(s.schema_version().unwrap(), 2);
    assert_eq!(s.list_tasks(true).unwrap()[0].title, "마이그레이션 전 할 일");
    assert_eq!(s.record_count().unwrap(), 1);
    assert_eq!(s.load_timer().unwrap().unwrap().cycle_count, 1);
}

#[test]
fn failing_migration_rolls_back_and_keeps_file() {
    let d = TempDir::new("migfail");
    {
        let (mut s, _) = Store::open_with(&d.db(), &MIGRATIONS[..1]).unwrap();
        s.add_task("그대로 남아야 함", None, NOW).unwrap();
    }
    let bad = [MIGRATIONS[0], "CREATE TABLE ok_part(x); ALTER TABLE no_such_table ADD COLUMN y;"];
    let err = Store::open_with(&d.db(), &bad).err().expect("must fail");
    assert!(matches!(err, StoreError::Sqlite(_)), "{:?}", err);
    let s = open(&d.db());
    assert_eq!(s.schema_version().unwrap(), 1, "the version did not go up");
    let part: i64 = s.conn().query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='ok_part'", [], |r| r.get(0)).unwrap();
    assert_eq!(part, 0, "the first part of the failed migration is rolled back too");
    assert_eq!(s.list_tasks(true).unwrap().len(), 1);
    assert_eq!(d.files().iter().filter(|f| f.contains("corrupt")).count(), 0, "a failed migration is not damage");
}

#[test]
fn newer_schema_is_refused_and_left_untouched() {
    let d = TempDir::new("toonew");
    drop(open(&d.db()));
    {
        let c = rusqlite::Connection::open(d.db()).unwrap();
        c.pragma_update(None, "user_version", 99).unwrap();
        c.pragma_update(None, "journal_mode", "DELETE").unwrap();
    }
    let before = std::fs::read(d.db()).unwrap();
    let err = Store::open(&d.db()).err().expect("must be refused");
    assert!(matches!(err, StoreError::TooNew { found: 99, supported } if supported == SCHEMA_VERSION), "{:?}", err);
    assert_eq!(std::fs::read(d.db()).unwrap(), before, "the file is not changed");
    assert!(!d.files().iter().any(|f| f.contains("corrupt")));
}

// ---------- Quarantine of a damaged file ----------

#[test]
fn garbage_file_is_quarantined_and_fresh_db_created() {
    let d = TempDir::new("garbage");
    let junk: Vec<u8> = (0..8192u32).map(|i| (i * 31 % 251) as u8).collect();
    std::fs::write(d.db(), &junk).unwrap();
    let (s, rep) = Store::open(&d.db()).unwrap();
    let q = rep.quarantined.clone().expect("must be quarantined");
    assert!(rep.created);
    assert!(rep.quarantine_reason.is_some());
    assert_eq!(std::fs::read(&q).unwrap(), junk, "the original content is kept as it was");
    assert!(q.file_name().unwrap().to_string_lossy().starts_with("takt.corrupt-"));
    assert_eq!(s.integrity_check().unwrap(), "ok");
    assert_eq!(s.record_count().unwrap(), 0);
}

#[test]
fn damaged_pages_are_detected_and_quarantined() {
    let d = TempDir::new("pages");
    {
        let (mut s, _) = Store::open(&d.db()).unwrap();
        for i in 0..400 {
            s.add_task(&format!("할 일 {} {}", i, "가".repeat(40)), None, NOW).unwrap();
        }
        s.conn().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    }
    // Leave the header (the first page) alone and damage later pages.
    let mut bytes = std::fs::read(d.db()).unwrap();
    assert!(bytes.len() > 4096 * 6, "there must be several pages: {}", bytes.len());
    for b in bytes[4096 * 2..4096 * 5].iter_mut() {
        *b = 0xA5;
    }
    std::fs::write(d.db(), &bytes).unwrap();
    let (s, rep) = Store::open(&d.db()).unwrap();
    assert!(rep.quarantined.is_some(), "the damage must be noticed: {:?}", rep);
    assert_eq!(s.list_tasks(true).unwrap().len(), 0, "starts with a new file");
}

#[test]
fn quarantine_moves_wal_side_files_too() {
    let d = TempDir::new("walside");
    std::fs::write(d.db(), b"definitely not sqlite, but long enough to look like a header....................................").unwrap();
    let wal = d.0.join("takt.db-wal");
    std::fs::write(&wal, b"old wal").unwrap();
    let (_, rep) = Store::open(&d.db()).unwrap();
    let q = rep.quarantined.unwrap();
    let mut qwal = q.as_os_str().to_os_string();
    qwal.push("-wal");
    assert_eq!(std::fs::read(PathBuf::from(qwal)).unwrap(), b"old wal");
}

// ---------- Settings ----------

#[test]
fn settings_round_trip_and_defaults() {
    let d = TempDir::new("settings");
    let mut s = open(&d.db());
    assert_eq!(s.load_settings().unwrap(), Settings::default(), "defaults when nothing is stored");
    let custom = Settings {
        focus_ms: 50 * 60_000,
        short_break_ms: 10 * 60_000,
        long_break_ms: 30 * 60_000,
        long_break_interval: 3,
        auto_start_breaks: true,
        auto_start_focus: false,
    };
    s.save_settings(&custom).unwrap();
    drop(s);
    let s = open(&d.db());
    assert_eq!(s.load_settings().unwrap(), custom);
    s.set_setting("theme", "dark").unwrap();
    assert_eq!(s.get_setting("theme").unwrap().as_deref(), Some("dark"));
}

#[test]
fn broken_settings_fall_back_to_defaults() {
    let d = TempDir::new("badsettings");
    let s = open(&d.db());
    s.set_setting("timer.focus_ms", "열두시").unwrap();
    assert_eq!(s.load_settings().unwrap().focus_ms, Settings::default().focus_ms);
    s.set_setting("timer.focus_ms", "-5").unwrap();
    assert_eq!(s.load_settings().unwrap(), Settings::default(), "all defaults when a value makes no sense");
}

// ---------- Timer state and the completion transaction ----------

#[test]
fn timer_state_round_trip_all_fields() {
    let d = TempDir::new("timer");
    let mut s = open(&d.db());
    let st = TimerState {
        mode: Mode::Focus,
        status: Status::Paused,
        session_id: Some("abc-1".into()),
        target_ms: 25 * 60_000,
        remaining_ms: 12 * 60_000 + 345,
        override_ms: Some(25 * 60_000),
        next_focus_ms: Some(5 * 60_000),
        cycle_count: 3,
        last_focus_completed_wall_ms: Some(NOW - 1000),
        selected_task: Some(42),
        last_completed: Some(Mode::ShortBreak),
        run: None,
    };
    s.save_timer(&st).unwrap();
    drop(s);
    let mut s = open(&d.db());
    assert_eq!(s.load_timer().unwrap(), Some(st.clone()));
    // Withdrawing the length set with `:timer` also removes the settings row
    let cleared = TimerState { next_focus_ms: None, ..st };
    s.save_timer(&cleared).unwrap();
    assert_eq!(s.get_setting("timer.next_focus_ms").unwrap(), None);
    assert_eq!(s.load_timer().unwrap(), Some(cleared));
}

#[test]
fn completion_commits_record_and_state_together() {
    let d = TempDir::new("complete");
    let mut s = open(&d.db());
    let task = s.add_task("보고서", None, NOW).unwrap();
    let next = state_with_cycle(1);
    assert_eq!(s.commit_completion(&[rec("sess-1", Some(task))], &next).unwrap(), 1);
    assert_eq!(s.load_timer().unwrap().unwrap(), next);
    let t = &s.list_tasks(false).unwrap()[0];
    assert_eq!((t.focus_count, t.focus_ms), (1, 25 * 60_000), "the task has 1 finished session and 25 minutes");
}

#[test]
fn completing_same_session_twice_keeps_one_record() {
    let d = TempDir::new("dup");
    let mut s = open(&d.db());
    s.commit_completion(&[rec("sess-1", None)], &state_with_cycle(1)).unwrap();
    let n = s.commit_completion(&[rec("sess-1", None)], &state_with_cycle(1)).unwrap();
    assert_eq!(n, 0, "the second one is ignored");
    assert_eq!(s.record_count().unwrap(), 1);
}

#[test]
fn failed_completion_transaction_leaves_nothing_behind() {
    let d = TempDir::new("rollback");
    let mut s = open(&d.db());
    let good = state_with_cycle(1);
    s.save_timer(&good).unwrap();
    let mut bad = state_with_cycle(2);
    bad.target_ms = 0; // violates CHECK(target_ms > 0) → the whole transaction fails
    assert!(s.commit_completion(&[rec("sess-9", None)], &bad).is_err());
    assert_eq!(s.record_count().unwrap(), 0, "the record is not inserted either");
    assert_eq!(s.load_timer().unwrap().unwrap(), good, "the state is unchanged too");
}

#[test]
fn completion_for_deleted_or_done_task_is_recorded_unassigned() {
    let d = TempDir::new("gone");
    let mut s = open(&d.db());
    let a = s.add_task("삭제될 일", None, NOW).unwrap();
    let b = s.add_task("완료될 일", None, NOW).unwrap();
    s.delete_task(a, NOW).unwrap();
    s.set_task_done(b, true, NOW).unwrap();
    s.commit_completion(&[rec("x1", Some(a)), rec("x2", Some(b)), rec("x3", Some(999))], &state_with_cycle(3)).unwrap();
    let rows = s.list_records(true, 10).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.task_id.is_none()));
}

#[test]
fn state_constraint_rejects_running_without_session() {
    let d = TempDir::new("check");
    let mut s = open(&d.db());
    let mut bad = TimerState::initial(&Settings::default());
    bad.status = Status::Running;
    bad.session_id = None;
    assert!(s.save_timer(&bad).is_err(), "an in-progress state must have a session ID");
}

#[test]
fn checkpoint_then_crash_restores_paused_with_saved_remaining() {
    // Looks at the storage layer together with core's restore rules (the storage side of recovery after a crash).
    let d = TempDir::new("crash");
    let mut s = open(&d.db());
    let mut t = Timer::new(Settings::default());
    let mut now = takt_core::Now { mono_ms: 1_000, boot_ms: 1_000, wall_ms: NOW };
    t.apply(takt_core::Action::Start, now, "a").unwrap();
    s.save_timer(&t.state.checkpoint_view(now)).unwrap();
    now.mono_ms += 60_000;
    now.wall_ms += 60_000;
    s.save_timer(&t.state.checkpoint_view(now)).unwrap(); // checkpoint: 24 minutes left
    drop(s); // assume the process died here
    let s = open(&d.db());
    let (restored, was_running) = TimerState::restore(s.load_timer().unwrap().unwrap(), &s.load_settings().unwrap());
    assert!(was_running);
    assert_eq!((restored.status, restored.remaining_ms), (Status::Paused, 24 * 60_000));
}

// ---------- Backup ----------

#[test]
fn backup_once_per_day_keeps_latest_three() {
    let d = TempDir::new("backup");
    let mut s = open(&d.db());
    s.add_task("백업될 일", None, NOW).unwrap();
    let dir = d.0.join("backups");
    for day in ["2026-12-17", "2026-12-18", "2026-12-19", "2026-12-20", "2026-12-21"] {
        assert!(s.backup_if_due(&dir, day, 3).unwrap().is_some());
    }
    assert!(s.backup_if_due(&dir, "2026-12-21", 3).unwrap().is_none(), "no second backup on the same day");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, vec!["takt-2026-12-19.db", "takt-2026-12-20.db", "takt-2026-12-21.db"]);
    // A backup is a sound file that opens on its own
    let b = rusqlite::Connection::open(dir.join("takt-2026-12-21.db")).unwrap();
    let title: String = b.query_row("SELECT title FROM tasks", [], |r| r.get(0)).unwrap();
    assert_eq!(title, "백업될 일");
    let ic: String = b.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ic, "ok");
}

#[test]
fn backup_rejects_bad_date_string() {
    let d = TempDir::new("baddate");
    let s = open(&d.db());
    for bad in ["../x", "2026-1-01", "20261221", "2026-12-21/../a"] {
        assert!(s.backup_if_due(&d.0, bad, 3).is_err(), "{}", bad);
    }
}

// ---------- Tasks and records ----------

#[test]
fn tasks_order_done_hidden_and_korean_titles() {
    let d = TempDir::new("tasks");
    let mut s = open(&d.db());
    let a = s.add_task("  첫째  ", Some(2), NOW).unwrap();
    let b = s.add_task("둘째", None, NOW).unwrap();
    let c = s.add_task("셋째", None, NOW).unwrap();
    assert!(s.add_task("   ", None, NOW).is_err());
    assert!(s.add_task("x", Some(0), NOW).is_err());
    s.move_task(c, 0).unwrap();
    let ids: Vec<i64> = s.list_tasks(false).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![c, a, b]);
    assert_eq!(s.list_tasks(false).unwrap()[1].title, "첫째", "leading and trailing spaces are trimmed");
    s.set_task_done(a, true, NOW).unwrap();
    assert_eq!(s.list_tasks(false).unwrap().len(), 2, "completed tasks are hidden by default");
    assert_eq!(s.list_tasks(true).unwrap().len(), 3, "shown when expanded");
    assert!(!s.task_is_selectable(a).unwrap(), "a completed task cannot be selected (docs/behavior.md)");
    s.set_task_done(a, false, NOW).unwrap();
    assert!(s.task_is_selectable(a).unwrap());
    s.rename_task(b, "둘째(고침)").unwrap();
    s.set_task_estimate(b, Some(4)).unwrap();
    let t = s.list_tasks(false).unwrap().into_iter().find(|t| t.id == b).unwrap();
    assert_eq!((t.title.as_str(), t.estimate), ("둘째(고침)", Some(4)));
}

#[test]
fn unassigned_record_assign_change_unassign_totals_match() {
    let d = TempDir::new("assign");
    let mut s = open(&d.db());
    let a = s.add_task("A", None, NOW).unwrap();
    let b = s.add_task("B", None, NOW).unwrap();
    s.commit_completion(&[rec("u1", None)], &state_with_cycle(1)).unwrap();
    let unassigned = s.list_records(true, 10).unwrap();
    assert_eq!(unassigned.len(), 1, "one unassigned record");
    let id = unassigned[0].id;
    let totals = |s: &Store| -> Vec<(i64, i64)> { s.list_tasks(true).unwrap().iter().map(|t| (t.focus_count, t.focus_ms)).collect() };
    s.assign_record(id, Some(a)).unwrap();
    assert_eq!(totals(&s), vec![(1, 25 * 60_000), (0, 0)]);
    assert!(s.list_records(true, 10).unwrap().is_empty());
    s.assign_record(id, Some(b)).unwrap();
    assert_eq!(totals(&s), vec![(0, 0), (1, 25 * 60_000)], "after a change it is in one place only, without duplicates");
    s.assign_record(id, None).unwrap();
    assert_eq!(totals(&s), vec![(0, 0), (0, 0)]);
    assert_eq!(s.list_records(true, 10).unwrap().len(), 1, "unassigned again after unassigning");
    assert!(s.assign_record(id, Some(12345)).is_err(), "cannot assign to a task that does not exist");
}

#[test]
fn task_delete_unlinks_records_and_undo_restores_link() {
    let d = TempDir::new("taskdel");
    let mut s = open(&d.db());
    let a = s.add_task("지울 일", None, NOW).unwrap();
    s.commit_completion(&[rec("r1", Some(a)), rec("r2", Some(a))], &state_with_cycle(2)).unwrap();
    s.delete_task(a, NOW).unwrap();
    assert_eq!(s.list_records(true, 10).unwrap().len(), 2, "while the task is marked deleted its records show as unassigned");
    assert_eq!(s.record_count().unwrap(), 2, "the records are not deleted");
    s.restore_task(a).unwrap();
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 2, "undo restores the links too");
    s.delete_task(a, NOW).unwrap();
    assert_eq!(s.purge_deleted_tasks(NOW + 1).unwrap(), 1);
    let rows = s.list_records(false, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.task_id.is_none()));
    let raw: i64 = s.conn().query_row("SELECT COUNT(*) FROM focus_records WHERE task_id IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(raw, 0, "the links are really cut after the purge");
}

#[test]
fn d09_record_delete_and_undo() {
    let d = TempDir::new("recdel");
    let mut s = open(&d.db());
    let a = s.add_task("A", None, NOW).unwrap();
    s.commit_completion(&[rec("r1", Some(a))], &state_with_cycle(1)).unwrap();
    let id = s.list_records(false, 10).unwrap()[0].id;
    s.delete_record(id, NOW).unwrap();
    assert_eq!(s.record_count().unwrap(), 0);
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 0, "it is left out of the totals too");
    s.restore_record(id).unwrap();
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 1);
    s.delete_record(id, NOW).unwrap();
    assert_eq!(s.purge_deleted_records(NOW + 1).unwrap(), 1);
    // Even if a purged session ID came in again (it cannot happen), there is only one record
    assert_eq!(s.commit_completion(&[rec("r1", None)], &state_with_cycle(1)).unwrap(), 1);
}

#[test]
fn c6_assign_unassign_delete_do_not_touch_cycle_count() {
    let d = TempDir::new("c6");
    let mut s = open(&d.db());
    let a = s.add_task("A", None, NOW).unwrap();
    s.commit_completion(&[rec("c1", None)], &state_with_cycle(3)).unwrap();
    let id = s.list_records(false, 1).unwrap()[0].id;
    let cycle = |s: &Store| s.load_timer().unwrap().unwrap().cycle_count;
    s.assign_record(id, Some(a)).unwrap();
    assert_eq!(cycle(&s), 3, "C6 assigning afterwards");
    s.assign_record(id, None).unwrap();
    assert_eq!(cycle(&s), 3, "C6 unassigning");
    s.delete_record(id, NOW).unwrap();
    assert_eq!(cycle(&s), 3, "C6 deleting a record");
    s.purge_deleted_records(NOW + 1).unwrap();
    assert_eq!(cycle(&s), 3);
}
