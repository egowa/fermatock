//! Tests of the screen behavior logic (the controller). They run without Slint, on a virtual clock and a temporary database file.
//! Where a test name starts with a label such as `d06_` or `p03_`, it is the decision the test checks (see docs/decisions.md).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::controller::{CloseOutcome, UNDO_MS};
use takt_app::presence::{dnd_source, ENV_DND};
use takt_app::text::Notice;
use takt_app::{text, Cmd, Controller, Page};
use takt_core::{Action, Mode, Now, Status, APP_NAME};
use takt_platform::dnd::{Source, Want};
use takt_platform::LocalTime;
use takt_service::{Event, ManualClock, Options};

const MIN: i64 = 60_000;
static N: AtomicU32 = AtomicU32::new(0);

/// Conversion for a fixed time zone (UTC+9). The real app uses the Windows setting.
fn kst(utc_ms: i64) -> LocalTime {
    let s = utc_ms / 1000 + 9 * 3600;
    let days = s.div_euclid(86_400);
    let sec = s.rem_euclid(86_400);
    // Date from the day count since 1970-01-01 (Gregorian calendar)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    LocalTime { year: y as u16, month: m as u16, day: d as u16, hour: (sec / 3600) as u16, minute: ((sec % 3600) / 60) as u16 }
}

struct T {
    dir: PathBuf,
    clock: ManualClock,
    c: Controller<ManualClock>,
}

impl T {
    fn new() -> T {
        let dir = std::env::temp_dir().join(format!("takt-app-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 2026-12-22 12:00 KST
        let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
        let c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), kst).unwrap();
        T { dir, clock, c }
    }

    /// Reopens the same file (the previous connection closes without the shutdown steps: the same shape as a crash).
    fn reopen(mut self) -> T {
        let path = self.dir.join("takt.db");
        // To close the previous connection, swap in a temporary file and drop the old one.
        let tmp = self.dir.join("swap.db");
        let old = std::mem::replace(&mut self.c, Controller::open(&tmp, self.clock.clone(), Options::default(), kst).unwrap());
        drop(old);
        self.c = Controller::open(&path, self.clock.clone(), Options::default(), kst).unwrap();
        self
    }

    fn cmd(&mut self, cmd: Cmd) -> Vec<Event> {
        self.c.handle(cmd)
    }

    fn pass(&mut self, ms: i64) -> Vec<Event> {
        self.clock.advance(ms);
        self.c.tick()
    }

    fn add(&mut self, title: &str) -> i64 {
        self.cmd(Cmd::AddTask(title.into()));
        assert!(self.c.last_ok, "adding a task failed: {:?}", self.c.view().notice);
        self.c.view().tasks.iter().find(|t| t.title == title.trim()).expect("the added task").id
    }

    /// Starts the current mode (focus) and runs it to the end.
    fn complete_focus(&mut self) -> Vec<Event> {
        let v = self.c.view();
        assert_eq!(v.mode, Mode::Focus);
        if v.status != Status::Running {
            self.cmd(Cmd::Toggle);
        }
        let rem = self.c.view().remaining_ms;
        self.pass(rem)
    }

    fn raw_count(&mut self, sql: &str) -> i64 {
        self.c.service().store().conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---------------- Timer ----------------

#[test]
fn start_without_task_runs_25min_focus() {
    let mut t = T::new();
    let v = t.c.view();
    assert_eq!((v.mode, v.status, v.time.as_str(), v.primary.as_str()), (Mode::Focus, Status::Ready, "25:00", "시작"));
    assert_eq!(v.session_target, "이번 세션 → 할 일 없음(미할당으로 기록)");
    assert_eq!(v.title, APP_NAME);
    t.cmd(Cmd::Toggle);
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms, v.primary.as_str()), (Status::Running, 25 * MIN, "일시정지"));
    t.pass(61_000);
    let tv = t.c.timer_view();
    assert_eq!(tv.time, "23:59");
    assert_eq!(tv.title, format!("23:59 · 집중 — {APP_NAME}"));
    assert_eq!(tv.tray_tip, format!("{APP_NAME} · 집중 · 약 24분 남음"));
}

#[test]
fn focus_setting_5min_applies_to_new_session_not_running_one() {
    let mut t = T::new();
    t.cmd(Cmd::Page(Page::Settings));
    t.cmd(Cmd::SettingLength { mode: Mode::Focus, delta_min: -20 });
    let v = t.c.view();
    assert_eq!(v.settings.focus_ms, 5 * MIN);
    assert_eq!(v.time, "05:00", "applied at once when ready (docs/behavior.md)");
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.view().remaining_ms, 5 * MIN);
    // Changing it while running leaves this session as it is (P-05)
    t.cmd(Cmd::SettingLength { mode: Mode::Focus, delta_min: 10 });
    assert_eq!(t.c.view().remaining_ms, 5 * MIN);
    assert_eq!(t.c.view().settings.focus_ms, 15 * MIN);
    // Out of range stops at the end of the range (1 to 180 minutes)
    for _ in 0..200 {
        t.cmd(Cmd::SettingLength { mode: Mode::ShortBreak, delta_min: 1 });
    }
    assert_eq!(t.c.view().settings.short_break_ms, 180 * MIN);
    for _ in 0..20 {
        t.cmd(Cmd::SettingInterval(-1));
    }
    assert_eq!(t.c.view().settings.long_break_interval, 1);
    // Kept after reopening
    let mut t = t.reopen();
    assert_eq!(t.c.view().settings.focus_ms, 15 * MIN);
}

