//! 3-4. 저장 계층 통합 테스트(임시 파일 대상).
//! 강제 종료 시험은 실제 프로세스가 필요해 takt-cli의 `tests/kill.rs`에 있다.

use std::path::{Path, PathBuf};
use takt_core::{FocusRecord, Mode, Settings, Status, Timer, TimerState};
use takt_store::{Store, StoreError, MIGRATIONS, SCHEMA_VERSION};

/// 테스트마다 따로 쓰는 임시 폴더. 끝나면 지운다.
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

// ---------- 스키마·열기 ----------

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
        assert_eq!(n, 1, "{} 표", t);
    }
    assert_eq!(s.integrity_check().unwrap(), "ok");
    assert_eq!(s.load_timer().unwrap(), None, "처음에는 저장된 타이머 상태가 없다");
    assert_eq!(s.get_setting(takt_store::K_VIM).unwrap().as_deref(), Some("0"), "새 파일은 Vim 키가 꺼짐");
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

// ---------- 마이그레이션 ----------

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
    let err = Store::open_with(&d.db(), &bad).err().expect("실패해야 함");
    assert!(matches!(err, StoreError::Sqlite(_)), "{:?}", err);
    let s = open(&d.db());
    assert_eq!(s.schema_version().unwrap(), 1, "버전이 오르지 않음");
    let part: i64 = s.conn().query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='ok_part'", [], |r| r.get(0)).unwrap();
    assert_eq!(part, 0, "실패한 마이그레이션의 앞부분도 되돌려짐");
    assert_eq!(s.list_tasks(true).unwrap().len(), 1);
    assert_eq!(d.files().iter().filter(|f| f.contains("corrupt")).count(), 0, "마이그레이션 실패는 손상이 아니다");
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
    let err = Store::open(&d.db()).err().expect("거절해야 함");
    assert!(matches!(err, StoreError::TooNew { found: 99, supported } if supported == SCHEMA_VERSION), "{:?}", err);
    assert_eq!(std::fs::read(d.db()).unwrap(), before, "파일을 바꾸지 않음");
    assert!(!d.files().iter().any(|f| f.contains("corrupt")));
}

// ---------- 손상 격리 ----------

#[test]
fn garbage_file_is_quarantined_and_fresh_db_created() {
    let d = TempDir::new("garbage");
    let junk: Vec<u8> = (0..8192u32).map(|i| (i * 31 % 251) as u8).collect();
    std::fs::write(d.db(), &junk).unwrap();
    let (s, rep) = Store::open(&d.db()).unwrap();
    let q = rep.quarantined.clone().expect("격리해야 함");
    assert!(rep.created);
    assert!(rep.quarantine_reason.is_some());
    assert_eq!(std::fs::read(&q).unwrap(), junk, "원래 내용 그대로 보관");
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
    // 헤더(첫 페이지)는 두고 뒤쪽 페이지를 망가뜨린다.
    let mut bytes = std::fs::read(d.db()).unwrap();
    assert!(bytes.len() > 4096 * 6, "여러 페이지가 있어야 함: {}", bytes.len());
    for b in bytes[4096 * 2..4096 * 5].iter_mut() {
        *b = 0xA5;
    }
    std::fs::write(d.db(), &bytes).unwrap();
    let (s, rep) = Store::open(&d.db()).unwrap();
    assert!(rep.quarantined.is_some(), "손상을 알아채야 함: {:?}", rep);
    assert_eq!(s.list_tasks(true).unwrap().len(), 0, "새 파일로 시작");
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

// ---------- 설정 ----------

#[test]
fn settings_round_trip_and_defaults() {
    let d = TempDir::new("settings");
    let mut s = open(&d.db());
    assert_eq!(s.load_settings().unwrap(), Settings::default(), "없으면 기본값");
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
    assert_eq!(s.load_settings().unwrap(), Settings::default(), "말이 안 되는 값이면 전체 기본값");
}

// ---------- 타이머 상태·완료 트랜잭션 ----------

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
    // `:timer`로 정해 둔 길이를 거두면 settings 줄도 사라진다(6단계)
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
    assert_eq!((t.focus_count, t.focus_ms), (1, 25 * 60_000), "AC-05: 할 일 완료 횟수 1, 시간 25분");
}

