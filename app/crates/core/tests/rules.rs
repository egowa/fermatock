//! 3-1. 상태 기계: 01 문서·PRD 규칙마다 단위 테스트. 테스트 이름 앞부분이 규칙 번호다.
//! 가상 시계라 25분 세션도 즉시 끝난다.

mod common;
use common::*;
use takt_core::timer::CycleReset;
use takt_core::{Action, Effect, Mode, Rejected, Settings, SettingsError, SoundCue, Status, TimerState};

// ---------- FR-T01 기본값, AC-01, AC-02 ----------

#[test]
fn fr_t01_defaults_25_5_15_interval_4_auto_off() {
    let s = Settings::default();
    assert_eq!((s.focus_ms, s.short_break_ms, s.long_break_ms), (mins(25), mins(5), mins(15)));
    assert_eq!(s.long_break_interval, 4);
    assert!(!s.auto_start_breaks && !s.auto_start_focus);
    assert_eq!(s.validate(), Ok(()));
}

#[test]
fn ac01_start_without_task_runs_25min_focus() {
    let mut h = H::default();
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::Focus, Status::Ready, mins(25)));
    assert!(h.t.state.session_id.is_none(), "Ready에는 세션 ID가 없다");
    h.act(Action::Start);
    assert_eq!(h.status(), Status::Running);
    assert!(h.t.state.selected_task.is_none());
    h.wait(1000);
    assert_eq!(h.rem(), mins(25) - 1000);
}

#[test]
fn ac02_focus_set_to_5min_new_session_is_5min() {
    let mut h = H::default();
    let s = Settings { focus_ms: mins(5), ..Settings::default() };
    h.act(Action::UpdateSettings(s));
    assert_eq!(h.rem(), mins(5), "Ready면 즉시 반영(01 2.3)");
    h.act(Action::Start);
    h.wait(mins(5));
    let e = h.tick();
    assert_eq!(records_in(&e)[0].duration_ms, mins(5));
}

// ---------- FR-T02 상태 기계 ----------

#[test]
fn fr_t02_ac03_pause_freezes_and_resume_continues_from_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(10));
    h.act(Action::Pause);
    assert_eq!(h.status(), Status::Paused);
    let frozen = h.rem();
    assert_eq!(frozen, mins(15));
    h.wait(HOUR);
    h.tick();
    assert_eq!(h.rem(), frozen, "일시정지 동안 줄지 않음");
    h.act(Action::Resume);
    h.wait(mins(5));
    assert_eq!(h.rem(), mins(10), "남은 시간부터 재개");
}

#[test]
fn fr_t02_toggle_cycles_ready_running_paused() {
    let mut h = H::default();
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Running);
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Paused);
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Running);
}

#[test]
fn fr_t02_start_while_running_and_pause_while_ready_are_noops() {
    let mut h = H::default();
    assert!(h.act(Action::Pause).is_empty());
    assert!(h.act(Action::Resume).is_empty());
    h.act(Action::Start);
    let id = h.t.state.session_id.clone();
    h.wait(1000);
    assert!(h.act(Action::Start).is_empty());
    assert_eq!(h.t.state.session_id, id, "같은 세션 유지");
}

#[test]
fn fr_d03_pauses_then_complete_records_full_target_length() {
    // "25분 세션을 일시정지했다 다시 완료하면 1회, 25분. 정지한 시간은 포함하지 않는다."
    let mut h = H::default();
    h.act(Action::Start);
    for _ in 0..3 {
        h.wait(mins(5));
        h.act(Action::Pause);
        h.wait(mins(30));
        h.act(Action::Resume);
    }
    h.run_to_end();
    let r = h.records();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].duration_ms, mins(25));
}

#[test]
fn fr_t02_ac04_reset_running_focus_discards_without_record() {
    // "25분 세션을 13분만 진행하고 Reset하면 0회, 0분"
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(13));
    h.act(Action::Reset);
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::Focus, Status::Ready, mins(25)));
    assert!(h.t.state.session_id.is_none());
    h.wait(HOUR);
    h.tick();
    assert!(h.records().is_empty());
    assert_eq!(h.cycle(), 0);
}

