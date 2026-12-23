//! State machine: a unit test for each rule in docs/behavior.md. Where a test name starts with a label such as
//! `d04_`, `p05_` or `c6_`, it is the decision or cycle rule the test checks.
//! The clock is virtual, so even a 25-minute session ends instantly.

mod common;
use common::*;
use takt_core::timer::CycleReset;
use takt_core::{Action, Effect, Mode, Rejected, Settings, SettingsError, SoundCue, Status, TimerState};

// ---------- Defaults and the first session ----------

#[test]
fn defaults_25_5_15_interval_4_auto_off() {
    let s = Settings::default();
    assert_eq!((s.focus_ms, s.short_break_ms, s.long_break_ms), (mins(25), mins(5), mins(15)));
    assert_eq!(s.long_break_interval, 4);
    assert!(!s.auto_start_breaks && !s.auto_start_focus);
    assert_eq!(s.validate(), Ok(()));
}

#[test]
fn start_without_task_runs_25min_focus() {
    let mut h = H::default();
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::Focus, Status::Ready, mins(25)));
    assert!(h.t.state.session_id.is_none(), "Ready has no session ID");
    h.act(Action::Start);
    assert_eq!(h.status(), Status::Running);
    assert!(h.t.state.selected_task.is_none());
    h.wait(1000);
    assert_eq!(h.rem(), mins(25) - 1000);
}

#[test]
fn focus_set_to_5min_new_session_is_5min() {
    let mut h = H::default();
    let s = Settings { focus_ms: mins(5), ..Settings::default() };
    h.act(Action::UpdateSettings(s));
    assert_eq!(h.rem(), mins(5), "applied immediately in Ready (docs/behavior.md)");
    h.act(Action::Start);
    h.wait(mins(5));
    let e = h.tick();
    assert_eq!(records_in(&e)[0].duration_ms, mins(5));
}

// ---------- State machine ----------

#[test]
fn pause_freezes_and_resume_continues_from_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(10));
    h.act(Action::Pause);
    assert_eq!(h.status(), Status::Paused);
    let frozen = h.rem();
    assert_eq!(frozen, mins(15));
    h.wait(HOUR);
    h.tick();
    assert_eq!(h.rem(), frozen, "does not decrease while paused");
    h.act(Action::Resume);
    h.wait(mins(5));
    assert_eq!(h.rem(), mins(10), "resumes from the remaining time");
}

#[test]
fn toggle_cycles_ready_running_paused() {
    let mut h = H::default();
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Running);
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Paused);
    h.act(Action::Toggle);
    assert_eq!(h.status(), Status::Running);
}

#[test]
fn start_while_running_and_pause_while_ready_are_noops() {
    let mut h = H::default();
    assert!(h.act(Action::Pause).is_empty());
    assert!(h.act(Action::Resume).is_empty());
    h.act(Action::Start);
    let id = h.t.state.session_id.clone();
    h.wait(1000);
    assert!(h.act(Action::Start).is_empty());
    assert_eq!(h.t.state.session_id, id, "the same session is kept");
}

#[test]
fn pauses_then_complete_records_full_target_length() {
    // "A 25-minute session that is paused and then finished counts as 1 session, 25 minutes. Paused time is not included."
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
fn reset_running_focus_discards_without_record() {
    // "A 25-minute session that is reset after only 13 minutes counts as 0 sessions, 0 minutes"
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
fn reset_paused_focus_discards_without_record() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(24));
    h.act(Action::Pause);
    h.act(Action::Reset);
    h.act(Action::Start);
    h.wait(mins(1));
    h.tick();
    assert!(h.records().is_empty(), "a new session is a full 25 minutes again from the start");
    assert_eq!(h.rem(), mins(24));
}

#[test]
fn mode_switch_discards_running_session() {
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
fn switch_to_same_mode_is_noop() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(3));
    assert!(h.act(Action::SwitchMode(Mode::Focus)).is_empty());
    assert_eq!(h.status(), Status::Running);
}

#[test]
fn completion_happens_exactly_once_per_session() {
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
    assert_eq!(sounds, 1, "one notification sound for the completion of one session");
}

