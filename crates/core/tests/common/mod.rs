//! A virtual clock and helpers for tests. Even a 25-minute session passes instantly.
#![allow(dead_code)]

use takt_core::{Action, Effect, FocusRecord, Mode, Now, Rejected, Settings, Status, Timer};

pub const MIN: i64 = 60_000;
pub const HOUR: i64 = 60 * MIN;
/// An arbitrary time near 2026-12-21 00:00 UTC.
pub const WALL0: i64 = 1_798_243_200_000;

pub fn mins(n: i64) -> i64 {
    n * MIN
}

pub struct H {
    pub t: Timer,
    pub now: Now,
    seq: u64,
    /// Every effect emitted so far.
    pub log: Vec<Effect>,
}

impl H {
    pub fn new(settings: Settings) -> H {
        H { t: Timer::new(settings), now: Now { mono_ms: 5_000_000, boot_ms: 9_000_000, wall_ms: WALL0 }, seq: 0, log: Vec::new() }
    }

    pub fn default() -> H {
        H::new(Settings::default())
    }

    /// Awake time passes (all three clocks move forward).
    pub fn wait(&mut self, ms: i64) {
        self.now.mono_ms += ms;
        self.now.boot_ms += ms;
        self.now.wall_ms += ms;
    }

    /// Sleep: the clock that excludes sleep (mono) stops and the others keep running.
    pub fn sleep(&mut self, ms: i64) {
        self.now.boot_ms += ms;
        self.now.wall_ms += ms;
    }

    /// The user changes the system time (only the wall clock jumps).
    pub fn shift_wall(&mut self, ms: i64) {
        self.now.wall_ms += ms;
    }

    pub fn try_act(&mut self, a: Action) -> Result<Vec<Effect>, Rejected> {
        self.seq += 1;
        let seed = format!("s{}", self.seq);
        let r = self.t.apply(a, self.now, &seed);
        if let Ok(e) = &r {
            self.log.extend(e.iter().cloned());
        }
        r
    }

    pub fn act(&mut self, a: Action) -> Vec<Effect> {
        let dbg = format!("{:?}", a);
        self.try_act(a).unwrap_or_else(|e| panic!("{} rejected: {:?}", dbg, e))
    }

    pub fn tick(&mut self) -> Vec<Effect> {
        self.act(Action::Tick)
    }

    pub fn rem(&self) -> i64 {
        self.t.remaining_at(self.now)
    }

    pub fn mode(&self) -> Mode {
        self.t.state.mode
    }

    pub fn status(&self) -> Status {
        self.t.state.status
    }

    pub fn cycle(&self) -> u32 {
        self.t.state.cycle_count
    }

    /// Runs the current session to the end (in awake time) and ticks once.
    pub fn run_to_end(&mut self) -> Vec<Effect> {
        let r = self.rem();
        self.wait(r);
        self.tick()
    }

    /// Starts the current mode and runs it to the end (it must be Ready).
    pub fn complete(&mut self, expect: Mode) -> Vec<Effect> {
        assert_eq!(self.mode(), expect, "the mode is not the expected one");
        assert_eq!(self.status(), Status::Ready, "must start from Ready");
        self.act(Action::Start);
        self.run_to_end()
    }

    pub fn records(&self) -> Vec<FocusRecord> {
        self.log
            .iter()
            .filter_map(|e| match e {
                Effect::RecordFocus(r) => Some(r.clone()),
                _ => None,
            })
            .collect()
    }
}

pub fn records_in(effects: &[Effect]) -> Vec<FocusRecord> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::RecordFocus(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

pub fn has(effects: &[Effect], pred: impl Fn(&Effect) -> bool) -> bool {
    effects.iter().any(pred)
}

pub fn settings(focus_min: i64, short_min: i64, long_min: i64, interval: u32, auto_breaks: bool, auto_focus: bool) -> Settings {
    Settings {
        focus_ms: mins(focus_min),
        short_break_ms: mins(short_min),
        long_break_ms: mins(long_min),
        long_break_interval: interval,
        auto_start_breaks: auto_breaks,
        auto_start_focus: auto_focus,
    }
}
