//! 서비스(core + store) 통합 테스트. 가상 시계 + 임시 파일.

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

/// 서비스가 저장한 타이머 상태를 파일에서 직접 읽는다.
fn saved_remaining(d: &TempDir) -> (String, i64) {
    let c = rusqlite::Connection::open(d.db()).unwrap();
    c.query_row("SELECT status, remaining_ms FROM timer_state WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn record_count(d: &TempDir) -> i64 {
    let c = rusqlite::Connection::open(d.db()).unwrap();
    c.query_row("SELECT COUNT(*) FROM focus_records", [], |r| r.get(0)).unwrap()
}

#[test]
fn ac01_first_open_is_focus_ready_25min_and_saved() {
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
    assert_eq!(s.next_wake_mono(), Some(T0.mono_ms + CHECKPOINT_EVERY_MS), "다음 깨어날 때 = checkpoint");
    c.advance(29_000);
    s.tick();
    assert_eq!(saved_remaining(&d).1, 25 * MIN, "30초 전에는 저장하지 않음");
    c.advance(1_000);
    s.tick();
    assert_eq!(saved_remaining(&d), ("running".into(), 25 * MIN - 30_000));
    // 끝나기 직전에는 완료 시각에 깨어난다
    c.advance(25 * MIN - 30_000 - 10_000);
    s.tick();
    assert_eq!(s.next_wake_mono(), Some(c.get().mono_ms + 10_000));
    s.dispatch(Action::Pause).unwrap();
    assert_eq!(s.next_wake_mono(), None, "Running이 아니면 깨어날 일 없음");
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
    assert_eq!(record_count(&d), 1, "소리 사건이 나왔을 때 기록은 이미 파일에 있다");
    assert_eq!(saved_remaining(&d), ("ready".into(), 5 * MIN));
    for _ in 0..50 {
        c.advance(1_000);
        assert!(!s.tick().iter().any(|e| matches!(e, Event::Sound(_))));
    }
    assert_eq!(record_count(&d), 1);
    let cycle: i64 =
        rusqlite::Connection::open(d.db()).unwrap().query_row("SELECT cycle_count FROM timer_state", [], |r| r.get(0)).unwrap();
    assert_eq!(cycle, 1, "카운터도 같은 트랜잭션으로");
}

#[test]
fn ac10_quit_then_reopen_restores_paused_with_same_remaining() {
    let d = TempDir::new("quit");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(7 * MIN + 1_234);
    s.shutdown();
    drop(s);
    c.advance(3 * 60 * MIN); // 꺼져 있던 3시간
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
fn ac11_crash_restores_last_checkpoint_as_paused_and_persists_it() {
    let d = TempDir::new("crash");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    for _ in 0..5 {
        c.advance(30_000);
        s.tick();
    }
    c.advance(20_000); // 마지막 checkpoint 뒤 20초
    drop(s); // shutdown 없이 사라짐 = 비정상 종료
    c.advance(10 * MIN); // 다운타임
    let mut s = open(&d, &c);
    assert!(s.open_info().recovered_from_running);
    let snap = s.snapshot();
    assert_eq!((snap.status, snap.remaining_ms), (Status::Paused, 25 * MIN - 150_000), "최대 30초만 잃고 다운타임은 불인정");
    assert_eq!(saved_remaining(&d).0, "paused", "복원 즉시 Paused로 저장");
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
    assert_eq!((snap.mode, snap.status), (Mode::ShortBreak, Status::Paused), "자동 시작된 휴식이 일시정지로 복원");
    c.advance(10 * MIN);
    s.tick();
    assert_eq!(record_count(&d), 1, "완료가 다시 기록되지 않음");
}

#[test]
fn virtual_suspend_notice_pauses_and_survives_restart() {
    // 3-5: platform 통지가 Action으로 들어왔을 때(가상 통지)
    let d = TempDir::new("suspend");
    let c = ManualClock::new(T0);
    let mut s = open(&d, &c);
    s.dispatch(Action::Start).unwrap();
    c.advance(2 * MIN);
    s.dispatch(Action::SystemSuspend).unwrap();
    assert_eq!(saved_remaining(&d), ("paused".into(), 23 * MIN), "절전 진입 통지 즉시 저장");
    c.sleep(60 * MIN);
    s.dispatch(Action::SystemResume).unwrap();
    assert_eq!(s.snapshot().status, Status::Paused, "복귀 후에도 일시정지(D-04)");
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
    c.sleep(45 * MIN); // 통지 없이 절전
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
    assert_eq!(s.snapshot().remaining_ms, 5 * MIN, "AC-02");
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
    assert!(s.select_task(Some(999)).is_err(), "없는 할 일");
    s.select_task(Some(a)).unwrap();
    s.dispatch(Action::Start).unwrap();
    s.set_task_done(a, true).unwrap(); // 도중에 완료 처리 → 선택 풀림
    assert_eq!(s.snapshot().selected_task, None);
    assert!(s.select_task(Some(a)).is_err(), "완료한 할 일은 고를 수 없음");
    s.select_task(Some(b)).unwrap();
    s.delete_task(b).unwrap(); // 도중에 삭제 → 선택 풀림
    assert_eq!(s.snapshot().selected_task, None);
    c.advance(25 * MIN);
    s.tick();
    let rows = s.store().list_records(true, 10).unwrap();
    assert_eq!(rows.len(), 1, "미할당으로 기록");
}

#[test]
fn ac05_completion_with_selected_task_counts_for_that_task() {
    let d = TempDir::new("ac05");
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
    // 다른 연결이 쓰기를 잡고 있는 동안 완료가 일어난다.
    let blocker = rusqlite::Connection::open(d.db()).unwrap();
    blocker.execute_batch("BEGIN EXCLUSIVE;").unwrap();
    c.advance(25 * MIN);
    let ev = s.tick();
    assert!(ev.iter().any(|e| matches!(e, Event::StoreError(_))), "무음 실패 금지: {:?}", ev);
    assert!(s.snapshot().store_error.is_some());
    blocker.execute_batch("ROLLBACK;").unwrap();
    drop(blocker);
    s.dispatch(Action::Start).unwrap(); // 다음 저장 때 밀린 기록을 함께 넣는다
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
    assert!(s.open_info().backup_made.is_none(), "그날 두 번째 실행은 백업하지 않음");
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

/// 손상 파일을 격리하고 새로 시작한 날에는 백업하지 않는다(빈 파일이 옛 백업을 밀어내지 않게).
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