#[test]
fn d06_adjust_only_this_session_then_back_to_default() {
    let mut t = T::new();
    t.cmd(Cmd::AdjustLength(-20));
    let v = t.c.view();
    assert_eq!(v.time, "05:00");
    assert_eq!(v.length_note, "이번 세션만 5분 · 기본 25분");
    assert_eq!(v.settings.focus_ms, 25 * MIN, "the default stays the same");
    // Back to the default
    t.cmd(Cmd::DefaultLength);
    assert_eq!(t.c.view().time, "25:00");
    assert_eq!(t.c.view().length_note, "");
    t.cmd(Cmd::AdjustLength(-1000));
    assert_eq!(t.c.view().time, "01:00", "does not go below 1 minute");
    t.cmd(Cmd::AdjustLength(4));
    t.complete_focus();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Ready));
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "25:00", "back to the default length after the session ends");
    // The length cannot be adjusted while running (a notice)
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::AdjustLength(1));
    assert!(!t.c.last_ok);
    assert_eq!(t.c.view().notice.as_deref(), Some(text::not_ready_length()));
    assert!(!t.c.view().can_adjust_length);
}

#[test]
fn four_focus_sessions_lead_to_long_break_ready_not_running() {
    let mut t = T::new();
    for i in 1..=4 {
        if i > 1 {
            t.cmd(Cmd::SwitchMode(Mode::Focus)); // skip the break and go to the next focus session
        }
        let ev = t.complete_focus();
        assert!(ev.iter().any(|e| matches!(e, Event::Completed { finished: Mode::Focus, .. })));
        assert_eq!(t.c.view().cycle, format!("{} / 4", i));
    }
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::LongBreak, Status::Ready), "auto-start is off by default");
    assert_eq!(v.status_line, "집중 완료 · 긴 휴식 준비");
    t.pass(10 * MIN);
    assert_eq!(t.c.view().status, Status::Ready, "does not start as time passes");
    // Long break finished → cycle 0 (rule C3-(a))
    t.cmd(Cmd::Toggle);
    t.pass(15 * MIN);
    assert_eq!(t.c.view().cycle, "0 / 4");
}

#[test]
fn auto_start_settings_apply_separately() {
    let mut t = T::new();
    t.cmd(Cmd::SettingAutoBreaks(true));
    t.complete_focus();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Running), "the break auto-starts");
    t.pass(5 * MIN);
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::Focus, Status::Ready), "focus does not auto-start");
}

#[test]
fn reset_cycle_by_clicking_indicator() {
    let mut t = T::new();
    t.complete_focus();
    assert_eq!(t.c.view().cycle, "1 / 4");
    t.cmd(Cmd::ResetCycle);
    assert_eq!(t.c.view().cycle, "0 / 4");
}

#[test]
fn next_break_hint_follows_c2_and_c3b() {
    assert_eq!(text::next_break(2, 4, Mode::Focus), "이번 집중이 끝나면 짧은 휴식");
    assert_eq!(text::next_break(3, 4, Mode::Focus), "이번 집중이 끝나면 긴 휴식");
    assert_eq!(text::next_break(4, 4, Mode::Focus), "이번 집중이 끝나면 짧은 휴식", "starting at the full count resets it to 0 first (rule C3-(b))");
    assert_eq!(text::next_break(0, 1, Mode::Focus), "이번 집중이 끝나면 긴 휴식");
    assert_eq!(text::next_break(1, 4, Mode::ShortBreak), "");
}

// ---------------- Confirmation prompt (P-03) ----------------

#[test]
fn p03_discarding_running_focus_asks_once_and_timer_keeps_going() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(MIN);
    t.cmd(Cmd::Reset);
    let v = t.c.view();
    assert_eq!(v.confirm.as_deref(), Some(text::confirm_discard_focus()));
    assert_eq!(v.status, Status::Running, "the timer keeps running while the prompt is open");
    t.pass(MIN);
    assert_eq!(t.c.view().remaining_ms, 23 * MIN);
    t.cmd(Cmd::ConfirmNo);
    assert_eq!(t.c.view().confirm, None);
    assert_eq!(t.c.view().status, Status::Running);
    // Switching modes asks too. Discarding switches without a record
    t.cmd(Cmd::SwitchMode(Mode::ShortBreak));
    assert!(t.c.view().confirm.is_some());
    t.cmd(Cmd::ConfirmYes);
    let v = t.c.view();
    assert_eq!((v.mode, v.status, v.confirm.clone()), (Mode::ShortBreak, Status::Ready, None));
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 0, "a discarded focus session leaves no record");
    // Breaks and the ready state do not ask
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::Reset);
    assert_eq!(t.c.view().confirm, None);
    assert_eq!(t.c.view().status, Status::Ready);
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().confirm, None);
    // A paused focus session asks too
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.view().status, Status::Paused);
    t.cmd(Cmd::Reset);
    assert!(t.c.view().confirm.is_some());
}

#[test]
fn p03_pending_question_is_dropped_when_that_focus_completes() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(24 * MIN);
    t.cmd(Cmd::Reset);
    assert!(t.c.view().confirm.is_some());
    t.pass(MIN); // ends while the prompt is open
    let v = t.c.view();
    assert_eq!(v.confirm, None, "the prompt about a finished session is withdrawn");
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Ready));
    t.cmd(Cmd::ConfirmYes); // pressing it late discards nothing
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 1);
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
}

#[test]
fn p03_confirm_for_old_session_does_not_discard_new_one() {
    let mut t = T::new();
    t.cmd(Cmd::SettingAutoBreaks(true));
    t.cmd(Cmd::SettingAutoFocus(true));
    t.cmd(Cmd::Toggle);
    t.pass(20 * MIN);
    t.cmd(Cmd::Reset);
    // Ends 5 minutes later → the 5-minute break auto-starts → focus auto-starts again: a new focus session is running
    t.clock.advance(10 * MIN + 1000);
    t.c.tick();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::Focus, Status::Running));
    assert_eq!(v.confirm, None);
    t.cmd(Cmd::ConfirmYes);
    assert_eq!(t.c.view().status, Status::Running, "the new session is not discarded");
}

// ---------------- Tasks ----------------