#[test]
fn session_ids_are_unique_and_only_while_running_or_paused() {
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

// ---------- P-01 Completion is an event ----------

#[test]
fn p01_completion_is_an_event_next_mode_is_ready() {
    let mut h = H::default();
    h.act(Action::Start);
    let e = h.run_to_end();
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready));
    assert_eq!(h.t.state.last_completed, Some(Mode::Focus), "interface text: Focus done · Short break ready");
    assert!(has(&e, |x| matches!(x, Effect::Completed { finished: Mode::Focus, next: Mode::ShortBreak, auto_started: false, .. })));
    assert!(has(&e, |x| *x == Effect::SaveState));
    // Order of effects: record → save → sound (the sound comes after the save)
    let pos = |p: &dyn Fn(&Effect) -> bool| e.iter().position(p).unwrap();
    assert!(pos(&|x| matches!(x, Effect::RecordFocus(_))) < pos(&|x| matches!(x, Effect::Sound(_))));
    assert!(pos(&|x| *x == Effect::SaveState) < pos(&|x| matches!(x, Effect::Sound(_))));
    h.act(Action::Start);
    assert_eq!(h.t.state.last_completed, None, "the text is cleared on the next action");
}

// ---------- Completion and the break cycle ----------

#[test]
fn focus_sound_and_break_sound_are_distinct_and_breaks_make_no_record() {
    let mut h = H::default();
    let e1 = h.complete(Mode::Focus);
    assert!(has(&e1, |x| *x == Effect::Sound(SoundCue::FocusDone)));
    let e2 = h.complete(Mode::ShortBreak);
    assert!(has(&e2, |x| *x == Effect::Sound(SoundCue::BreakDone)));
    assert!(records_in(&e2).is_empty(), "breaks are not added to the focus records");
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Ready));
}

#[test]
fn four_focus_completions_lead_to_long_break_ready_not_running() {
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
fn auto_start_breaks_only() {
    let mut h = H::new(settings(25, 5, 15, 4, true, false));
    let e = h.complete(Mode::Focus);
    assert!(has(&e, |x| matches!(x, Effect::Completed { auto_started: true, .. })));
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Running));
    h.run_to_end();
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Ready), "auto-start of focus is off");
}

#[test]
fn auto_start_focus_only() {
    let mut h = H::new(settings(25, 5, 15, 4, false, true));
    h.complete(Mode::Focus);
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready), "auto-start of breaks is off");
    h.complete(Mode::ShortBreak);
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Running));
}

#[test]
fn auto_start_long_break_uses_break_setting() {
    let mut h = H::new(settings(25, 5, 15, 1, true, false));
    h.complete(Mode::Focus);
    assert_eq!((h.mode(), h.status()), (Mode::LongBreak, Status::Running));
}

// ---------- Accurate timekeeping ----------

#[test]
fn remaining_does_not_depend_on_tick_count() {
    // Waking every 10 ms and never waking at all leave the same record at the same moment.
    let mut a = H::default();
    let mut b = H::default();
    a.act(Action::Start);
    b.act(Action::Start);
    for _ in 0..(mins(25) / 10) {
        a.wait(10);
        a.tick();
    }
    b.wait(mins(25) + 3_456); // the UI wakes 3.456 seconds late
    b.tick();
    a.wait(3_456);
    a.tick();
    let (ra, rb) = (a.records(), b.records());
    assert_eq!(ra.len(), 1);
    assert_eq!(rb.len(), 1);
    assert_eq!(ra[0].completed_at_wall_ms, rb[0].completed_at_wall_ms, "the completion time is the moment the session really ended");
    assert_eq!(rb[0].completed_at_wall_ms, WALL0 + mins(25));
}

#[test]
fn late_wakeup_with_auto_start_does_not_accumulate_drift() {
    // 25-minute focus → 5-minute break → focus (automatic). The timer wakes after not waking once for 31 minutes.
    let mut h = H::new(settings(25, 5, 15, 4, true, true));
    h.act(Action::Start);
    h.wait(mins(31));
    let e = h.tick();
    let done: Vec<_> = e.iter().filter(|x| matches!(x, Effect::Completed { .. })).collect();
    assert_eq!(done.len(), 2, "one focus completion and one break completion");
    assert_eq!(records_in(&e).len(), 1);
    assert_eq!((h.mode(), h.status()), (Mode::Focus, Status::Running));
    assert_eq!(h.rem(), mins(24), "the new focus session counts as started at the 30-minute mark (no accumulated error)");
    for _ in 0..100 {
        h.tick();
    }
    assert_eq!(h.records().len(), 1, "no duplicates however many late ticks are sent");
}

#[test]
fn wall_clock_change_does_not_affect_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.shift_wall(-24 * HOUR);
    h.tick();
    assert_eq!(h.rem(), mins(24));
    h.shift_wall(48 * HOUR);
    let e = h.tick();
    assert_eq!(h.rem(), mins(24));
    assert_eq!(h.status(), Status::Running, "a change of the system time is not mistaken for sleep");
    assert!(!has(&e, |x| matches!(x, Effect::SleepDetected { .. })));
}

