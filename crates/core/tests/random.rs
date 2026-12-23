//! Random-order test: feeds thousands of random actions and checks the invariants at every step.
//!
//! Invariants
//! 1. At most one session record per session.
//! 2. Within one session the remaining time never grows (whether Running, or across a pause, a settings change or a sleep
//!    notification). The only exception is the restore after an abnormal exit, and even then it only goes back to the last
//!    saved value (it never grows beyond that).
//! 3. No record without completion: a record appears only together with the completion event of a focus session, and that
//!    session filled its whole length with Running time that was really awake (sleep, pauses and time while the app was off
//!    are not counted).
//! 4. Shape of the state: Ready has no session ID and remaining time = length, Running has run-time information,
//!    0 ≤ remaining time ≤ length.
//!
//! The seeds are fixed, so the result is the same every time. To run more seeds use `TAKT_RANDOM_SEEDS=<count>`; the number
//! of steps is `TAKT_RANDOM_STEPS=<number>`.

mod common;
use common::*;
use std::collections::{HashMap, HashSet};
use takt_core::{Action, Effect, Mode, Settings, Status, TimerState};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn env_num(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn random_settings(r: &mut Rng) -> Settings {
    Settings {
        focus_ms: (1 + r.below(4) as i64) * MIN,
        short_break_ms: (1 + r.below(3) as i64) * MIN,
        long_break_ms: (1 + r.below(3) as i64) * MIN,
        long_break_interval: 1 + r.below(5) as u32,
        auto_start_breaks: r.chance(50),
        auto_start_focus: r.chance(50),
    }
}

#[derive(Default)]
struct Model {
    /// Running time that was really awake, per session (counted separately on the test side).
    awake_running: HashMap<String, i64>,
    /// The length at the time each session started.
    target_at_start: HashMap<String, i64>,
    recorded: HashSet<String>,
    /// Awake time that passed while Running since the last action, and the remaining time when that stretch began.
    pending_ms: i64,
    pending_start_rem: i64,
    completions: u64,
    records: u64,
    crashes: u64,
    sleeps_detected: u64,
}

fn check_shape(s: &TimerState, ctx: &str) {
    assert!(s.target_ms > 0, "{}: length > 0", ctx);
    match s.status {
        Status::Ready => {
            assert!(s.session_id.is_none(), "{}: session ID in Ready", ctx);
            assert!(s.run.is_none(), "{}: run-time information in Ready", ctx);
            assert_eq!(s.remaining_ms, s.target_ms, "{}: remaining time in Ready", ctx);
        }
        Status::Running => {
            assert!(s.session_id.is_some() && s.run.is_some(), "{}: shape of Running", ctx);
        }
        Status::Paused => {
            assert!(s.session_id.is_some() && s.run.is_none(), "{}: shape of Paused", ctx);
        }
    }
    assert!((0..=s.target_ms).contains(&s.remaining_ms), "{}: remaining time out of range {}", ctx, s.remaining_ms);
}

fn run_seed(seed: u64, steps: u64, model: &mut Model) {
    // The test helper's session IDs start again from 1 for every seed, so the per-session books are reopened for every seed.
    model.awake_running.clear();
    model.target_at_start.clear();
    model.recorded.clear();
    model.pending_ms = 0;
    let mut r = Rng(seed);
    let mut h = H::new(random_settings(&mut r));
    // The last "saved" state (updated on every SaveState effect; the 30-second checkpoint is imitated as well).
    let mut saved = h.t.state.checkpoint_view(h.now);
    let mut last_checkpoint_mono = h.now.mono_ms;

    let mut trace: Vec<String> = Vec::new();
    for step in 0..steps {
        let ctx = format!("seed={} step={}", seed, step);
        let before_id = h.t.state.session_id.clone();
        let before_rem = h.rem();
        let before_status = h.status();
        // Even when the settings change within the same call, completions that were overdue are handled with the settings from before.
        let before_settings = h.t.settings.clone();
        let before_next_focus = h.t.state.next_focus_ms;
        let mut crashed = false;
        let mut settle = true;

        let roll = r.below(100);
        let effects: Vec<Effect> = match roll {
            0..=29 => {
                // Awake time passes (a short or a long stretch), then maybe a tick
                let ms = if r.chance(70) { r.below(20_000) as i64 } else { r.below(4 * MIN as u64) as i64 };
                if h.status() == Status::Running {
                    if model.pending_ms == 0 {
                        model.pending_start_rem = h.rem();
                    }
                    model.pending_ms += ms;
                }
                h.wait(ms);
                if r.chance(60) {
                    h.tick()
                } else {
                    settle = false;
                    vec![]
                }
            }
            30..=33 => {
                h.sleep(r.below(3 * HOUR as u64) as i64);
                settle = false;
                vec![]
            }
            34..=35 => {
                h.shift_wall(r.below(48 * HOUR as u64) as i64 - 24 * HOUR);
                settle = false;
                vec![]
            }
            36..=47 => h.act(Action::Toggle),
            48..=51 => h.act(Action::Start),
            52..=54 => h.act(Action::Pause),
            55..=57 => h.act(Action::Resume),
            58..=61 => h.act(Action::Reset),
            62..=67 => {
                let m = Mode::ALL[r.below(3) as usize];
                h.act(Action::SwitchMode(m))
            }
            68 => {
                // `:timer`: the length of the next focus session only (out-of-range values are mixed in)
                let ms = if r.chance(20) { None } else { Some((r.below(8) as i64) * MIN) };
                h.try_act(Action::SetNextFocusLength(ms)).unwrap_or_else(|_| {
                    settle = false;
                    vec![]
                })
            }
            69..=70 => {
                let ms = (r.below(200) as i64 - 10) * MIN; // out-of-range values are mixed in
                h.try_act(Action::SetSessionLength(ms)).unwrap_or_else(|_| {
                    settle = false; // when rejected the state is unchanged (overdue completions are also handled on the next action)
                    vec![]
                })
            }
            71..=73 => {
                let mut s = random_settings(&mut r);
                if r.chance(15) {
                    s.long_break_interval = 0; // a value that must be rejected
                }
                h.try_act(Action::UpdateSettings(s)).unwrap_or_else(|_| {
                    settle = false;
                    vec![]
                })
            }
            74..=75 => h.act(Action::ResetCycle),
            76..=79 => {
                let t = if r.chance(30) { None } else { Some(r.below(4) as i64) };
                h.act(Action::SelectTask(t))
            }
            80..=81 => h.act(Action::TaskUnavailable(r.below(4) as i64)),
            82..=84 => h.act(Action::SystemSuspend),
            85..=86 => h.act(Action::SystemResume),
            87..=89 => h.act(Action::Shutdown),
            90..=94 => {
                // Imitates the 30-second checkpoint
                if h.status() == Status::Running && h.now.mono_ms - last_checkpoint_mono >= 30_000 {
                    saved = h.t.state.checkpoint_view(h.now);
                    last_checkpoint_mono = h.now.mono_ms;
                }
                h.tick()
            }
            _ => {
                // Abnormal exit → restart: restore from the last saved value
                crashed = true;
                model.crashes += 1;
                let (restored, _) = TimerState::restore(saved.clone(), &h.t.settings);
                if let (Some(a), Some(b)) = (&before_id, &restored.session_id) {
                    if a == b {
                        assert!(restored.remaining_ms >= before_rem, "{}: a restore never leaves less than really remained", ctx);
                        assert!(restored.remaining_ms <= saved.remaining_ms, "{}: it does not grow beyond the saved value", ctx);
                    }
                }
                h.t.state = restored;
                vec![]
            }
        };

        trace.push(format!(
            "step {} roll {} | {:?} {:?} rem {} → {:?} {:?} rem {} id {:?} pend {} | {:?}",
            step,
            roll,
            before_status,
            before_id,
            before_rem,
            h.mode(),
            h.status(),
            h.rem(),
            h.t.state.session_id,
            model.pending_ms,
            effects.iter().filter(|e| !matches!(e, Effect::SaveState)).collect::<Vec<_>>()
        ));
        // Imitates saving: with a SaveState, the state at this moment is saved (in the same transaction as the record).
        if effects.contains(&Effect::SaveState) {
            saved = h.t.state.checkpoint_view(h.now);
            last_checkpoint_mono = h.now.mono_ms;
        }

        // Remember the length of a newly started session
        if let Some(id) = &h.t.state.session_id {
            model.target_at_start.entry(id.clone()).or_insert(h.t.state.target_ms);
        }

        // Hand out the awake time that passed since the last action, in order, to the sessions that were Running in between
        // (an independent computation on the test side; it also covers auto-starts chained on a late tick).
        if settle && model.pending_ms > 0 {
            let mut left = model.pending_ms;
            let chain: Vec<(Mode, String, bool)> = effects
                .iter()
                .filter_map(|e| match e {
                    Effect::Completed { finished, session_id, auto_started, .. } => Some((*finished, session_id.clone(), *auto_started)),
                    _ => None,
                })
                .collect();
            let awake = &mut model.awake_running;
            let mut credit = |id: &str, cap: i64, left: &mut i64| {
                let c = (*left).min(cap).max(0);
                *awake.entry(id.to_string()).or_default() += c;
                *left -= c;
            };
            if chain.is_empty() {
                if let Some(id) = &before_id {
                    credit(id, model.pending_start_rem, &mut left);
                }
            } else {
                let mut next_focus = before_next_focus; // used only for the first chained focus session
                for (i, (mode, id, _)) in chain.iter().enumerate() {
                    let cap = if i == 0 {
                        model.pending_start_rem
                    } else if *mode == Mode::Focus {
                        next_focus.take().unwrap_or(before_settings.focus_ms)
                    } else {
                        before_settings.length(*mode)
                    };
                    credit(id, cap, &mut left);
                }
                let last_auto = chain.last().map(|c| c.2).unwrap_or(false);
                if let (true, Some(id)) = (last_auto, h.t.state.session_id.clone()) {
                    if Some(&id) != before_id.as_ref() && !chain.iter().any(|c| c.1 == id) {
                        credit(&id, h.t.state.target_ms, &mut left);
                    }
                }
            }
            model.pending_ms = 0;
        }

        // Invariants 1, 3
        let completed_focus: HashSet<String> = effects
            .iter()
            .filter_map(|e| match e {
                Effect::Completed { finished: Mode::Focus, session_id, .. } => Some(session_id.clone()),
                _ => None,
            })
            .collect();
        for e in &effects {
            match e {
                Effect::RecordFocus(rec) => {
                    model.records += 1;
                    assert!(model.recorded.insert(rec.session_id.clone()), "{}: same session recorded twice {}", ctx, rec.session_id);
                    assert!(completed_focus.contains(&rec.session_id), "{}: record without a completion event", ctx);
                    let ran = model.awake_running.get(&rec.session_id).copied().unwrap_or(0);
                    assert!(
                        ran >= rec.duration_ms,
                        "{}: awake Running time {} < recorded length {}\n{}",
                        ctx,
                        ran,
                        rec.duration_ms,
                        trace[trace.len().saturating_sub(14)..].join("\n")
                    );
                    if let Some(t) = model.target_at_start.get(&rec.session_id) {
                        assert_eq!(rec.duration_ms, *t, "{}: recorded length = length at start", ctx);
                    }
                }
                Effect::Completed { .. } => model.completions += 1,
                Effect::SleepDetected { .. } => model.sleeps_detected += 1,
                _ => {}
            }
        }

        // Invariant 2
        let after_id = h.t.state.session_id.clone();
        if !crashed && before_id.is_some() && before_id == after_id && before_status != Status::Ready {
            assert!(h.rem() <= before_rem, "{}: the remaining time of the same session grew {} → {}", ctx, before_rem, h.rem());
        }

        // Invariant 4
        check_shape(&h.t.state, &ctx);
    }
}

#[test]
fn random_action_sequences_keep_invariants() {
    let seeds = env_num("TAKT_RANDOM_SEEDS", 40);
    let steps = env_num("TAKT_RANDOM_STEPS", 5_000);
    let mut model = Model::default();
    for seed in 0..seeds {
        run_seed(0xC0FFEE ^ (seed * 7919), steps, &mut model);
    }
    eprintln!(
        "random test: {} seeds × {} steps = {} actions, {} completion events, {} focus records, {} abnormal exits, {} sleeps detected",
        seeds,
        steps,
        seeds * steps,
        model.completions,
        model.records,
        model.crashes,
        model.sleeps_detected
    );
    // Whether the test really went through meaningful cases
    assert!(model.records > 100, "too few session records: {}", model.records);
    assert!(model.crashes > 100);
    assert!(model.sleeps_detected > 10);
}