#[test]
fn selected_task_gets_one_count_and_exact_time() {
    let mut t = T::new();
    let id = t.add("보고서 초안");
    t.cmd(Cmd::ClickTask(id));
    let v = t.c.view();
    assert!(v.tasks[0].selected);
    assert_eq!(v.session_target, "이번 세션 → 보고서 초안");
    t.cmd(Cmd::Toggle);
    t.pass(3 * MIN);
    t.cmd(Cmd::Toggle); // paused time is not counted (P-06)
    t.pass(10 * MIN);
    t.cmd(Cmd::Toggle);
    t.pass(22 * MIN);
    let row = &t.c.view().tasks[0];
    assert_eq!((row.count, row.time.as_str(), row.progress.as_str()), (1, "25분", "1회"));
}

#[test]
fn d02_click_toggles_selection_and_done_or_deleted_task_is_released() {
    let mut t = T::new();
    let a = t.add("가");
    let b = t.add("나");
    t.cmd(Cmd::ClickTask(a));
    t.cmd(Cmd::ClickTask(b));
    let v = t.c.view();
    assert!(!v.tasks[0].selected && v.tasks[1].selected, "only one is selected");
    t.cmd(Cmd::ClickTask(b));
    assert!(t.c.view().tasks.iter().all(|r| !r.selected), "pressing again clears the selection");
    t.cmd(Cmd::ClickTask(a));
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::SetDone(a, true)); // completing the selected task while running → selection cleared → recorded as unassigned
    assert_eq!(t.c.view().session_target, "이번 세션 → 할 일 없음(미할당으로 기록)");
    t.cmd(Cmd::ShowDone(true));
    t.cmd(Cmd::ClickTask(a));
    assert!(t.c.view().done_tasks.iter().all(|r| !r.selected), "a completed task cannot be selected");
    t.pass(25 * MIN);
    assert_eq!(t.c.view().unassigned_count, 1);
}

#[test]
fn done_tasks_are_hidden_by_default_and_can_be_shown() {
    let mut t = T::new();
    let a = t.add("가");
    t.add("나");
    t.cmd(Cmd::SetDone(a, true));
    let v = t.c.view();
    assert_eq!(v.tasks.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["나"]);
    assert_eq!(v.done_tasks.len(), 1);
    assert!(!v.show_done);
    t.cmd(Cmd::ShowDone(true));
    assert!(t.c.view().show_done);
    t.cmd(Cmd::SetDone(a, false));
    assert_eq!(t.c.view().tasks.len(), 2, "marking it not done puts it back in the list");
}

#[test]
fn add_edit_rename_estimate_and_validation() {
    let mut t = T::new();
    t.cmd(Cmd::AddTask("   ".into()));
    assert!(t.c.view().tasks.is_empty(), "an empty title is not added");
    let id = t.add("  한글 제목 jkrdo  ");
    assert_eq!(t.c.view().tasks[0].title, "한글 제목 jkrdo", "surrounding spaces trimmed, characters kept as typed");
    t.cmd(Cmd::BeginEdit(id));
    assert_eq!(t.c.view().editing, Some((id, "한글 제목 jkrdo".into(), None)));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::SaveEdit { title: "".into() });
    assert!(!t.c.last_ok);
    assert!(t.c.view().editing.is_some(), "editing continues when the title is empty");
    t.cmd(Cmd::DismissNotice);
    t.cmd(Cmd::SaveEdit { title: "새 제목".into() });
    let v = t.c.view();
    assert_eq!(v.editing, None);
    assert_eq!((v.tasks[0].title.as_str(), v.tasks[0].estimate, v.tasks[0].progress.as_str()), ("새 제목", Some(3), "0 / 3"));
    // Lowering the estimate to 0 means "None"
    t.cmd(Cmd::BeginEdit(id));
    for _ in 0..5 {
        t.cmd(Cmd::EditEstimate(-1));
    }
    assert_eq!(t.c.view().editing.unwrap().2, None);
    t.cmd(Cmd::CancelEdit);
    assert_eq!(t.c.view().tasks[0].estimate, Some(3), "cancel leaves it unchanged");
}

#[test]
fn estimate_overrun_shows_without_warning() {
    let mut t = T::new();
    let id = t.add("가");
    t.cmd(Cmd::BeginEdit(id));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::SaveEdit { title: "가".into() });
    t.cmd(Cmd::ClickTask(id));
    t.complete_focus();
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    t.complete_focus();
    let v = t.c.view();
    assert_eq!((v.tasks[0].progress.as_str(), v.tasks[0].time.as_str()), ("2 / 1", "50분"));
    assert_eq!(v.notice, None);
}

#[test]
fn delete_task_with_undo_restores_link_and_selection() {
    let mut t = T::new();
    let id = t.add("가");
    t.cmd(Cmd::ClickTask(id));
    t.complete_focus();
    assert_eq!(t.c.view().unassigned_count, 0);
    t.cmd(Cmd::DeleteTask(id));
    let v = t.c.view();
    assert!(v.tasks.is_empty());
    assert_eq!(v.undo.as_deref(), Some("‘가’을(를) 지웠습니다"));
    assert_eq!(v.unassigned_count, 1, "records of a deleted task show as unassigned");
    assert_eq!(t.c.service().snapshot().selected_task, None, "the selection is cleared (D-02)");
    t.cmd(Cmd::Undo);
    let v = t.c.view();
    assert_eq!(v.tasks.len(), 1);
    assert!(v.tasks[0].selected, "the selection is restored too");
    assert_eq!((v.tasks[0].count, v.unassigned_count, v.undo.clone()), (1, 0, None));
}

#[test]
fn undo_expires_and_deleted_rows_are_purged_records_stay_unassigned() {
    let mut t = T::new();
    let id = t.add("가");
    t.cmd(Cmd::ClickTask(id));
    t.complete_focus();
    t.cmd(Cmd::DeleteTask(id));
    t.pass(UNDO_MS - 1);
    assert!(t.c.view().undo.is_some());
    t.pass(1);
    assert_eq!(t.c.view().undo, None);
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM tasks"), 0, "purged");
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records WHERE task_id IS NULL"), 1, "the record stays as unassigned");
    t.cmd(Cmd::Undo);
    assert!(t.c.view().tasks.is_empty(), "not restored after the undo period");
}