#[test]
fn fr_t02_reset_paused_focus_discards_without_record() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(24));
    h.act(Action::Pause);
    h.act(Action::Reset);
    h.act(Action::Start);
    h.wait(mins(1));
    h.tick();
    assert!(h.records().is_empty(), "새 세션은 처음부터 다시 25분");
    assert_eq!(h.rem(), mins(24));
}

#[test]
fn fr_t02_mode_switch_discards_running_session() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(20));
    h.act(Action::SwitchMode(Mode::ShortBreak));
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::ShortBreak, Status::Ready, mins(5)));
    h.wait(HOUR);
    h.tick();
    assert!(h.records().is_empty());
}

#[test]
fn fr_t02_switch_to_same_mode_is_noop() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(3));
    assert!(h.act(Action::SwitchMode(Mode::Focus)).is_empty());
    assert_eq!(h.status(), Status::Running);
}

#[test]
fn fr_t02_completion_happens_exactly_once_per_session() {
    let mut h = H::default();
    h.act(Action::Start);
    let id = h.t.state.session_id.clone().unwrap();
    h.wait(mins(25));
    for _ in 0..1000 {
        h.tick();
        h.wait(7);
    }
    let r = h.records();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].session_id, id);
    let sounds = h.log.iter().filter(|e| matches!(e, Effect::Sound(_))).count();
    assert_eq!(sounds, 1, "같은 세션 완료에 알림음 한 번(FR-N01)");
}

#[test]
fn fr_t02_session_ids_are_unique_and_only_while_running_or_paused() {
    let mut h = H::default();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5 {
        h.act(Action::SwitchMode(Mode::Focus));
        h.act(Action::Start);
        assert!(seen.insert(h.t.state.session_id.clone().unwrap()));
        h.act(Action::Pause);
        assert!(h.t.state.session_id.is_some());
        h.act(Action::Reset);
        assert!(h.t.state.session_id.is_none());
    }
}

// ---------- P-01 완료는 사건 ----------

#[test]
fn p01_completion_is_an_event_next_mode_is_ready() {
    let mut h = H::default();
    h.act(Action::Start);
    let e = h.run_to_end();
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready));
    assert_eq!(h.t.state.last_completed, Some(Mode::Focus), "화면 문구: 집중 완료 · 짧은 휴식 준비");
    assert!(has(&e, |x| matches!(x, Effect::Completed { finished: Mode::Focus, next: Mode::ShortBreak, auto_started: false, .. })));
    assert!(has(&e, |x| *x == Effect::SaveState));
    // 효과 순서: 기록 → 저장 → 소리 (소리는 저장 뒤)
    let pos = |p: &dyn Fn(&Effect) -> bool| e.iter().position(p).unwrap();
    assert!(pos(&|x| matches!(x, Effect::RecordFocus(_))) < pos(&|x| matches!(x, Effect::Sound(_))));
    assert!(pos(&|x| *x == Effect::SaveState) < pos(&|x| matches!(x, Effect::Sound(_))));
    h.act(Action::Start);
    assert_eq!(h.t.state.last_completed, None, "다음 동작에서 문구를 지운다");
}

// ---------- FR-T03 완료와 휴식 순환 ----------

#[test]
fn fr_t03_focus_sound_and_break_sound_are_distinct_and_breaks_make_no_record() {
    let mut h = H::default();
    let e1 = h.complete(Mode::Focus);
    assert!(has(&e1, |x| *x == Effect::Sound(SoundCue::FocusDone)));
    let e2 = h.complete(Mode::ShortBreak);
    assert!(has(&e2, |x| *x == Effect::Sound(SoundCue::BreakDone)));
    assert!(records_in(&e2).is_empty(), "휴식은 집중 기록에 넣지 않는다");
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Ready));
}

#[test]
fn fr_t03_ac07_four_focus_completions_lead_to_long_break_ready_not_running() {
    let mut h = H::default();
    for i in 0..4 {
        h.complete(Mode::Focus);
        if i < 3 {
            h.complete(Mode::ShortBreak);
        }
    }
    assert_eq!((h.mode(), h.status(), h.cycle()), (Mode::LongBreak, Status::Ready, 4));
    assert_eq!(h.rem(), mins(15));
}