#[test]
fn completing_same_session_twice_keeps_one_record() {
    let d = TempDir::new("dup");
    let mut s = open(&d.db());
    s.commit_completion(&[rec("sess-1", None)], &state_with_cycle(1)).unwrap();
    let n = s.commit_completion(&[rec("sess-1", None)], &state_with_cycle(1)).unwrap();
    assert_eq!(n, 0, "두 번째는 무시");
    assert_eq!(s.record_count().unwrap(), 1);
}

#[test]
fn failed_completion_transaction_leaves_nothing_behind() {
    let d = TempDir::new("rollback");
    let mut s = open(&d.db());
    let good = state_with_cycle(1);
    s.save_timer(&good).unwrap();
    let mut bad = state_with_cycle(2);
    bad.target_ms = 0; // CHECK(target_ms > 0) 위반 → 트랜잭션 전체 실패
    assert!(s.commit_completion(&[rec("sess-9", None)], &bad).is_err());
    assert_eq!(s.record_count().unwrap(), 0, "기록도 들어가지 않음");
    assert_eq!(s.load_timer().unwrap().unwrap(), good, "상태도 그대로");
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
    assert!(s.save_timer(&bad).is_err(), "진행 상태에는 세션 ID가 있어야 함");
}

#[test]
fn checkpoint_then_crash_restores_paused_with_saved_remaining() {
    // 저장 계층 + core 복원 규칙을 함께 본다(AC-11의 저장 쪽).
    let d = TempDir::new("crash");
    let mut s = open(&d.db());
    let mut t = Timer::new(Settings::default());
    let mut now = takt_core::Now { mono_ms: 1_000, boot_ms: 1_000, wall_ms: NOW };
    t.apply(takt_core::Action::Start, now, "a").unwrap();
    s.save_timer(&t.state.checkpoint_view(now)).unwrap();
    now.mono_ms += 60_000;
    now.wall_ms += 60_000;
    s.save_timer(&t.state.checkpoint_view(now)).unwrap(); // checkpoint: 24분 남음
    drop(s); // 여기서 프로세스가 죽었다고 본다
    let s = open(&d.db());
    let (restored, was_running) = TimerState::restore(s.load_timer().unwrap().unwrap(), &s.load_settings().unwrap());
    assert!(was_running);
    assert_eq!((restored.status, restored.remaining_ms), (Status::Paused, 24 * 60_000));
}

// ---------- 백업 ----------

#[test]
fn backup_once_per_day_keeps_latest_three() {
    let d = TempDir::new("backup");
    let mut s = open(&d.db());
    s.add_task("백업될 일", None, NOW).unwrap();
    let dir = d.0.join("backups");
    for day in ["2026-12-17", "2026-12-18", "2026-12-19", "2026-12-20", "2026-12-21"] {
        assert!(s.backup_if_due(&dir, day, 3).unwrap().is_some());
    }
    assert!(s.backup_if_due(&dir, "2026-12-21", 3).unwrap().is_none(), "같은 날 두 번째는 만들지 않음");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, vec!["takt-2026-12-19.db", "takt-2026-12-20.db", "takt-2026-12-21.db"]);
    // 백업은 그 자체로 열리는 정상 파일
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

// ---------- 할 일과 기록 ----------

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
    assert_eq!(s.list_tasks(false).unwrap()[1].title, "첫째", "앞뒤 공백 정리");
    s.set_task_done(a, true, NOW).unwrap();
    assert_eq!(s.list_tasks(false).unwrap().len(), 2, "AC-13: 완료한 할 일은 기본 숨김");
    assert_eq!(s.list_tasks(true).unwrap().len(), 3, "펼치면 보임");
    assert!(!s.task_is_selectable(a).unwrap(), "완료한 할 일은 선택 불가(01 5.3)");
    s.set_task_done(a, false, NOW).unwrap();
    assert!(s.task_is_selectable(a).unwrap());
    s.rename_task(b, "둘째(고침)").unwrap();
    s.set_task_estimate(b, Some(4)).unwrap();
    let t = s.list_tasks(false).unwrap().into_iter().find(|t| t.id == b).unwrap();
    assert_eq!((t.title.as_str(), t.estimate), ("둘째(고침)", Some(4)));
}