#[test]
fn second_delete_finalizes_the_first() {
    let mut t = T::new();
    let a = t.add("가");
    let b = t.add("나");
    t.cmd(Cmd::DeleteTask(a));
    t.cmd(Cmd::DeleteTask(b));
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM tasks"), 1, "the first is finalized and purged, the second waits for undo");
    t.cmd(Cmd::Undo);
    assert_eq!(t.c.view().tasks.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["나"]);
}

#[test]
fn pending_deletes_from_last_run_are_purged_on_open() {
    let mut t = T::new();
    let a = t.add("가");
    t.cmd(Cmd::DeleteTask(a));
    let mut t = t.reopen();
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM tasks"), 0);
}

#[test]
fn move_task_within_visible_list_skipping_done() {
    let mut t = T::new();
    let a = t.add("A");
    let b = t.add("B");
    let c = t.add("C");
    t.cmd(Cmd::SetDone(b, true));
    let names = |t: &mut T| t.c.view().tasks.iter().map(|r| r.title.clone()).collect::<Vec<_>>();
    let v = t.c.view();
    assert!(!v.tasks[0].can_up && v.tasks[0].can_down && v.tasks[1].can_up && !v.tasks[1].can_down);
    t.cmd(Cmd::MoveTask { id: c, up: true });
    assert_eq!(names(&mut t), vec!["C", "A"]);
    t.cmd(Cmd::MoveTask { id: c, up: true }); // up from the top: unchanged
    assert_eq!(names(&mut t), vec!["C", "A"]);
    t.cmd(Cmd::MoveTask { id: c, up: false });
    assert_eq!(names(&mut t), vec!["A", "C"]);
    t.cmd(Cmd::SetDone(b, false));
    assert_eq!(names(&mut t).len(), 3);
    t.cmd(Cmd::MoveTask { id: a, up: false });
    t.cmd(Cmd::MoveTask { id: a, up: false });
    assert_eq!(names(&mut t).last().unwrap(), "A");
}

// ---------------- History ----------------

#[test]
fn post_assignment_change_and_unassign_keep_totals_consistent() {
    let mut t = T::new();
    let a = t.add("가");
    let b = t.add("나");
    for _ in 0..3 {
        t.complete_focus();
        t.cmd(Cmd::SwitchMode(Mode::Focus));
    }
    t.cmd(Cmd::Page(Page::Records));
    let v = t.c.view();
    assert_eq!((v.unassigned_count, v.records.len(), v.unassigned_only), (3, 3, true), "the default filter is unassigned only");
    let cycle_before = v.cycle.clone();
    let ids: Vec<i64> = v.records.iter().map(|r| r.id).collect();
    t.cmd(Cmd::AssignRecord { record: ids[0], task: Some(a) });
    t.cmd(Cmd::AssignRecord { record: ids[1], task: Some(a) });
    t.cmd(Cmd::AssignRecord { record: ids[2], task: Some(b) });
    let check = |t: &mut T, ca: i64, cb: i64, un: usize| {
        let v = t.c.view();
        let ra = v.tasks.iter().find(|r| r.id == a).unwrap();
        let rb = v.tasks.iter().find(|r| r.id == b).unwrap();
        assert_eq!((ra.count, rb.count, v.unassigned_count), (ca, cb, un));
        assert_eq!(ra.time, if ca > 0 { text::duration(ca * 25 * MIN) } else { String::new() });
        assert_eq!(ca + cb + un as i64, 3, "assigned + unassigned = all records");
    };
    check(&mut t, 2, 1, 0);
    assert!(t.c.view().records.is_empty(), "unassigned only: all are assigned");
    t.cmd(Cmd::RecordFilter { unassigned_only: false });
    let v = t.c.view();
    assert_eq!(v.records.len(), 3);
    assert!(v.records.iter().all(|r| r.task_title != text::unassigned()));
    t.cmd(Cmd::AssignRecord { record: ids[1], task: Some(b) }); // change
    check(&mut t, 1, 2, 0);
    t.cmd(Cmd::AssignRecord { record: ids[0], task: None }); // unassign
    check(&mut t, 0, 2, 1);
    assert_eq!(t.c.view().cycle, cycle_before, "rule C6: assigning afterwards does not affect the counter");
}

#[test]
fn records_are_latest_first_with_local_time_and_done_tasks_are_assignable() {
    let mut t = T::new();
    let a = t.add("끝낸 일");
    t.complete_focus(); // 2026-12-22 12:25 KST
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    t.clock.advance(60 * MIN);
    t.complete_focus();
    t.cmd(Cmd::SetDone(a, true));
    t.cmd(Cmd::Page(Page::Records));
    let v = t.c.view();
    assert_eq!(v.records.iter().map(|r| r.when.as_str()).collect::<Vec<_>>(), vec!["오늘 13:50", "오늘 12:25"]);
    assert!(v.records.iter().all(|r| r.length == "25분" && r.task_title == "미할당"));
    assert_eq!(v.choices.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["끝낸 일 (완료)"]);
    t.cmd(Cmd::AssignRecord { record: v.records[0].id, task: Some(a) });
    assert!(t.c.last_ok, "a completed task can also be assigned afterwards");
    // On the next day it shows the date
    t.clock.advance(24 * 60 * MIN);
    t.cmd(Cmd::RecordFilter { unassigned_only: false });
    assert_eq!(t.c.view().records[1].when, "12/22 12:25");
}