#[test]
fn fr_t03_ac08_auto_start_breaks_only() {
    let mut h = H::new(settings(25, 5, 15, 4, true, false));
    let e = h.complete(Mode::Focus);
    assert!(has(&e, |x| matches!(x, Effect::Completed { auto_started: true, .. })));
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Running));
    h.run_to_end();
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Ready), "집중 자동 시작은 OFF");
}

#[test]
fn fr_t03_ac08_auto_start_focus_only() {
    let mut h = H::new(settings(25, 5, 15, 4, false, true));
    h.complete(Mode::Focus);
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready), "휴식 자동 시작은 OFF");
    h.complete(Mode::ShortBreak);
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Running));
}

#[test]
fn fr_t03_auto_start_long_break_uses_break_setting() {
    let mut h = H::new(settings(25, 5, 15, 1, true, false));
    h.complete(Mode::Focus);
    assert_eq!((h.mode(), h.status()), (Mode::LongBreak, Status::Running));
}

// ---------- FR-T04 정확한 시간 계측, AC-12 ----------

#[test]
fn fr_t04_remaining_does_not_depend_on_tick_count() {
    // 10ms마다 깨어나는 경우와 한 번도 깨어나지 않는 경우가 같은 순간에 같은 기록을 남긴다.
    let mut a = H::default();
    let mut b = H::default();
    a.act(Action::Start);
    b.act(Action::Start);
    for _ in 0..(mins(25) / 10) {
        a.wait(10);
        a.tick();
    }
    b.wait(mins(25) + 3_456); // UI가 3.456초 늦게 깨어남
    b.tick();
    a.wait(3_456);
    a.tick();
    let (ra, rb) = (a.records(), b.records());
    assert_eq!(ra.len(), 1);
    assert_eq!(rb.len(), 1);
    assert_eq!(ra[0].completed_at_wall_ms, rb[0].completed_at_wall_ms, "완료 시각은 실제로 끝난 순간");
    assert_eq!(rb[0].completed_at_wall_ms, WALL0 + mins(25));
}

#[test]
fn ac12_late_wakeup_with_auto_start_does_not_accumulate_drift() {
    // 25분 집중 → 5분 휴식 → 집중(자동). 31분 동안 한 번도 깨어나지 않았다가 깨어난다.
    let mut h = H::new(settings(25, 5, 15, 4, true, true));
    h.act(Action::Start);
    h.wait(mins(31));
    let e = h.tick();
    let done: Vec<_> = e.iter().filter(|x| matches!(x, Effect::Completed { .. })).collect();
    assert_eq!(done.len(), 2, "집중 완료와 휴식 완료를 한 번씩");
    assert_eq!(records_in(&e).len(), 1);
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Running));
    assert_eq!(h.rem(), mins(24), "새 집중은 30분 시점에 시작한 것으로 계산(오차 누적 없음)");
    for _ in 0..100 {
        h.tick();
    }
    assert_eq!(h.records().len(), 1, "늦은 tick을 여러 번 보내도 중복 없음");
}

#[test]
fn fr_t04_wall_clock_change_does_not_affect_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.shift_wall(-24 * HOUR);
    h.tick();
    assert_eq!(h.rem(), mins(24));
    h.shift_wall(48 * HOUR);
    let e = h.tick();
    assert_eq!(h.rem(), mins(24));
    assert_eq!(h.status(), Status::Running, "시스템 시각 변경을 절전으로 오인하지 않는다");
    assert!(!has(&e, |x| matches!(x, Effect::SleepDetected { .. })));
}

#[test]
fn fr_t04_monotonic_clock_going_backwards_never_increases_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(2));
    h.tick(); // 2분 시점을 관찰
    let before = h.rem();
    h.now.mono_ms -= mins(10); // 실제 시계에서는 있을 수 없지만 방어
    assert_eq!(h.rem(), before);
    h.tick();
    assert_eq!(h.rem(), before);
    h.act(Action::Pause);
    assert_eq!(h.rem(), before, "일시정지해도 늘지 않는다");
}

// ---------- D-04 / 01 문서 2.2 절전·종료·비정상 종료 ----------