#[test]
fn ac06_unassigned_record_assign_change_unassign_totals_match() {
    let d = TempDir::new("assign");
    let mut s = open(&d.db());
    let a = s.add_task("A", None, NOW).unwrap();
    let b = s.add_task("B", None, NOW).unwrap();
    s.commit_completion(&[rec("u1", None)], &state_with_cycle(1)).unwrap();
    let unassigned = s.list_records(true, 10).unwrap();
    assert_eq!(unassigned.len(), 1, "미할당 기록 1건");
    let id = unassigned[0].id;
    let totals = |s: &Store| -> Vec<(i64, i64)> { s.list_tasks(true).unwrap().iter().map(|t| (t.focus_count, t.focus_ms)).collect() };
    s.assign_record(id, Some(a)).unwrap();
    assert_eq!(totals(&s), vec![(1, 25 * 60_000), (0, 0)]);
    assert!(s.list_records(true, 10).unwrap().is_empty());
    s.assign_record(id, Some(b)).unwrap();
    assert_eq!(totals(&s), vec![(0, 0), (1, 25 * 60_000)], "변경해도 중복 없이 한 곳에만");
    s.assign_record(id, None).unwrap();
    assert_eq!(totals(&s), vec![(0, 0), (0, 0)]);
    assert_eq!(s.list_records(true, 10).unwrap().len(), 1, "해제하면 다시 미할당");
    assert!(s.assign_record(id, Some(12345)).is_err(), "없는 할 일에는 할당 불가");
}

#[test]
fn task_delete_unlinks_records_and_undo_restores_link() {
    let d = TempDir::new("taskdel");
    let mut s = open(&d.db());
    let a = s.add_task("지울 일", None, NOW).unwrap();
    s.commit_completion(&[rec("r1", Some(a)), rec("r2", Some(a))], &state_with_cycle(2)).unwrap();
    s.delete_task(a, NOW).unwrap();
    assert_eq!(s.list_records(true, 10).unwrap().len(), 2, "삭제 표시 동안 기록은 미할당으로 보임");
    assert_eq!(s.record_count().unwrap(), 2, "기록은 지우지 않음");
    s.restore_task(a).unwrap();
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 2, "실행 취소하면 연결도 되살아남");
    s.delete_task(a, NOW).unwrap();
    assert_eq!(s.purge_deleted_tasks(NOW + 1).unwrap(), 1);
    let rows = s.list_records(false, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.task_id.is_none()));
    let raw: i64 = s.conn().query_row("SELECT COUNT(*) FROM focus_records WHERE task_id IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(raw, 0, "정리 후 연결이 실제로 끊김");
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
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 0, "집계에서도 빠짐");
    s.restore_record(id).unwrap();
    assert_eq!(s.list_tasks(false).unwrap()[0].focus_count, 1);
    s.delete_record(id, NOW).unwrap();
    assert_eq!(s.purge_deleted_records(NOW + 1).unwrap(), 1);
    // 정리된 세션 ID가 다시 들어와도(있을 수 없지만) 한 건만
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
    assert_eq!(cycle(&s), 3, "C6 사후 할당");
    s.assign_record(id, None).unwrap();
    assert_eq!(cycle(&s), 3, "C6 할당 해제");
    s.delete_record(id, NOW).unwrap();
    assert_eq!(cycle(&s), 3, "C6 기록 삭제");
    s.purge_deleted_records(NOW + 1).unwrap();
    assert_eq!(cycle(&s), 3);
}
