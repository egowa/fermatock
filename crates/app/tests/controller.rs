//! 4단계 화면 동작 로직(controller) 시험. Slint 없이, 가상 시계와 임시 저장 파일로 돌린다.
//! 이름 앞부분은 확인하는 규칙·수용 기준 번호다.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::controller::{CloseOutcome, UNDO_MS};
use takt_app::text::Notice;
use takt_app::{text, Cmd, Controller, Page};
use takt_core::{Action, Mode, Now, Status, APP_NAME};
use takt_platform::LocalTime;
use takt_service::{Event, ManualClock, Options};

const MIN: i64 = 60_000;
static N: AtomicU32 = AtomicU32::new(0);

/// 고정 시간대(UTC+9) 변환. 실제 앱은 Windows 설정을 쓴다.
fn kst(utc_ms: i64) -> LocalTime {
    let s = utc_ms / 1000 + 9 * 3600;
    let days = s.div_euclid(86_400);
    let sec = s.rem_euclid(86_400);
    // 1970-01-01부터 날짜 계산(그레고리력)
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

    /// 같은 파일을 다시 연다(앞의 연결은 정리 절차 없이 닫힌다: 비정상 종료와 같은 모양).
    fn reopen(mut self) -> T {
        let path = self.dir.join("takt.db");
        // 앞 연결을 닫으려고 임시 파일로 바꿔 끼운 뒤 떨어뜨린다.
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
        assert!(self.c.last_ok, "할 일 추가 실패: {:?}", self.c.view().notice);
        self.c.view().tasks.iter().find(|t| t.title == title.trim()).expect("추가한 할 일").id
    }

    /// 지금 모드(집중)를 시작해 끝까지.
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

// ---------------- 4-2 타이머 ----------------

#[test]
fn ac01_start_without_task_runs_25min_focus() {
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
fn ac02_focus_setting_5min_applies_to_new_session_not_running_one() {
    let mut t = T::new();
    t.cmd(Cmd::Page(Page::Settings));
    t.cmd(Cmd::SettingLength { mode: Mode::Focus, delta_min: -20 });
    let v = t.c.view();
    assert_eq!(v.settings.focus_ms, 5 * MIN);
    assert_eq!(v.time, "05:00", "준비 상태면 바로 반영(01 문서 2.3절)");
    t.cmd(Cmd::Toggle);
    assert_eq!(t.c.view().remaining_ms, 5 * MIN);
    // 진행 중에 바꿔도 이번 세션은 그대로(P-05)
    t.cmd(Cmd::SettingLength { mode: Mode::Focus, delta_min: 10 });
    assert_eq!(t.c.view().remaining_ms, 5 * MIN);
    assert_eq!(t.c.view().settings.focus_ms, 15 * MIN);
    // 범위 밖은 끝에서 멈춘다(1~180분)
    for _ in 0..200 {
        t.cmd(Cmd::SettingLength { mode: Mode::ShortBreak, delta_min: 1 });
    }
    assert_eq!(t.c.view().settings.short_break_ms, 180 * MIN);
    for _ in 0..20 {
        t.cmd(Cmd::SettingInterval(-1));
    }
    assert_eq!(t.c.view().settings.long_break_interval, 1);
    // 다시 열어도 유지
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
    assert_eq!(v.settings.focus_ms, 25 * MIN, "기본값은 그대로");
    // 기본으로 되돌리기
    t.cmd(Cmd::DefaultLength);
    assert_eq!(t.c.view().time, "25:00");
    assert_eq!(t.c.view().length_note, "");
    t.cmd(Cmd::AdjustLength(-1000));
    assert_eq!(t.c.view().time, "01:00", "1분 아래로 내려가지 않음");
    t.cmd(Cmd::AdjustLength(4));
    t.complete_focus();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Ready));
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "25:00", "완료 뒤 기본 길이로");
    // 진행 중에는 조정할 수 없다(안내)
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::AdjustLength(1));
    assert!(!t.c.last_ok);
    assert_eq!(t.c.view().notice.as_deref(), Some(text::not_ready_length()));
    assert!(!t.c.view().can_adjust_length);
}