#[test]
fn d04_sleep_time_is_not_counted_and_safety_net_pauses() {
    // 1분 진행 → 통지 없이 2시간 절전 → 30초 진행 뒤 깨어남
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.tick();
    h.sleep(2 * HOUR);
    h.wait(30_000);
    let e = h.tick();
    assert!(has(&e, |x| matches!(x, Effect::SleepDetected { slept_ms } if *slept_ms == 2 * HOUR)));
    assert_eq!(h.status(), Status::Paused, "복귀 후 일시정지(D-04)");
    assert_eq!(h.rem(), mins(25) - mins(1) - 30_000, "절전 시간은 빼고 깨어 있던 1분 30초만 줄었다");
    assert!(h.records().is_empty());
}

#[test]
fn d04_sleep_longer_than_session_does_not_complete_it() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(20));
    h.sleep(8 * HOUR);
    h.tick();
    assert!(h.records().is_empty(), "절전 중에 세션이 끝나 버리지 않는다");
    assert_eq!(h.rem(), mins(5));
}

#[test]
fn d04_short_sleep_under_gap_keeps_running_but_still_excluded() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.sleep(20_000);
    h.tick();
    assert_eq!(h.status(), Status::Running);
    assert_eq!(h.rem(), mins(24));
}

#[test]
fn d04_suspend_notice_pauses_and_resume_notice_keeps_paused() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(3));
    let e = h.act(Action::SystemSuspend);
    assert!(has(&e, |x| *x == Effect::SaveState));
    assert_eq!(h.status(), Status::Paused);
    h.sleep(HOUR);
    assert!(h.act(Action::SystemResume).is_empty());
    h.wait(mins(1));
    h.tick();
    assert_eq!((h.status(), h.rem()), (Status::Paused, mins(22)), "자동 재개 없음");
}

#[test]
fn d04_duplicate_suspend_notices_are_harmless() {
    // 절전 통지는 두 경로(전원 콜백, 창 메시지)로 올 수 있다.
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.act(Action::SystemSuspend);
    h.act(Action::SystemSuspend);
    assert_eq!((h.status(), h.rem()), (Status::Paused, mins(24)));
}

#[test]
fn d04_suspend_while_ready_or_paused_changes_nothing_but_saves() {
    let mut h = H::default();
    let before = h.t.state.clone();
    let e = h.act(Action::SystemSuspend);
    assert_eq!(e, vec![Effect::SaveState]);
    assert_eq!(h.t.state, before);
}

#[test]
fn fr_p02_ac10_explicit_quit_pauses_and_saves_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(7));
    let e = h.act(Action::Shutdown);
    assert!(has(&e, |x| *x == Effect::SaveState));
    assert_eq!((h.status(), h.rem()), (Status::Paused, mins(18)));
    // 저장된 모습을 다시 읽으면 같은 일시정지 세션
    let saved = h.t.state.checkpoint_view(h.now);
    let (r, was_running) = TimerState::restore(saved, &h.t.settings);
    assert!(!was_running);
    assert_eq!((r.status, r.remaining_ms), (Status::Paused, mins(18)));
}

#[test]
fn d04_crash_restores_running_checkpoint_as_paused() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(10));
    let checkpoint = h.t.state.checkpoint_view(h.now);
    assert_eq!(checkpoint.status, Status::Running, "checkpoint는 Running 그대로 저장");
    h.wait(20_000); // 마지막 checkpoint 뒤 20초 진행 후 비정상 종료
    let (r, was_running) = TimerState::restore(checkpoint, &h.t.settings);
    assert!(was_running);
    assert_eq!((r.status, r.remaining_ms), (Status::Paused, mins(15)), "확인되지 않은 20초는 인정하지 않는다");
    assert!(r.run.is_none());
    assert!(r.session_id.is_some(), "같은 세션으로 이어 간다");
}

#[test]
fn restore_ready_follows_current_settings() {
    let s = Settings::default();
    let saved = TimerState::initial(&s);
    let mut changed = s.clone();
    changed.focus_ms = mins(50);
    let (r, _) = TimerState::restore(saved, &changed);
    assert_eq!((r.status, r.target_ms, r.remaining_ms), (Status::Ready, mins(50), mins(50)));
}

