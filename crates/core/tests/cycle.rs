//! Cycle counter C1 to C6: table-driven tests that copy the rule table in docs/behavior.md as it is.
//! C6 (assigning or unassigning afterwards, deleting a record) happens in the storage layer, so the takt-store test
//! `c6_assign_unassign_delete_do_not_touch_cycle_count` covers it.

mod common;
use common::*;
use takt_core::{Action, Mode, Settings, Status, TimerState};

#[derive(Clone, Copy, Debug)]
enum S {
    /// Start from Focus Ready and run to the end
    F,
    /// Start from ShortBreak Ready and run to the end
    Sb,
    /// Start from LongBreak Ready and run to the end
    Lb,
    Start,
    Reset,
    Switch(Mode),
    Wait(i64),
    Sleep(i64),
    Interval(u32),
    ResetCycle,
    /// Save → normal restart
    Restart,
    /// Checkpoint while Running, then an abnormal exit → restart
    Crash,
    Suspend,
    Resume,
}

struct Row {
    id: &'static str,
    rule: &'static str,
    steps: &'static [S],
    cycle: u32,
    mode: Mode,
    status: Status,
}

use Mode::{Focus, LongBreak, ShortBreak};
use Status::{Paused, Ready, Running};
use S::*;

const H2: i64 = 2 * 60 * 60 * 1000;
const FOUR: [S; 7] = [F, Sb, F, Sb, F, Sb, F];

macro_rules! four_then {
    ($($s:expr),*) => { &[F, Sb, F, Sb, F, Sb, F, $($s),*] };
}