#[test]
fn ac07_four_focus_sessions_lead_to_long_break_ready_not_running() {
    let mut t = T::new();
    for i in 1..=4 {
        if i > 1 {
            t.cmd(Cmd::SwitchMode(Mode::Focus)); // 휴식을 건너뛰고 다음 집중
        }
        let ev = t.complete_focus();
        assert!(ev.iter().any(|e| matches!(e, Event::Completed { finished: Mode::Focus, .. })));
        assert_eq!(t.c.view().cycle, format!("{} / 4", i));
    }
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::LongBreak, Status::Ready), "기본 자동 시작 OFF");
    assert_eq!(v.status_line, "집중 완료 · 긴 휴식 준비");
    t.pass(10 * MIN);
    assert_eq!(t.c.view().status, Status::Ready, "시간이 지나도 시작하지 않음");
    // 긴 휴식 완료 → 순환 0(C3-(a))
    t.cmd(Cmd::Toggle);
    t.pass(15 * MIN);
    assert_eq!(t.c.view().cycle, "0 / 4");
}

#[test]
fn ac08_auto_start_settings_apply_separately() {
    let mut t = T::new();
    t.cmd(Cmd::SettingAutoBreaks(true));
    t.complete_focus();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Running), "휴식 자동 시작");
    t.pass(5 * MIN);
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::Focus, Status::Ready), "집중은 자동 시작 안 함");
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
    assert_eq!(text::next_break(4, 4, Mode::Focus), "이번 집중이 끝나면 짧은 휴식", "도달한 채 시작하면 먼저 0(C3-(b))");
    assert_eq!(text::next_break(0, 1, Mode::Focus), "이번 집중이 끝나면 긴 휴식");
    assert_eq!(text::next_break(1, 4, Mode::ShortBreak), "");
}

// ---------------- P-03 확인 ----------------

#[test]
fn p03_discarding_running_focus_asks_once_and_timer_keeps_going() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(MIN);
    t.cmd(Cmd::Reset);
    let v = t.c.view();
    assert_eq!(v.confirm.as_deref(), Some(text::confirm_discard_focus()));
    assert_eq!(v.status, Status::Running, "묻는 동안 타이머는 계속");
    t.pass(MIN);
    assert_eq!(t.c.view().remaining_ms, 23 * MIN);
    t.cmd(Cmd::ConfirmNo);
    assert_eq!(t.c.view().confirm, None);
    assert_eq!(t.c.view().status, Status::Running);
    // 모드 전환도 묻는다. 버리면 기록 없이 전환
    t.cmd(Cmd::SwitchMode(Mode::ShortBreak));
    assert!(t.c.view().confirm.is_some());
    t.cmd(Cmd::ConfirmYes);
    let v = t.c.view();
    assert_eq!((v.mode, v.status, v.confirm.clone()), (Mode::ShortBreak, Status::Ready, None));
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 0, "버린 집중은 기록 없음(AC-04)");
    // 휴식과 Ready는 묻지 않는다
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::Reset);
    assert_eq!(t.c.view().confirm, None);
    assert_eq!(t.c.view().status, Status::Ready);
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().confirm, None);
    // 일시정지한 집중도 묻는다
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
    t.pass(MIN); // 묻는 사이에 끝남
    let v = t.c.view();
    assert_eq!(v.confirm, None, "끝난 세션에 대한 질문은 거둔다");
    assert_eq!((v.mode, v.status), (Mode::ShortBreak, Status::Ready));
    t.cmd(Cmd::ConfirmYes); // 늦게 눌러도 아무것도 버리지 않음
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
    // 5분 뒤 완료 → 휴식 5분 자동 → 다시 집중 자동: 새 집중이 진행 중
    t.clock.advance(10 * MIN + 1000);
    t.c.tick();
    let v = t.c.view();
    assert_eq!((v.mode, v.status), (Mode::Focus, Status::Running));
    assert_eq!(v.confirm, None);
    t.cmd(Cmd::ConfirmYes);
    assert_eq!(t.c.view().status, Status::Running, "새 세션은 버리지 않음");
}

// ---------------- 4-3 할 일 ----------------