#[test]
fn restore_sanitizes_broken_values() {
    let s = Settings::default();
    let mut bad = TimerState::initial(&s);
    bad.status = Status::Paused;
    bad.session_id = Some("x".into());
    bad.remaining_ms = mins(99);
    let (r, _) = TimerState::restore(bad.clone(), &s);
    assert_eq!(r.remaining_ms, mins(25), "남은 시간은 세션 길이를 넘지 않는다");
    bad.remaining_ms = -5;
    assert_eq!(TimerState::restore(bad.clone(), &s).0.remaining_ms, 0);
    bad.session_id = None; // 세션 ID 없는 진행 상태는 Ready로
    assert_eq!(TimerState::restore(bad, &s).0.status, Status::Ready);
}

// ---------- P-03 / 01 문서 1.7 진행 중 세션을 잃는 조작 ----------

#[test]
fn p03_confirmation_only_when_discarding_running_or_paused_focus() {
    let mut h = H::default();
    let reset = Action::Reset;
    let to_short = Action::SwitchMode(Mode::ShortBreak);
    let to_focus = Action::SwitchMode(Mode::Focus);
    assert!(!h.t.needs_confirmation(&reset), "Ready는 확인 없음");
    assert!(!h.t.needs_confirmation(&to_short));
    h.act(Action::Start);
    assert!(h.t.needs_confirmation(&reset));
    assert!(h.t.needs_confirmation(&to_short));
    assert!(!h.t.needs_confirmation(&to_focus), "같은 모드는 아무 일도 없다");
    assert!(!h.t.needs_confirmation(&Action::Pause));
    h.act(Action::Pause);
    assert!(h.t.needs_confirmation(&reset));
    h.act(Action::SwitchMode(Mode::ShortBreak));
    h.act(Action::Start);
    assert!(!h.t.needs_confirmation(&reset), "휴식은 확인 없이(기록이 없다)");
    assert!(!h.t.needs_confirmation(&to_focus));
}

// ---------- P-05 / 01 문서 2.3 설정 변경 ----------

#[test]
fn p05_settings_change_does_not_touch_running_or_paused_session() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(5));
    let mut s = Settings { focus_ms: mins(50), ..Settings::default() };
    h.act(Action::UpdateSettings(s.clone()));
    assert_eq!((h.rem(), h.t.state.target_ms), (mins(20), mins(25)));
    h.act(Action::Pause);
    s.focus_ms = mins(10);
    h.act(Action::UpdateSettings(s));
    assert_eq!(h.rem(), mins(20));
    h.act(Action::Resume);
    let e = h.run_to_end();
    assert_eq!(records_in(&e)[0].duration_ms, mins(25));
    h.act(Action::SwitchMode(Mode::Focus));
    assert_eq!(h.rem(), mins(10), "다음 세션부터 새 값");
}

#[test]
fn p05_settings_validation_rejects_out_of_range_and_keeps_state() {
    let mut h = H::default();
    let before = h.t.clone();
    let cases: Vec<(Settings, Rejected)> = vec![
        (Settings { focus_ms: 0, ..Settings::default() }, Rejected::InvalidSettings(SettingsError::Length(Mode::Focus, 0))),
        (
            Settings { short_break_ms: mins(181), ..Settings::default() },
            Rejected::InvalidSettings(SettingsError::Length(Mode::ShortBreak, mins(181))),
        ),
        (
            Settings { long_break_ms: 90_000, ..Settings::default() },
            Rejected::InvalidSettings(SettingsError::Length(Mode::LongBreak, 90_000)),
        ),
        (Settings { long_break_interval: 0, ..Settings::default() }, Rejected::InvalidSettings(SettingsError::Interval(0))),
        (Settings { long_break_interval: 13, ..Settings::default() }, Rejected::InvalidSettings(SettingsError::Interval(13))),
    ];
    for (s, want) in cases {
        assert_eq!(h.try_act(Action::UpdateSettings(s)), Err(want));
        assert_eq!(h.t, before, "거절되면 아무것도 바뀌지 않는다");
    }
    let edge = Settings { focus_ms: mins(1), short_break_ms: mins(180), long_break_interval: 12, ..Settings::default() };
    assert!(h.try_act(Action::UpdateSettings(edge)).is_ok(), "경계값 1분, 180분, 12회는 허용");
}

// ---------- D-06 / P-07 이번 세션 길이 ----------