#[test]
fn d09_delete_record_with_undo() {
    let mut t = T::new();
    let a = t.add("가");
    t.cmd(Cmd::ClickTask(a));
    t.complete_focus();
    t.cmd(Cmd::Page(Page::Records));
    t.cmd(Cmd::RecordFilter { unassigned_only: false });
    let rid = t.c.view().records[0].id;
    t.cmd(Cmd::DeleteRecord(rid));
    let v = t.c.view();
    assert!(v.records.is_empty());
    assert_eq!(v.tasks[0].count, 0, "a deleted record is left out of the totals");
    assert_eq!(v.undo.as_deref(), Some(text::undo_record()));
    assert_eq!(v.cycle, "1 / 4", "C6");
    t.cmd(Cmd::Undo);
    let v = t.c.view();
    assert_eq!((v.records.len(), v.tasks[0].count), (1, 1));
    // Finalized after the undo period
    t.cmd(Cmd::DeleteRecord(rid));
    t.pass(UNDO_MS);
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 0);
}

// ---------------- Window and quitting, notices ----------------

#[test]
fn p12_first_close_shows_hint_once_then_hides_even_after_restart() {
    let mut t = T::new();
    assert_eq!(t.c.close_requested(), CloseOutcome::ShowHint);
    assert_eq!(t.c.view().notice, Some(Notice::CloseHint.text()));
    assert!(t.c.has_close_hint());
    assert_eq!(t.c.close_requested(), CloseOutcome::Hide);
    t.cmd(Cmd::DismissNotice);
    assert_eq!(t.c.view().notice, None);
    let mut t = t.reopen();
    assert_eq!(t.c.close_requested(), CloseOutcome::Hide);
}

#[test]
fn explicit_quit_saves_paused_and_restores_same_remaining() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(5 * MIN);
    t.c.shutdown();
    t.clock.advance(60 * MIN); // time while the app was closed
    let mut t = t.reopen();
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms, v.primary.as_str()), (Status::Paused, 20 * MIN, "재개"));
    assert_eq!(v.notice, None, "a normal quit, so no recovery notice");
}

#[test]
fn crash_recovery_and_corrupt_file_are_announced() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(2 * MIN);
    // Closed without the quit handling (imitating a crash): reopened while saved as Running
    let mut t = t.reopen();
    let v = t.c.view();
    assert_eq!(v.status, Status::Paused);
    assert_eq!(v.notice, Some(Notice::Recovered.text()));

}

#[test]
fn corrupt_file_is_quarantined_and_announced() {
    let dir = std::env::temp_dir().join(format!("takt-app-test-corrupt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("takt.db"), b"this is not a sqlite file at all, just garbage bytes").unwrap();
    let clock = ManualClock::new(Now { mono_ms: 1, boot_ms: 1, wall_ms: 1_797_908_400_000 });
    let mut c = Controller::open(&dir.join("takt.db"), clock, Options::default(), kst).unwrap();
    let n = c.view().notice.unwrap();
    assert!(n.starts_with("저장 파일을 열 수 없어 따로 보관하고 새로 시작했습니다"), "{}", n);
    assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("takt.corrupt-")));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sleep_notice_and_safety_net_pause() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(MIN);
    t.c.system(Action::SystemSuspend);
    t.clock.sleep(30 * MIN);
    t.c.system(Action::SystemResume);
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms), (Status::Paused, 24 * MIN), "D-04: time asleep is not counted, still paused after waking");
    // A sleep whose notification was missed: the safety net
    t.cmd(Cmd::Toggle);
    t.clock.sleep(5 * MIN);
    t.pass(1000);
    let v = t.c.view();
    assert_eq!(v.status, Status::Paused);
    assert_eq!(v.notice, Some(Notice::SleepDetected.text()));
}

#[test]
fn wake_schedule_depends_on_visibility_and_undo() {
    let mut t = T::new();
    assert_eq!(t.c.next_wake_in_ms(true), None, "ready: nothing to wake up for");
    t.cmd(Cmd::Toggle);
    t.pass(300);
    assert_eq!(t.c.next_wake_in_ms(true), Some(700), "visible: the next second boundary");
    assert_eq!(t.c.next_wake_in_ms(false), Some(30_000 - 300), "hidden: until the checkpoint (30 seconds)");
    let id = t.add("가");
    t.cmd(Cmd::Toggle); // pause
    t.cmd(Cmd::DeleteTask(id));
    assert_eq!(t.c.next_wake_in_ms(false), Some(UNDO_MS), "when the undo period ends");
}

#[test]
fn completion_marks_tray_until_seen() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    assert!(!t.c.completed_unseen);
    t.pass(25 * MIN);
    assert!(t.c.completed_unseen, "D-08: the signal to change the tray icon");
    t.cmd(Cmd::Toggle);
    assert!(!t.c.completed_unseen);
    assert_eq!(t.c.timer_view().tray_tip, format!("{APP_NAME} · 짧은 휴식 · 약 5분 남음"));
}

#[test]
fn texts_for_title_and_tray() {
    assert_eq!(text::window_title(Mode::Focus, Status::Paused, 61_000), format!("01:01 · 집중 일시정지 — {APP_NAME}"));
    assert_eq!(text::tray_tip(Mode::ShortBreak, Status::Ready, 5 * MIN, Some(Mode::Focus)), format!("{APP_NAME} · 집중 완료 · 짧은 휴식 준비"));
    assert_eq!(text::tray_status(Mode::Focus, Status::Running, 90_000), "집중 · 진행 중 · 약 2분 남음");
    assert_eq!(text::tray_status(Mode::Focus, Status::Paused, 90_000), "집중 · 일시정지 · 01:30");
}