#[test]
fn ac05_selected_task_gets_one_count_and_exact_time() {
    let mut t = T::new();
    let id = t.add("보고서 초안");
    t.cmd(Cmd::ClickTask(id));
    let v = t.c.view();
    assert!(v.tasks[0].selected);
    assert_eq!(v.session_target, "이번 세션 → 보고서 초안");
    t.cmd(Cmd::Toggle);
    t.pass(3 * MIN);
    t.cmd(Cmd::Toggle); // 일시정지 시간은 들어가지 않는다(P-06)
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
    assert!(!v.tasks[0].selected && v.tasks[1].selected, "선택은 하나");
    t.cmd(Cmd::ClickTask(b));
    assert!(t.c.view().tasks.iter().all(|r| !r.selected), "다시 누르면 해제");
    t.cmd(Cmd::ClickTask(a));
    t.cmd(Cmd::Toggle);
    t.cmd(Cmd::SetDone(a, true)); // 진행 중 선택된 할 일을 완료 → 선택 풀림 → 미할당 기록
    assert_eq!(t.c.view().session_target, "이번 세션 → 할 일 없음(미할당으로 기록)");
    t.cmd(Cmd::ShowDone(true));
    t.cmd(Cmd::ClickTask(a));
    assert!(t.c.view().done_tasks.iter().all(|r| !r.selected), "완료한 할 일은 고를 수 없다");
    t.pass(25 * MIN);
    assert_eq!(t.c.view().unassigned_count, 1);
}

#[test]
fn ac13_done_tasks_are_hidden_by_default_and_can_be_shown() {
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
    assert_eq!(t.c.view().tasks.len(), 2, "완료 취소하면 목록으로");
}

#[test]
fn add_edit_rename_estimate_and_validation() {
    let mut t = T::new();
    t.cmd(Cmd::AddTask("   ".into()));
    assert!(t.c.view().tasks.is_empty(), "빈 제목은 추가하지 않음");
    let id = t.add("  한글 제목 jkrdo  ");
    assert_eq!(t.c.view().tasks[0].title, "한글 제목 jkrdo", "앞뒤 공백 제거, 글자 그대로");
    t.cmd(Cmd::BeginEdit(id));
    assert_eq!(t.c.view().editing, Some((id, "한글 제목 jkrdo".into(), None)));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::EditEstimate(1));
    t.cmd(Cmd::SaveEdit { title: "".into() });
    assert!(!t.c.last_ok);
    assert!(t.c.view().editing.is_some(), "빈 제목이면 수정을 계속");
    t.cmd(Cmd::DismissNotice);
    t.cmd(Cmd::SaveEdit { title: "새 제목".into() });
    let v = t.c.view();
    assert_eq!(v.editing, None);
    assert_eq!((v.tasks[0].title.as_str(), v.tasks[0].estimate, v.tasks[0].progress.as_str()), ("새 제목", Some(3), "0 / 3"));
    // 예상을 0으로 내리면 "없음"
    t.cmd(Cmd::BeginEdit(id));
    for _ in 0..5 {
        t.cmd(Cmd::EditEstimate(-1));
    }
    assert_eq!(t.c.view().editing.unwrap().2, None);
    t.cmd(Cmd::CancelEdit);
    assert_eq!(t.c.view().tasks[0].estimate, Some(3), "취소하면 그대로");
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
    assert_eq!(v.unassigned_count, 1, "지운 할 일의 기록은 미할당으로 보인다");
    assert_eq!(t.c.service().snapshot().selected_task, None, "선택이 풀림(D-02 규칙 4)");
    t.cmd(Cmd::Undo);
    let v = t.c.view();
    assert_eq!(v.tasks.len(), 1);
    assert!(v.tasks[0].selected, "선택도 되살린다");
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
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM tasks"), 0, "정리됨");
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records WHERE task_id IS NULL"), 1, "기록은 미할당으로 남음");
    t.cmd(Cmd::Undo);
    assert!(t.c.view().tasks.is_empty(), "기간이 지나면 되살리지 않음");
}

#[test]
fn second_delete_finalizes_the_first() {
    let mut t = T::new();
    let a = t.add("가");
    let b = t.add("나");
    t.cmd(Cmd::DeleteTask(a));
    t.cmd(Cmd::DeleteTask(b));
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM tasks"), 1, "첫 번째는 확정·정리, 두 번째는 실행 취소 대기");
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
    t.cmd(Cmd::MoveTask { id: c, up: true }); // 맨 위에서 위로: 그대로
    assert_eq!(names(&mut t), vec!["C", "A"]);
    t.cmd(Cmd::MoveTask { id: c, up: false });
    assert_eq!(names(&mut t), vec!["A", "C"]);
    t.cmd(Cmd::SetDone(b, false));
    assert_eq!(names(&mut t).len(), 3);
    t.cmd(Cmd::MoveTask { id: a, up: false });
    t.cmd(Cmd::MoveTask { id: a, up: false });
    assert_eq!(names(&mut t).last().unwrap(), "A");
}