#[test]
fn d06_session_length_only_in_ready_and_default_unchanged() {
    let mut h = H::default();
    h.act(Action::SetSessionLength(mins(5)));
    assert_eq!(h.rem(), mins(5));
    assert_eq!(h.t.settings.focus_ms, mins(25), "저장된 기본값은 그대로");
    h.act(Action::Start);
    assert_eq!(h.try_act(Action::SetSessionLength(mins(10))), Err(Rejected::NotReady));
    h.wait(mins(2));
    h.act(Action::Reset);
    assert_eq!(h.rem(), mins(5), "Reset은 임시 길이를 유지(P-07)");
    h.act(Action::Start);
    let e = h.run_to_end();
    assert_eq!(records_in(&e)[0].duration_ms, mins(5), "기록 길이는 그 세션의 길이");
    h.complete(Mode::ShortBreak);
    assert_eq!(h.rem(), mins(25), "완료 뒤 기본값으로 돌아감");
}

#[test]
fn d06_mode_switch_clears_session_length() {
    let mut h = H::default();
    h.act(Action::SetSessionLength(mins(5)));
    h.act(Action::SwitchMode(Mode::ShortBreak));
    h.act(Action::SwitchMode(Mode::Focus));
    assert_eq!(h.rem(), mins(25));
}

#[test]
fn d06_session_length_validation() {
    let mut h = H::default();
    for bad in [0, -60_000, 30_000, mins(181)] {
        assert_eq!(h.try_act(Action::SetSessionLength(bad)), Err(Rejected::InvalidLength(bad)));
    }
    h.act(Action::SetSessionLength(mins(25)));
    assert_eq!(h.t.state.override_ms, None, "기본값과 같으면 임시 길이 없음");
    let s = Settings { focus_ms: mins(30), ..Settings::default() };
    h.act(Action::SetSessionLength(mins(7)));
    h.act(Action::UpdateSettings(s));
    assert_eq!(h.rem(), mins(7), "임시 길이가 있으면 설정 변경이 덮어쓰지 않는다");
}

#[test]
fn d06_works_for_break_modes_too() {
    let mut h = H::default();
    h.act(Action::SwitchMode(Mode::ShortBreak));
    h.act(Action::SetSessionLength(mins(2)));
    h.act(Action::Start);
    h.run_to_end();
    assert_eq!((h.mode(), h.rem()), (Mode::Focus, mins(25)));
}

// ---------- D-02 진행 중 할 일 변경 ----------

#[test]
fn d02_record_goes_to_task_selected_at_completion() {
    let mut h = H::default();
    h.act(Action::Start); // 할 일 없이 시작
    h.wait(mins(5));
    h.act(Action::SelectTask(Some(7)));
    h.wait(mins(5));
    h.act(Action::SelectTask(Some(8))); // 도중에 바꿈
    let e = h.run_to_end();
    let r = records_in(&e);
    assert_eq!(r.len(), 1, "통째로 한 곳에만");
    assert_eq!(r[0].task_id, Some(8));
}

#[test]
fn d02_deselect_mid_session_records_unassigned() {
    let mut h = H::default();
    h.act(Action::SelectTask(Some(3)));
    h.act(Action::Start);
    h.act(Action::SelectTask(None));
    assert_eq!(records_in(&h.run_to_end())[0].task_id, None);
}

#[test]
fn d02_rule4_task_completed_or_deleted_mid_session_unassigns() {
    let mut h = H::default();
    h.act(Action::SelectTask(Some(3)));
    h.act(Action::Start);
    h.act(Action::TaskUnavailable(99)); // 다른 할 일은 영향 없음
    assert_eq!(h.t.state.selected_task, Some(3));
    h.act(Action::TaskUnavailable(3));
    assert_eq!(h.t.state.selected_task, None);
    assert_eq!(records_in(&h.run_to_end())[0].task_id, None);
}

#[test]
fn d02_selection_persists_across_sessions() {
    let mut h = H::default();
    h.act(Action::SelectTask(Some(4)));
    h.complete(Mode::Focus);
    h.complete(Mode::ShortBreak);
    let e = h.complete(Mode::Focus);
    assert_eq!(records_in(&e)[0].task_id, Some(4));
}

// ---------- 동작보다 완료가 먼저 ----------

#[test]
fn action_after_unnoticed_end_processes_completion_first() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(26)); // 끝났는데 아직 tick이 오지 않음
    let e = h.act(Action::Pause);
    assert_eq!(records_in(&e).len(), 1, "완료를 먼저 처리");
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready), "Pause는 Ready에 적용되어 아무 일 없음");
}