/// Restoring from the latest backup after a damaged file is quarantined. Only when pressed, and the file from
/// before the restore is kept too.
#[test]
fn restore_latest_backup_after_quarantine() {
    let dir = std::env::temp_dir().join(format!("takt-app-test-restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("takt.db");
    let backups = dir.join("backups");
    let clock = ManualClock::new(Now { mono_ms: 1, boot_ms: 1, wall_ms: 1_797_908_400_000 });
    let opts = |day: &str| Options { backup: Some((backups.clone(), day.into())), ..Default::default() };
    // Yesterday: a task is created and a backup is made. There is also a backup from the day before (an older one).
    {
        let mut c = Controller::open(&db, clock.clone(), opts("2026-12-19"), kst).unwrap();
        c.handle(Cmd::AddTask("옛 할 일".into()));
        drop(c);
        let mut c = Controller::open(&db, clock.clone(), opts("2026-12-20"), kst).unwrap();
        c.handle(Cmd::AddTask("어제 할 일".into()));
    }
    // A backup is made on the first run of the day, so the backup of the 20th has only the older task.
    // It is made again so that it has both.
    std::fs::remove_file(backups.join("takt-2026-12-20.db")).unwrap();
    {
        let c = Controller::open(&db, clock.clone(), opts("2026-12-20"), kst).unwrap();
        drop(c);
    }
    // Today: the file is damaged
    for side in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", db.display(), side));
    }
    std::fs::write(&db, b"broken broken broken broken broken broken").unwrap();
    let mut c = Controller::open(&db, clock.clone(), opts("2026-12-21"), kst).unwrap();
    let v = c.view();
    assert!(v.notice.unwrap().starts_with("저장 파일을 열 수 없어"));
    assert_eq!(v.restore_offer.as_deref(), Some("백업(2026-12-20)에서 되살리기"), "the most recent backup");
    assert!(v.tasks.is_empty(), "still the new file until the button is pressed");
    assert!(!backups.join("takt-2026-12-21.db").exists(), "the empty file is not backed up on the day of the quarantine");
    c.handle(Cmd::AddTask("오늘 새로 쓴 것".into()));
    c.handle(Cmd::RestoreBackup);
    assert!(c.last_ok, "{:?}", c.view().notice);
    let v = c.view();
    let mut titles: Vec<String> = v.tasks.iter().map(|t| t.title.clone()).collect();
    titles.sort();
    assert_eq!(titles, vec!["어제 할 일".to_string(), "옛 할 일".to_string()]);
    assert!(v.notice.unwrap().starts_with("2026-12-20 백업에서 되살렸습니다"));
    assert_eq!(v.restore_offer, None);
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    assert!(names.iter().any(|n| n.starts_with("takt.corrupt-")), "damaged file kept: {:?}", names);
    assert!(names.iter().any(|n| n.starts_with("takt.before-restore-")), "file from before the restore kept: {:?}", names);
    assert!(!names.iter().any(|n| n.contains("scratch") || n.contains("restore-check")), "temporary files cleaned up: {:?}", names);
    // Works normally after the restore too
    c.handle(Cmd::Toggle);
    assert_eq!(c.view().status, Status::Running);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_offer_without_backup_and_dismiss_withdraws_offer() {
    let dir = std::env::temp_dir().join(format!("takt-app-test-restore2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("backups")).unwrap();
    let db = dir.join("takt.db");
    std::fs::write(&db, b"broken broken broken broken broken broken").unwrap();
    let clock = ManualClock::new(Now { mono_ms: 1, boot_ms: 1, wall_ms: 1_797_908_400_000 });
    let opts = Options { backup: Some((dir.join("backups"), "2026-12-21".into())), ..Default::default() };
    let mut c = Controller::open(&db, clock.clone(), opts.clone(), kst).unwrap();
    assert_eq!(c.view().restore_offer, None, "no offer without a backup");
    drop(c);
    // Even with a backup, closing the notice withdraws the offer
    std::fs::copy(&db, dir.join("backups").join("takt-2026-12-20.db")).unwrap();
    for side in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", db.display(), side));
    }
    std::fs::write(&db, b"broken again broken again broken again").unwrap();
    let mut c = Controller::open(&db, clock, opts, kst).unwrap();
    assert!(c.view().restore_offer.is_some());
    c.handle(Cmd::DismissNotice);
    assert_eq!(c.view().restore_offer, None);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------- Floating timer ----------------

#[test]
fn float_defaults_off_and_toggle_is_remembered() {
    let mut t = T::new();
    let p = t.c.prefs().clone();
    assert!(!p.float_on && !p.float_auto, "off by default (it is optional)");
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(!t.c.float_visible(), "does not appear on minimize unless showing it automatically is turned on");
    t.c.set_main_away(false);
    t.cmd(Cmd::ToggleFloat);
    assert!(t.c.float_visible() && t.c.view().float_visible);
    let mut t = t.reopen();
    assert!(t.c.float_visible(), "what was turned on stays on in the next run");
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.reopen().c.float_visible());
}

#[test]
fn float_auto_shows_while_main_is_away() {
    let mut t = T::new();
    t.cmd(Cmd::SetFloatAuto(true));
    assert!(!t.c.float_visible(), "does not appear while the main window is there");
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
    t.c.set_main_away(false);
    assert!(!t.c.float_visible(), "disappears when the main window is opened again");
    // Turning off one that appeared by itself keeps it from appearing again this time; it appears again on the next minimize
    t.c.set_main_away(true);
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(!t.c.float_visible());
    assert!(t.c.prefs().float_auto && !t.c.prefs().float_on, "the settings stay the same");
    t.cmd(Cmd::ToggleFloat);
    assert!(t.c.float_visible(), "can be turned on again");
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(false);
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
    // One turned on by hand stays when the main window comes back
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(false);
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(true);
    t.c.set_main_away(false);
    assert!(t.c.float_visible());
    // Turning it off while the main window is there does not block the next automatic showing
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
}

#[test]
fn float_does_not_touch_the_session_and_place_is_saved() {
    use takt_app::float::FloatPlace;
    use takt_platform::floating::Rect;
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(90_000);
    let before = t.c.service().snapshot();
    t.cmd(Cmd::ToggleFloat);
    t.cmd(Cmd::ToggleFloat);
    assert_eq!(t.c.service().snapshot(), before, "turning it on and off leaves the session unchanged");
    assert_eq!(t.c.float_place(), None);
    let p = FloatPlace { x: -300, y: 40, monitor: Rect::new(-1920, 0, 0, 1080) };
    t.c.save_float_place(p);
    assert_eq!(t.reopen().c.float_place(), Some(p));
}

// ---------------- Command palette ----------------

impl T {
    /// Opens the palette and runs one line. Returns the remaining error (an empty string if there is none).
    fn run(&mut self, line: &str) -> String {
        self.cmd(Cmd::Palette(true));
        self.cmd(Cmd::PaletteRun(line.into()));
        self.c.view().palette.map(|p| p.error).unwrap_or_default()
    }
}

#[test]
fn palette_start_stop_reset_use_the_same_rules() {
    let mut t = T::new();
    assert_eq!(t.run(":start"), "");
    assert!(!t.c.palette_open(), "closes on success");
    assert_eq!(t.c.view().status, Status::Running);
    assert_eq!(t.run(":start"), text::already_running(), "start does not pause");
    assert_eq!(t.c.view().status, Status::Running);
    t.pass(5 * MIN);
    assert_eq!(t.run(":stop"), "");
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms), (Status::Paused, 20 * MIN), "stop does not discard the remaining time");
    assert_eq!(t.run(":stop"), text::not_running());
    assert_eq!(t.run(":start"), "");
    // A command that discards a running focus session gets the same confirmation prompt as the button (P-03)
    assert_eq!(t.run(":reset"), "");
    let v = t.c.view();
    assert_eq!(v.confirm.as_deref(), Some(text::confirm_discard_focus()));
    assert_eq!((v.status, v.remaining_ms), (Status::Running, 20 * MIN));
    t.cmd(Cmd::ConfirmNo);
    assert_eq!(t.c.view().remaining_ms, 20 * MIN);
    t.run(":reset");
    t.cmd(Cmd::ConfirmYes);
    assert_eq!((t.c.view().status, t.c.view().remaining_ms), (Status::Ready, 25 * MIN));
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 0);
}