// ---------------- 4-4 기록 ----------------

#[test]
fn ac06_post_assignment_change_and_unassign_keep_totals_consistent() {
    let mut t = T::new();
    let a = t.add("가");
    let b = t.add("나");
    for _ in 0..3 {
        t.complete_focus();
        t.cmd(Cmd::SwitchMode(Mode::Focus));
    }
    t.cmd(Cmd::Page(Page::Records));
    let v = t.c.view();
    assert_eq!((v.unassigned_count, v.records.len(), v.unassigned_only), (3, 3, true), "기본 필터는 미할당만");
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
        assert_eq!(ca + cb + un as i64, 3, "할당·미할당 합 = 전체 기록");
    };
    check(&mut t, 2, 1, 0);
    assert!(t.c.view().records.is_empty(), "미할당만 보기: 모두 할당됨");
    t.cmd(Cmd::RecordFilter { unassigned_only: false });
    let v = t.c.view();
    assert_eq!(v.records.len(), 3);
    assert!(v.records.iter().all(|r| r.task_title != text::unassigned()));
    t.cmd(Cmd::AssignRecord { record: ids[1], task: Some(b) }); // 변경
    check(&mut t, 1, 2, 0);
    t.cmd(Cmd::AssignRecord { record: ids[0], task: None }); // 해제
    check(&mut t, 0, 2, 1);
    assert_eq!(t.c.view().cycle, cycle_before, "C6: 사후 할당은 카운터와 무관");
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
    assert!(t.c.last_ok, "완료한 할 일에도 사후 할당 가능");
    // 다음 날이 되면 날짜로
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
    assert_eq!(v.tasks[0].count, 0, "지운 기록은 집계에서 빠짐");
    assert_eq!(v.undo.as_deref(), Some(text::undo_record()));
    assert_eq!(v.cycle, "1 / 4", "C6");
    t.cmd(Cmd::Undo);
    let v = t.c.view();
    assert_eq!((v.records.len(), v.tasks[0].count), (1, 1));
    // 기간이 지나면 확정
    t.cmd(Cmd::DeleteRecord(rid));
    t.pass(UNDO_MS);
    assert_eq!(t.raw_count("SELECT COUNT(*) FROM focus_records"), 0);
}

// ---------------- 4-5 창·종료, 안내 ----------------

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
fn ac10_explicit_quit_saves_paused_and_restores_same_remaining() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(5 * MIN);
    t.c.shutdown();
    t.clock.advance(60 * MIN); // 꺼져 있던 시간
    let mut t = t.reopen();
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms, v.primary.as_str()), (Status::Paused, 20 * MIN, "재개"));
    assert_eq!(v.notice, None, "정상 종료라 복원 안내 없음");
}

#[test]
fn crash_recovery_and_corrupt_file_are_announced() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(2 * MIN);
    // 종료 처리 없이 닫힘(비정상 종료 흉내): Running으로 저장된 채 다시 연다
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
    assert_eq!((v.status, v.remaining_ms), (Status::Paused, 24 * MIN), "D-04: 절전 시간 불인정, 복귀 후에도 일시정지");
    // 통지를 놓친 절전: 안전망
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
    assert_eq!(t.c.next_wake_in_ms(true), None, "준비 상태: 깨어날 일 없음");
    t.cmd(Cmd::Toggle);
    t.pass(300);
    assert_eq!(t.c.next_wake_in_ms(true), Some(700), "보이면 다음 초 경계");
    assert_eq!(t.c.next_wake_in_ms(false), Some(30_000 - 300), "숨으면 checkpoint(30초)까지");
    let id = t.add("가");
    t.cmd(Cmd::Toggle); // 일시정지
    t.cmd(Cmd::DeleteTask(id));
    assert_eq!(t.c.next_wake_in_ms(false), Some(UNDO_MS), "실행 취소 기간이 끝날 때");
}