#[test]
fn monotonic_clock_going_backwards_never_increases_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(2));
    h.tick(); // observe the 2-minute mark
    let before = h.rem();
    h.now.mono_ms -= mins(10); // impossible with the real clock, but guard against it
    assert_eq!(h.rem(), before);
    h.tick();
    assert_eq!(h.rem(), before);
    h.act(Action::Pause);
    assert_eq!(h.rem(), before, "does not grow on a pause either");
}

// ---------- D-04 / docs/behavior.md: sleep, shutdown, abnormal exit ----------

#[test]
fn d04_sleep_time_is_not_counted_and_safety_net_pauses() {
    // 1 minute running → 2 hours of sleep without a notification → wakes after 30 more seconds of running
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(1));
    h.tick();
    h.sleep(2 * HOUR);
    h.wait(30_000);
    let e = h.tick();
    assert!(has(&e, |x| matches!(x, Effect::SleepDetected { slept_ms } if *slept_ms == 2 * HOUR)));
    assert_eq!(h.status(), Status::Paused, "paused after waking (D-04)");
    assert_eq!(h.rem(), mins(25) - mins(1) - 30_000, "the sleep is excluded; only the 1 minute 30 seconds awake were subtracted");
    assert!(h.records().is_empty());
}

#[test]
fn d04_sleep_longer_than_session_does_not_complete_it() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(20));
    h.sleep(8 * HOUR);
    h.tick();
    assert!(h.records().is_empty(), "the session does not end during sleep");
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
    assert_eq!((h.status(), h.rem()), (Status::Paused, mins(22)), "no automatic resume");
}

#[test]
fn d04_duplicate_suspend_notices_are_harmless() {
    // A sleep notification can arrive by two paths (the power callback and the window message).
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
fn explicit_quit_pauses_and_saves_remaining() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(7));
    let e = h.act(Action::Shutdown);
    assert!(has(&e, |x| *x == Effect::SaveState));
    assert_eq!((h.status(), h.rem()), (Status::Paused, mins(18)));
    // Reading the saved form back gives the same paused session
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
    assert_eq!(checkpoint.status, Status::Running, "a checkpoint is saved as Running");
    h.wait(20_000); // runs 20 seconds past the last checkpoint, then exits abnormally
    let (r, was_running) = TimerState::restore(checkpoint, &h.t.settings);
    assert!(was_running);
    assert_eq!((r.status, r.remaining_ms), (Status::Paused, mins(15)), "the 20 unconfirmed seconds are not credited");
    assert!(r.run.is_none());
    assert!(r.session_id.is_some(), "continues as the same session");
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
    assert_eq!(r.remaining_ms, mins(25), "the remaining time does not exceed the session length");
    bad.remaining_ms = -5;
    assert_eq!(TimerState::restore(bad.clone(), &s).0.remaining_ms, 0);
    bad.session_id = None; // an in-progress state without a session ID becomes Ready
    assert_eq!(TimerState::restore(bad, &s).0.status, Status::Ready);
}

// ---------- P-03 / docs/behavior.md: actions that lose the session in progress ----------

#[test]
fn p03_confirmation_only_when_discarding_running_or_paused_focus() {
    let mut h = H::default();
    let reset = Action::Reset;
    let to_short = Action::SwitchMode(Mode::ShortBreak);
    let to_focus = Action::SwitchMode(Mode::Focus);
    assert!(!h.t.needs_confirmation(&reset), "no confirmation in Ready");
    assert!(!h.t.needs_confirmation(&to_short));
    h.act(Action::Start);
    assert!(h.t.needs_confirmation(&reset));
    assert!(h.t.needs_confirmation(&to_short));
    assert!(!h.t.needs_confirmation(&to_focus), "nothing happens for the same mode");
    assert!(!h.t.needs_confirmation(&Action::Pause));
    h.act(Action::Pause);
    assert!(h.t.needs_confirmation(&reset));
    h.act(Action::SwitchMode(Mode::ShortBreak));
    h.act(Action::Start);
    assert!(!h.t.needs_confirmation(&reset), "breaks need no confirmation (there is no record)");
    assert!(!h.t.needs_confirmation(&to_focus));
}

// ---------- P-05 / docs/behavior.md: settings changes ----------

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
    assert_eq!(h.rem(), mins(10), "the new value applies from the next session");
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
        assert_eq!(h.t, before, "nothing changes when rejected");
    }
    let edge = Settings { focus_ms: mins(1), short_break_ms: mins(180), long_break_interval: 12, ..Settings::default() };
    assert!(h.try_act(Action::UpdateSettings(edge)).is_ok(), "the boundary values 1 minute, 180 minutes and 12 are allowed");
}