#[test]
fn palette_timer_sets_one_focus_only() {
    let mut t = T::new();
    // Ready: applies to the current session at once
    assert_eq!(t.run(":timer 5"), "");
    let v = t.c.view();
    assert_eq!((v.time.as_str(), v.length_note.as_str(), v.notice), ("05:00", "이번 세션만 5분 · 기본 25분", None));
    assert_eq!(v.settings.focus_ms, 25 * MIN, "the saved default stays the same");
    t.complete_focus();
    // During a break: applies to the next focus session
    assert_eq!(t.run(":timer 10"), "");
    let v = t.c.view();
    assert_eq!((v.mode, v.time.as_str()), (Mode::ShortBreak, "05:00"));
    assert_eq!(v.length_note, "다음 집중만 10분 · 기본 25분");
    assert!(v.notice.unwrap().contains("다음 집중부터 한 번만 10분"));
    let mut t = t.reopen();
    assert_eq!(t.c.view().length_note, "다음 집중만 10분 · 기본 25분", "kept across a restart");
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "10:00");
    t.complete_focus();
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "25:00", "once only");
    // A running focus session does not change. "Use default" withdraws it.
    t.cmd(Cmd::Toggle);
    t.run(":timer 50");
    let v = t.c.view();
    assert_eq!((v.time.as_str(), v.length_note.as_str()), ("25:00", "다음 집중만 50분 · 기본 25분"));
    t.cmd(Cmd::DefaultLength);
    assert_eq!(t.c.view().length_note, "");
    for bad in [":timer", ":timer 0", ":timer 181", ":timer abc"] {
        assert_ne!(t.run(bad), "", "{}", bad);
        assert!(t.c.palette_open(), "a wrong command does not close the palette");
    }
    assert_eq!(t.c.view().time, "25:00");
}

#[test]
fn palette_add_settings_quit() {
    let mut t = T::new();
    t.cmd(Cmd::Page(Page::Settings));
    assert_eq!(t.run(":add 보고서 초안"), "");
    let v = t.c.view();
    assert_eq!((v.page, v.tasks.len(), v.tasks[0].title.as_str()), (Page::Tasks, 1, "보고서 초안"));
    assert_ne!(t.run(":add"), "");
    assert_eq!(t.run(":settings"), "");
    assert_eq!(t.c.view().page, Page::Settings);
    assert!(!t.c.take_quit());
    t.cmd(Cmd::Toggle);
    assert_eq!(t.run(":quit"), "");
    assert!(t.c.take_quit(), "the interface quits the same way as the Quit button");
    assert!(!t.c.take_quit(), "once only");
    assert_eq!(t.run(""), "");
    assert!(t.c.palette_open(), "Enter on an empty line does nothing");
}

#[test]
fn palette_list_pick_and_fill() {
    let mut t = T::new();
    t.cmd(Cmd::Palette(true));
    let picked = |t: &mut T| t.c.view().palette.unwrap().rows.iter().position(|r| r.picked);
    assert_eq!(t.c.view().palette.unwrap().rows.len(), 7);
    assert_eq!(picked(&mut t), None);
    t.cmd(Cmd::PaletteMove(1));
    assert_eq!(picked(&mut t), Some(0));
    t.cmd(Cmd::PaletteMove(-1));
    assert_eq!(picked(&mut t), Some(6), "wraps around at the end");
    // If the picked command still needs something typed, Enter fills it in and waits
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteRun("".into()));
    assert_eq!(t.c.view().palette.unwrap().input, ":timer ");
    // Changing the text clears the picked row and the error
    t.cmd(Cmd::PaletteRun(":timer".into()));
    assert_ne!(t.c.view().palette.unwrap().error, "");
    t.cmd(Cmd::PaletteEdit(":s".into()));
    let p = t.c.view().palette.unwrap();
    assert_eq!((p.rows.len(), p.error.as_str()), (3, ""));
    // Tab: fills in the first row. A mouse click runs it at once.
    t.cmd(Cmd::PalettePick { index: None, run: false });
    assert_eq!(t.c.view().palette.unwrap().input, ":start");
    assert_eq!(t.c.view().status, Status::Ready, "only fills in");
    t.cmd(Cmd::PalettePick { index: Some(0), run: true });
    assert_eq!(t.c.view().status, Status::Running);
    assert!(!t.c.palette_open());
    // With a row picked, that command runs even if the typed text also matches another
    t.cmd(Cmd::Palette(true));
    t.cmd(Cmd::PaletteEdit(":st".into()));
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteRun(":st".into()));
    assert_eq!(t.c.view().status, Status::Paused);
}