#[test]
fn completion_marks_tray_until_seen() {
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    assert!(!t.c.completed_unseen);
    t.pass(25 * MIN);
    assert!(t.c.completed_unseen, "D-08: 트레이 아이콘 모양을 바꿀 신호");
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

/// 손상 격리 뒤 최근 백업에서 되살리기. 누를 때만, 되살리기 전 파일도 보관.
#[test]
fn restore_latest_backup_after_quarantine() {
    let dir = std::env::temp_dir().join(format!("takt-app-test-restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("takt.db");
    let backups = dir.join("backups");
    let clock = ManualClock::new(Now { mono_ms: 1, boot_ms: 1, wall_ms: 1_797_908_400_000 });
    let opts = |day: &str| Options { backup: Some((backups.clone(), day.into())), ..Default::default() };
    // 어제: 할 일 하나를 만들고 백업이 생김. 그 전날 백업도 하나(더 오래된 것).
    {
        let mut c = Controller::open(&db, clock.clone(), opts("2026-12-19"), kst).unwrap();
        c.handle(Cmd::AddTask("옛 할 일".into()));
        drop(c);
        let mut c = Controller::open(&db, clock.clone(), opts("2026-12-20"), kst).unwrap();
        c.handle(Cmd::AddTask("어제 할 일".into()));
    }
    // 백업은 그날 첫 실행 때 만들어지므로 20일 백업에는 "옛 할 일"만 있다. 20일 백업에 둘 다 넣으려고 다시 만든다.
    std::fs::remove_file(backups.join("takt-2026-12-20.db")).unwrap();
    {
        let c = Controller::open(&db, clock.clone(), opts("2026-12-20"), kst).unwrap();
        drop(c);
    }
    // 오늘: 파일이 망가짐
    for side in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", db.display(), side));
    }
    std::fs::write(&db, b"broken broken broken broken broken broken").unwrap();
    let mut c = Controller::open(&db, clock.clone(), opts("2026-12-21"), kst).unwrap();
    let v = c.view();
    assert!(v.notice.unwrap().starts_with("저장 파일을 열 수 없어"));
    assert_eq!(v.restore_offer.as_deref(), Some("백업(2026-12-20)에서 되살리기"), "가장 최근 백업");
    assert!(v.tasks.is_empty(), "누르기 전에는 새 파일 그대로");
    assert!(!backups.join("takt-2026-12-21.db").exists(), "격리한 날은 빈 파일을 백업하지 않음");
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
    assert!(names.iter().any(|n| n.starts_with("takt.corrupt-")), "손상 파일 보관: {:?}", names);
    assert!(names.iter().any(|n| n.starts_with("takt.before-restore-")), "되살리기 전 파일 보관: {:?}", names);
    assert!(!names.iter().any(|n| n.contains("scratch") || n.contains("restore-check")), "임시 파일 정리: {:?}", names);
    // 되살린 뒤에도 정상 동작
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
    assert_eq!(c.view().restore_offer, None, "백업이 없으면 제안하지 않음");
    drop(c);
    // 백업이 있어도 안내를 닫으면 제안을 거둔다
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

// ---------------- 6-1 플로팅 타이머 ----------------

#[test]
fn fr_u03_float_defaults_off_and_toggle_is_remembered() {
    let mut t = T::new();
    let p = t.c.prefs().clone();
    assert!(!p.float_on && !p.float_auto, "기본은 꺼짐(PRD: 선택적)");
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(!t.c.float_visible(), "자동 띄우기를 켜지 않으면 최소화해도 뜨지 않는다");
    t.c.set_main_away(false);
    t.cmd(Cmd::ToggleFloat);
    assert!(t.c.float_visible() && t.c.view().float_visible);
    let mut t = t.reopen();
    assert!(t.c.float_visible(), "켜 둔 것은 다음 실행에도");
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.reopen().c.float_visible());
}

#[test]
fn fr_u03_float_auto_shows_while_main_is_away() {
    let mut t = T::new();
    t.cmd(Cmd::SetFloatAuto(true));
    assert!(!t.c.float_visible(), "메인 창이 있는 동안에는 뜨지 않는다");
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
    t.c.set_main_away(false);
    assert!(!t.c.float_visible(), "메인 창을 다시 열면 사라진다");
    // 저절로 뜬 것을 끄면 이번에는 다시 뜨지 않고, 다음에 최소화하면 다시 뜬다
    t.c.set_main_away(true);
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(!t.c.float_visible());
    assert!(t.c.prefs().float_auto && !t.c.prefs().float_on, "설정은 그대로");
    t.cmd(Cmd::ToggleFloat);
    assert!(t.c.float_visible(), "다시 켤 수 있다");
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(false);
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
    // 직접 켜 둔 것은 메인 창이 돌아와도 남는다
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(false);
    t.cmd(Cmd::ToggleFloat);
    t.c.set_main_away(true);
    t.c.set_main_away(false);
    assert!(t.c.float_visible());
    // 메인 창이 있을 때 끈 것은 다음 자동 띄우기를 막지 않는다
    t.cmd(Cmd::ToggleFloat);
    assert!(!t.c.float_visible());
    t.c.set_main_away(true);
    assert!(t.c.float_visible());
}

#[test]
fn fr_u03_float_does_not_touch_the_session_and_place_is_saved() {
    use takt_app::float::FloatPlace;
    use takt_platform::floating::Rect;
    let mut t = T::new();
    t.cmd(Cmd::Toggle);
    t.pass(90_000);
    let before = t.c.service().snapshot();
    t.cmd(Cmd::ToggleFloat);
    t.cmd(Cmd::ToggleFloat);
    assert_eq!(t.c.service().snapshot(), before, "켜고 꺼도 세션은 그대로");
    assert_eq!(t.c.float_place(), None);
    let p = FloatPlace { x: -300, y: 40, monitor: Rect::new(-1920, 0, 0, 1080) };
    t.c.save_float_place(p);
    assert_eq!(t.reopen().c.float_place(), Some(p));
}

// ---------------- 6-2 명령어 팔레트 ----------------

impl T {
    /// 팔레트를 열고 한 줄 실행. 남은 오류(없으면 빈 글자)를 돌려준다.
    fn run(&mut self, line: &str) -> String {
        self.cmd(Cmd::Palette(true));
        self.cmd(Cmd::PaletteRun(line.into()));
        self.c.view().palette.map(|p| p.error).unwrap_or_default()
    }
}

#[test]
fn ac21_palette_start_stop_reset_use_the_same_rules() {
    let mut t = T::new();
    assert_eq!(t.run(":start"), "");
    assert!(!t.c.palette_open(), "되면 닫힌다");
    assert_eq!(t.c.view().status, Status::Running);
    assert_eq!(t.run(":start"), text::already_running(), "시작은 멈추지 않는다");
    assert_eq!(t.c.view().status, Status::Running);
    t.pass(5 * MIN);
    assert_eq!(t.run(":stop"), "");
    let v = t.c.view();
    assert_eq!((v.status, v.remaining_ms), (Status::Paused, 20 * MIN), "멈춤은 남은 시간을 버리지 않는다");
    assert_eq!(t.run(":stop"), text::not_running());
    assert_eq!(t.run(":start"), "");
    // 진행 중 집중을 버리는 명령은 단추와 같은 확인 질문(P-03)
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
fn ac22_palette_timer_sets_one_focus_only() {
    let mut t = T::new();
    // 준비 상태: 지금 세션에 바로
    assert_eq!(t.run(":timer 5"), "");
    let v = t.c.view();
    assert_eq!((v.time.as_str(), v.length_note.as_str(), v.notice), ("05:00", "이번 세션만 5분 · 기본 25분", None));
    assert_eq!(v.settings.focus_ms, 25 * MIN, "저장된 기본값은 그대로");
    t.complete_focus();
    // 휴식 중: 다음 집중에
    assert_eq!(t.run(":timer 10"), "");
    let v = t.c.view();
    assert_eq!((v.mode, v.time.as_str()), (Mode::ShortBreak, "05:00"));
    assert_eq!(v.length_note, "다음 집중만 10분 · 기본 25분");
    assert!(v.notice.unwrap().contains("다음 집중부터 한 번만 10분"));
    let mut t = t.reopen();
    assert_eq!(t.c.view().length_note, "다음 집중만 10분 · 기본 25분", "껐다 켜도 남는다");
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "10:00");
    t.complete_focus();
    t.cmd(Cmd::SwitchMode(Mode::Focus));
    assert_eq!(t.c.view().time, "25:00", "한 번만");
    // 진행 중 집중은 바뀌지 않는다. "기본으로"가 거둔다.
    t.cmd(Cmd::Toggle);
    t.run(":timer 50");
    let v = t.c.view();
    assert_eq!((v.time.as_str(), v.length_note.as_str()), ("25:00", "다음 집중만 50분 · 기본 25분"));
    t.cmd(Cmd::DefaultLength);
    assert_eq!(t.c.view().length_note, "");
    for bad in [":timer", ":timer 0", ":timer 181", ":timer abc"] {
        assert_ne!(t.run(bad), "", "{}", bad);
        assert!(t.c.palette_open(), "틀리면 팔레트를 닫지 않는다");
    }
    assert_eq!(t.c.view().time, "25:00");
}

#[test]
fn ac21_palette_add_settings_quit() {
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
    assert!(t.c.take_quit(), "화면이 종료 단추와 같은 길로 끝낸다");
    assert!(!t.c.take_quit(), "한 번만");
    assert_eq!(t.run(""), "");
    assert!(t.c.palette_open(), "빈 줄에서 Enter는 아무 일도 하지 않는다");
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
    assert_eq!(picked(&mut t), Some(6), "끝에서 돌아간다");
    // 고른 명령에 적을 것이 남았으면 Enter는 채워 두고 기다린다
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteRun("".into()));
    assert_eq!(t.c.view().palette.unwrap().input, ":timer ");
    // 글자를 바꾸면 고른 줄과 오류가 풀린다
    t.cmd(Cmd::PaletteRun(":timer".into()));
    assert_ne!(t.c.view().palette.unwrap().error, "");
    t.cmd(Cmd::PaletteEdit(":s".into()));
    let p = t.c.view().palette.unwrap();
    assert_eq!((p.rows.len(), p.error.as_str()), (3, ""));
    // Tab: 첫 줄을 채운다. 마우스로 누르면 바로 실행한다.
    t.cmd(Cmd::PalettePick { index: None, run: false });
    assert_eq!(t.c.view().palette.unwrap().input, ":start");
    assert_eq!(t.c.view().status, Status::Ready, "채우기만 한다");
    t.cmd(Cmd::PalettePick { index: Some(0), run: true });
    assert_eq!(t.c.view().status, Status::Running);
    assert!(!t.c.palette_open());
    // 고른 줄이 있으면 적은 글자가 겹쳐도 그 명령을 실행한다
    t.cmd(Cmd::Palette(true));
    t.cmd(Cmd::PaletteEdit(":st".into()));
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteMove(1));
    t.cmd(Cmd::PaletteRun(":st".into()));
    assert_eq!(t.c.view().status, Status::Paused);
}