// ---------- D-06 / P-07 Length for this session only ----------

#[test]
fn d06_session_length_only_in_ready_and_default_unchanged() {
    let mut h = H::default();
    h.act(Action::SetSessionLength(mins(5)));
    assert_eq!(h.rem(), mins(5));
    assert_eq!(h.t.settings.focus_ms, mins(25), "the saved default is unchanged");
    h.act(Action::Start);
    assert_eq!(h.try_act(Action::SetSessionLength(mins(10))), Err(Rejected::NotReady));
    h.wait(mins(2));
    h.act(Action::Reset);
    assert_eq!(h.rem(), mins(5), "Reset keeps the temporary length (P-07)");
    h.act(Action::Start);
    let e = h.run_to_end();
    assert_eq!(records_in(&e)[0].duration_ms, mins(5), "the recorded length is the length of that session");
    h.complete(Mode::ShortBreak);
    assert_eq!(h.rem(), mins(25), "back to the default after completion");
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
    assert_eq!(h.t.state.override_ms, None, "no temporary length when it equals the default");
    let s = Settings { focus_ms: mins(30), ..Settings::default() };
    h.act(Action::SetSessionLength(mins(7)));
    h.act(Action::UpdateSettings(s));
    assert_eq!(h.rem(), mins(7), "a settings change does not overwrite a temporary length");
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

// ---------- D-02 Changing the task during a session ----------

#[test]
fn d02_record_goes_to_task_selected_at_completion() {
    let mut h = H::default();
    h.act(Action::Start); // start without a task
    h.wait(mins(5));
    h.act(Action::SelectTask(Some(7)));
    h.wait(mins(5));
    h.act(Action::SelectTask(Some(8))); // changed midway
    let e = h.run_to_end();
    let r = records_in(&e);
    assert_eq!(r.len(), 1, "the whole session goes to one task only");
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
    h.act(Action::TaskUnavailable(99)); // other tasks are not affected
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

// ---------- Completion comes before the action ----------

#[test]
fn action_after_unnoticed_end_processes_completion_first() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(26)); // it has ended but no tick has arrived yet
    let e = h.act(Action::Pause);
    assert_eq!(records_in(&e).len(), 1, "the completion is handled first");
    assert_eq!((h.mode(), h.status()), (Mode::ShortBreak, Status::Ready), "Pause is applied to Ready and does nothing");
}

#[test]
fn rejected_action_does_not_lose_pending_completion() {
    let mut h = H::default();
    h.act(Action::Start);
    h.wait(mins(30));
    // An action that is rejected although the session has already ended: the state is left as it is, and the next tick
    // handles the completion.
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

// ---------- `:timer` (P-07, docs/behavior.md) ----------

#[test]
fn next_focus_length_in_ready_focus_changes_this_session_once() {
    let mut h = H::new(Settings::default());
    h.act(Action::SetNextFocusLength(Some(mins(5))));
    assert_eq!((h.rem(), h.t.state.next_focus_ms), (mins(5), None));
    assert_eq!(h.t.settings.focus_ms, mins(25), "the saved default is unchanged");
    h.act(Action::Start);
    h.wait(mins(1));
    h.act(Action::Reset);
    assert_eq!(h.rem(), mins(5), "a reset keeps the temporary length (P-07)");
    h.act(Action::Start);
    h.wait(mins(5));
    h.tick();
    assert_eq!(h.mode(), Mode::ShortBreak);
    h.act(Action::SwitchMode(Mode::Focus));
    assert_eq!(h.rem(), mins(25), "back to the default once it has been used");
}

#[test]
fn next_focus_length_while_running_waits_for_the_next_focus() {
    let mut h = H::new(Settings::default());
    h.act(Action::Start);
    h.wait(mins(1));
    h.act(Action::SetNextFocusLength(Some(mins(10))));
    assert_eq!((h.rem(), h.status()), (mins(24), Status::Running), "the session in progress is unchanged");
    h.wait(mins(24));
    let e = h.tick();
    assert!(e.iter().any(|e| matches!(e, Effect::RecordFocus(r) if r.duration_ms == mins(25))));
    assert_eq!((h.mode(), h.rem()), (Mode::ShortBreak, mins(5)), "it is not used for the break length");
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
    h.wait(mins(6)); // the break ends, focus starts automatically, and 1 minute passes
    h.tick();
    assert_eq!((h.mode(), h.status(), h.rem()), (Mode::Focus, Status::Running, mins(6)));

    // Set while running and then reset: the focus session that becomes ready again is the "next focus"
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
    assert_eq!(h.t.state.next_focus_ms, None, "nothing to set when it equals the default");
}