// ---------------- Colors, start with Windows ----------------

#[test]
fn custom_colors_persist_and_reset() {
    use takt_app::colors::{Rgb, Target, PRESETS};
    let mut t = T::new();
    t.cmd(Cmd::SetColor { target: Target::Focus, color: Some(PRESETS[2].1) });
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "#FF8800".into() });
    let mut t = t.reopen();
    assert_eq!(t.c.prefs().colors.get(Target::Focus), Some(PRESETS[2].1));
    assert_eq!(t.c.prefs().colors.get(Target::Accent), Some(Rgb(255, 0x88, 0)), "saved exactly as picked");
    assert_eq!(t.c.prefs().colors.get(Target::ShortBreak), None);
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "주황".into() });
    assert!(!t.c.last_ok);
    assert_eq!(t.c.view().notice.as_deref(), Some(text::bad_color()));
    assert_eq!(t.c.prefs().colors.get(Target::Accent), Some(Rgb(255, 0x88, 0)), "a wrong value changes nothing");
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "2f5f96".into() });
    assert_eq!(t.c.view().notice, None, "a valid value withdraws the notice");
    t.cmd(Cmd::SetColor { target: Target::Focus, color: None });
    assert_eq!(t.c.prefs().colors.get(Target::Focus), None);
    t.cmd(Cmd::ResetColors);
    let t = t.reopen();
    assert_eq!(t.c.prefs().colors, Default::default());
}

#[test]
fn autostart_setting_only_when_available_and_reads_the_registry() {
    use takt_platform::autostart::Autostart;
    let mut t = T::new();
    t.cmd(Cmd::Page(Page::Settings));
    assert_eq!(t.c.view().autostart, None, "not shown when it cannot be managed");
    t.cmd(Cmd::SetAutostart(true));
    assert!(t.c.last_ok);
    // A test key (not the real Run key). The value is deleted at the end.
    let base = format!(r"Software\TaktTest-ctl-{}", std::process::id());
    let a = Autostart::under(&base, std::path::Path::new(r"C:\t\fermatock.exe"));
    t.c.set_autostart_entry(Some(a.clone()));
    assert_eq!(t.c.view().autostart, Some(false), "off by default");
    t.cmd(Cmd::SetAutostart(true));
    assert_eq!((t.c.view().autostart, a.is_enabled()), (Some(true), true));
    a.set(false).unwrap(); // turned off from outside (Windows Settings, for example)
    assert_eq!(t.c.view().autostart, Some(false), "the registry is the source of truth");
    t.cmd(Cmd::Page(Page::Tasks));
    assert_eq!(t.c.view().autostart, None);
    delete_test_key(&base);
}

#[cfg(windows)]
fn delete_test_key(base: &str) {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegDeleteTreeW(key: isize, sub: *const u16) -> i32;
    }
    assert!(base.contains("TaktTest-"));
    let w: Vec<u16> = base.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { RegDeleteTreeW(0x8000_0001u32 as i32 as isize, w.as_ptr()) };
}

/// The About screen leaves a running session alone and does not read setting values such as start with Windows.
#[test]
fn about_page_keeps_the_timer_running() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::Page(Page::About));
    let v = t.c.view();
    assert_eq!((v.page, v.status, v.autostart), (Page::About, Status::Running, None));
    t.cmd(Cmd::Page(Page::Tasks));
    assert_eq!(t.c.view().status, Status::Running);
}

/// Do not disturb is wanted only while a focus session is really running (docs/do-not-disturb.md).
#[test]
fn do_not_disturb_follows_the_running_focus_session() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.dnd_want(), Want::Off, "off by default");
    t.cmd(Cmd::SetDnd(true));
    let Want::Focus(first) = t.c.dnd_want() else { panic!("turned on during a session") };
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.dnd_want(), Want::Rest, "paused");
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.dnd_want(), Want::Focus(first.clone()), "the same session after a pause");
    t.c.system(Action::SystemSuspend);
    assert_eq!(t.c.dnd_want(), Want::Rest, "sleep");
    t.cmd(Cmd::Toggle);
    t.pass(25 * MIN);
    assert_eq!((t.c.view().mode, t.c.dnd_want()), (Mode::ShortBreak, Want::Rest));
    t.cmd(Cmd::Toggle);
    assert_eq!((t.c.view().status, t.c.dnd_want()), (Status::Running, Want::Rest), "a running break");
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    t.cmd(Cmd::ConfirmYes);
    t.cmd(Cmd::Toggle);
    let Want::Focus(second) = t.c.dnd_want() else { panic!() };
    assert_ne!(first, second);
    // A failure is shown only while the setting is on
    t.c.set_dnd_failed(true);
    assert!(t.c.view().dnd_failed);
    t.cmd(Cmd::SetDnd(false));
    assert_eq!((t.c.dnd_want(), t.c.view().dnd_failed), (Want::Off, false));
}

#[test]
fn a_test_run_does_not_reach_the_real_do_not_disturb() {
    let none = |_: &str| None;
    assert_eq!(dnd_source(true, none), None);
    assert_eq!(dnd_source(false, none), Some(Source::Windows));
    assert_eq!(dnd_source(true, |k| (k == ENV_DND).then(|| "x.txt".into())), Some(Source::File("x.txt".into())));
    assert_eq!(dnd_source(true, |k| (k == ENV_DND).then(|| "windows".into())), Some(Source::Windows));
}