// ---------------- 6-3 색, 6-4 자동 실행 ----------------

#[test]
fn custom_colors_persist_and_reset() {
    use takt_app::colors::{Rgb, Target, PRESETS};
    let mut t = T::new();
    t.cmd(Cmd::SetColor { target: Target::Focus, color: Some(PRESETS[2].1) });
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "#FF8800".into() });
    let mut t = t.reopen();
    assert_eq!(t.c.prefs().colors.get(Target::Focus), Some(PRESETS[2].1));
    assert_eq!(t.c.prefs().colors.get(Target::Accent), Some(Rgb(255, 0x88, 0)), "고른 값 그대로 저장");
    assert_eq!(t.c.prefs().colors.get(Target::ShortBreak), None);
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "주황".into() });
    assert!(!t.c.last_ok);
    assert_eq!(t.c.view().notice.as_deref(), Some(text::bad_color()));
    assert_eq!(t.c.prefs().colors.get(Target::Accent), Some(Rgb(255, 0x88, 0)), "틀린 값은 바꾸지 않는다");
    t.cmd(Cmd::SetColorText { target: Target::Accent, text: "2f5f96".into() });
    assert_eq!(t.c.view().notice, None, "맞게 적으면 안내를 거둔다");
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
    assert_eq!(t.c.view().autostart, None, "다룰 수 없으면 보이지 않는다");
    t.cmd(Cmd::SetAutostart(true));
    assert!(t.c.last_ok);
    // 시험용 키(진짜 Run 키가 아님). 값은 마지막에 지운다.
    let base = format!(r"Software\TaktTest-ctl-{}", std::process::id());
    let a = Autostart::under(&base, std::path::Path::new(r"C:\t\fermatock.exe"));
    t.c.set_autostart_entry(Some(a.clone()));
    assert_eq!(t.c.view().autostart, Some(false), "기본은 꺼짐");
    t.cmd(Cmd::SetAutostart(true));
    assert_eq!((t.c.view().autostart, a.is_enabled()), (Some(true), true));
    a.set(false).unwrap(); // 밖(Windows 설정 등)에서 끔
    assert_eq!(t.c.view().autostart, Some(false), "레지스트리가 기준");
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

/// 7단계: 앱 정보 화면은 진행 중인 세션을 건드리지 않고, 자동 실행 같은 설정 값도 읽지 않는다.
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