#[test]
fn rejected_action_does_not_lose_pending_completion() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(30));
    // 이미 끝났지만 거절되는 동작: 상태는 그대로 두고, 다음 tick에서 완료를 처리한다.
    let r = h.try_act(Action::SetSessionLength(0));
    assert!(r.is_err());
    assert_eq!(h.status(), Status::Running);
    assert_eq!(records_in(&h.tick()).len(), 1);
}

#[test]
fn reset_cycle_effect_reports_manual_reason() {
    let mut h = H::default();
    h.complete(Mode::Focus);
    let e = h.act(Action::ResetCycle);
    assert!(has(&e, |x| *x == Effect::CycleReset(CycleReset::Manual)));
    assert_eq!(h.cycle(), 0);
}

// ---------- `:timer`(P-07, 01 문서 2.5절, 6단계) ----------

#[test]
fn next_focus_length_in_ready_focus_changes_this_session_once() {
    let mut h = H::new(Settings::default());
    h.act(Action::SetNextFocusLength(Some(mins(5))));
    assert_eq!((h.rem(), h.t.state.next_focus_ms), (mins(5), None));
    assert_eq!(h.t.settings.focus_ms, mins(25), "저장된 기본값은 그대로");
    h.act(Action::Start);
    h.wait(mins(1));
    h.act(Action::Reset);
    assert_eq!(h.rem(), mins(5), "초기화는 임시 길이를 유지한다(P-07)");
    h.act(Action::Start);
    h.wait(mins(5));
    h.tick();
    assert_eq!(h.mode(), Mode::ShortBreak);
    h.act(Action::SwitchMode(Mode::Focus));
    assert_eq!(h.rem(), mins(25), "한 번 쓰면 기본값으로");
}

#[test]
fn next_focus_length_while_running_waits_for_the_next_focus() {
    let mut h = H::new(Settings::default());
    h.act(Action::Start);
    h.wait(mins(1));
    h.act(Action::SetNextFocusLength(Some(mins(10))));
    assert_eq!((h.rem(), h.status()), (mins(24), Status::Running), "진행 중인 세션은 그대로");
    h.wait(mins(24));
    let e = h.tick();
    assert!(e.iter().any(|e| matches!(e, Effect::RecordFocus(r) if r.duration_ms == mins(25))));
    assert_eq!((h.mode(), h.rem()), (Mode::ShortBreak, mins(5)), "휴식 길이에는 쓰지 않는다");
    h.act(Action::Start);
    h.wait(mins(5));
    h.tick();
    assert_eq!((h.mode(), h.rem(), h.t.state.next_focus_ms), (Mode::Focus, mins(10), None));
}

#[test]
fn next_focus_length_applies_to_auto_started_focus_and_to_reset() {
    let mut h = H::new(Settings { auto_start_focus: true, ..Settings::default() });
    h.act(Action::SwitchMode(Mode::ShortBreak));
    h.act(Action::Start);
    h.act(Action::SetNextFocusLength(Some(mins(7))));
    h.wait(mins(6)); // 휴식이 끝나고 집중이 자동으로 시작돼 1분 지남
    h.tick();
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::Focus, Status::Running, mins(6)));

    // 진행 중에 정해 두고 초기화하면, 다시 준비된 집중이 곧 "다음 집중"이다
    h.act(Action::SetNextFocusLength(Some(mins(3))));
    h.act(Action::Reset);
    assert_eq!((h.status(), h.rem()), (Status::Ready, mins(3)));
}

#[test]
fn next_focus_length_validation_and_clear() {
    let mut h = H::new(Settings::default());
    h.act(Action::Start);
    for bad in [0, mins(181), 90_500] {
        assert_eq!(h.try_act(Action::SetNextFocusLength(Some(bad))), Err(Rejected::InvalidLength(bad)));
    }
    h.act(Action::SetNextFocusLength(Some(mins(10))));
    h.act(Action::SetNextFocusLength(None));
    assert_eq!(h.t.state.next_focus_ms, None);
    h.act(Action::SetNextFocusLength(Some(mins(25))));
    assert_eq!(h.t.state.next_focus_ms, None, "기본값과 같으면 정해 둘 것이 없다");
}