const ROWS: &[Row] = &[
    // C1
    Row { id: "C1-1", rule: "+1 only when a focus session finishes normally", steps: &[F], cycle: 1, mode: ShortBreak, status: Ready },
    Row { id: "C1-2", rule: "Reset mid-session adds nothing", steps: &[Start, Wait(600_000), Reset], cycle: 0, mode: Focus, status: Ready },
    Row { id: "C1-3", rule: "finishing a break adds nothing", steps: &[F, Sb], cycle: 1, mode: Focus, status: Ready },
    Row {
        id: "C1-4",
        rule: "still 1 when finished after a pause and a resume",
        steps: &[Start, Wait(60_000), S::Suspend, Start, Wait(1_440_000)],
        cycle: 1,
        mode: ShortBreak,
        status: Ready,
    },
    // C2
    Row { id: "C2-1", rule: "short break while below the interval", steps: &[F, Sb, F, Sb, F], cycle: 3, mode: ShortBreak, status: Ready },
    Row { id: "C2-2", rule: "long break when cycle ≥ interval", steps: &FOUR, cycle: 4, mode: LongBreak, status: Ready },
    Row { id: "C2-3", rule: "interval 1: a long break every time", steps: &[Interval(1), F], cycle: 1, mode: LongBreak, status: Ready },
    // C3
    Row { id: "C3-a1", rule: "0 when a long break (auto-selected) finishes", steps: four_then!(Lb), cycle: 0, mode: Focus, status: Ready },
    Row { id: "C3-a2", rule: "also 0 for a manual long break", steps: &[F, Switch(LongBreak), Lb], cycle: 0, mode: Focus, status: Ready },
    Row {
        id: "C3-b",
        rule: "0 when a new focus session starts with the interval reached, skipping the long break",
        steps: four_then!(Switch(Focus), Start),
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row { id: "C3-c", rule: "0 on a manual reset by the user", steps: &[F, Sb, F, ResetCycle], cycle: 0, mode: ShortBreak, status: Ready },
    Row {
        id: "C3-d1",
        rule: "0 when a new focus session starts more than 2 hours after the last finished one",
        steps: &[F, Sb, Wait(H2), Start],
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d2",
        rule: "kept at exactly 2 hours (reset only when exceeded)",
        steps: &[F, Switch(Focus), Wait(H2), Start],
        cycle: 1,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d3",
        rule: "time spent asleep also counts as idle time (by the wall clock)",
        steps: &[F, Switch(Focus), Sleep(3 * H2), Start],
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d4",
        rule: "the 2-hour rule applies only when a new focus session starts (not when a break starts)",
        steps: &[F, Wait(3 * H2), Sb],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C3-d5",
        rule: "kept when a focus session paused for more than 2 hours resumes (it is not a new focus session)",
        steps: &[F, Switch(Focus), Start, S::Suspend, Wait(3 * H2), Start],
        cycle: 1,
        mode: Focus,
        status: Running,
    },
    // C4
    Row {
        id: "C4-1",
        rule: "a reset (Reset) does not change it",
        steps: &[F, Switch(Focus), Start, Wait(300_000), Reset],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C4-2",
        rule: "discarding a session (mode switch while running) does not change it",
        steps: &[F, Switch(Focus), Start, Switch(LongBreak)],
        cycle: 1,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C4-3",
        rule: "a manual mode switch does not change it",
        steps: &[F, Switch(LongBreak), Switch(ShortBreak), Switch(Focus)],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row { id: "C4-4", rule: "finishing a short break does not change it", steps: &[F, Sb, F, Sb], cycle: 2, mode: Focus, status: Ready },
    Row {
        id: "C4-5",
        rule: "skipping a short break (switching to Focus) does not change it",
        steps: &[F, Switch(Focus)],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C4-6",
        rule: "stopping a long break (Reset) does not change it",
        steps: four_then!(Start, Wait(300_000), Reset),
        cycle: 4,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C4-7",
        rule: "stopping a long break (switching to Focus) does not change it either",
        steps: four_then!(Start, Wait(300_000), Switch(Focus)),
        cycle: 4,
        mode: Focus,
        status: Ready,
    },
    Row { id: "C4-8", rule: "quit and restart do not change it", steps: &[F, Sb, F, Restart], cycle: 2, mode: ShortBreak, status: Ready },
    Row {
        id: "C4-9",
        rule: "an abnormal exit does not change it",
        steps: &[F, Switch(Focus), Start, Wait(60_000), Crash],
        cycle: 1,
        mode: Focus,
        status: Paused,
    },
    Row {
        id: "C4-10",
        rule: "sleep does not change it",
        steps: &[F, Switch(Focus), Start, S::Suspend, Sleep(3_600_000), S::Resume],
        cycle: 1,
        mode: Focus,
        status: Paused,
    },
    // C5
    Row { id: "C5-1", rule: "changing the interval keeps it", steps: &[F, Sb, F, Interval(8)], cycle: 2, mode: ShortBreak, status: Ready },
    Row {
        id: "C5-2",
        rule: "after lowering the interval, the new value applies from the next C2 decision (3 ≥ 3 → long break)",
        steps: &[F, Sb, F, Interval(3), Sb, F],
        cycle: 3,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C5-3",
        rule: "after raising the interval, the new value applies from the next C2 decision (4 < 6 → short break)",
        steps: &[F, Sb, F, Sb, F, Interval(6), Sb, F],
        cycle: 4,
        mode: ShortBreak,
        status: Ready,
    },
    Row {
        id: "C5-4",
        rule: "starting a new focus session after lowering the interval below the current value gives 0 by C3-(b)",
        steps: &[F, Sb, F, Sb, F, Interval(2), Sb, Start],
        cycle: 0,
        mode: Focus,
        status: Running,
    },
];

fn run_step(h: &mut H, s: S) {
    match s {
        F => {
            h.complete(Focus);
        }
        Sb => {
            h.complete(ShortBreak);
        }
        Lb => {
            h.complete(LongBreak);
        }
        Start => {
            h.act(Action::Start);
        }
        Reset => {
            h.act(Action::Reset);
        }
        Switch(m) => {
            h.act(Action::SwitchMode(m));
        }
        Wait(ms) => {
            h.wait(ms);
            h.tick();
        }
        Sleep(ms) => h.sleep(ms),
        Interval(n) => {
            let s = Settings { long_break_interval: n, ..h.t.settings.clone() };
            h.act(Action::UpdateSettings(s));
        }
        ResetCycle => {
            h.act(Action::ResetCycle);
        }
        Restart => {
            h.act(Action::Shutdown);
            let saved = h.t.state.checkpoint_view(h.now);
            h.t.state = TimerState::restore(saved, &h.t.settings).0;
        }
        Crash => {
            let saved = h.t.state.checkpoint_view(h.now);
            h.wait(10_000);
            h.t.state = TimerState::restore(saved, &h.t.settings).0;
        }
        S::Suspend => {
            h.act(Action::SystemSuspend);
        }
        S::Resume => {
            h.act(Action::SystemResume);
        }
    }
}

#[test]
fn cycle_counter_rule_table_c1_to_c5() {
    let mut failures = Vec::new();
    for row in ROWS {
        let mut h = H::default();
        for s in row.steps {
            run_step(&mut h, *s);
        }
        let got = (h.cycle(), h.mode(), h.status());
        let want = (row.cycle, row.mode, row.status);
        if got != want {
            failures.push(format!("{} ({}): expected {:?}, got {:?}", row.id, row.rule, want, got));
        }
    }
    assert!(failures.is_empty(), "cycle counter rule violations:\n{}", failures.join("\n"));
    // Check the rows of the table (that no rule was left out)
    for prefix in ["C1", "C2", "C3-a", "C3-b", "C3-c", "C3-d", "C4", "C5"] {
        assert!(ROWS.iter().any(|r| r.id.starts_with(prefix)), "no row for {}", prefix);
    }
}

#[test]
fn c3_reasons_are_reported() {
    use takt_core::timer::CycleReset;
    use takt_core::Effect;
    let find = |h: &H, r: CycleReset| h.log.contains(&Effect::CycleReset(r));

    let mut h = H::default();
    for s in four_then!(Lb) {
        run_step(&mut h, *s);
    }
    assert!(find(&h, CycleReset::LongBreakDone));

    let mut h = H::default();
    for s in four_then!(Switch(Focus), Start) {
        run_step(&mut h, *s);
    }
    assert!(find(&h, CycleReset::SkippedLongBreak));

    let mut h = H::default();
    for s in [F, Sb, Wait(H2 + 1), Start] {
        run_step(&mut h, s);
    }
    assert!(find(&h, CycleReset::Idle));
}

#[test]
fn c3_d_with_auto_start_after_long_short_break() {
    // The short break is set to 180 minutes with auto-start on → the focus session that starts automatically after the break
    // is also a "new focus start".
    let mut h = H::new(Settings { short_break_ms: 180 * MIN, auto_start_breaks: true, auto_start_focus: true, ..Settings::default() });
    h.act(Action::Start);
    h.wait(25 * MIN);
    h.tick(); // focus finished (cycle 1) → the break starts automatically
    assert_eq!(h.cycle(), 1);
    h.wait(180 * MIN);
    h.tick(); // break finished → focus starts automatically. 3 hours since the last finished focus session > 2 hours
    assert_eq!((h.mode(), h.status(), h.cycle()), (Focus, Running, 0));
}
