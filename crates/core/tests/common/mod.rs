//! 테스트용 가상 시계와 도우미. 25분 세션도 즉시 진행한다.
#![allow(dead_code)]

use takt_core::{Action, Effect, FocusRecord, Mode, Now, Rejected, Settings, Status, Timer};

pub const MIN: i64 = 60_000;
pub const HOUR: i64 = 60 * MIN;
/// 2026-12-21 00:00 UTC 근처의 임의 시각.
pub const WALL0: i64 = 1_798_243_200_000;

pub fn mins(n: i64) -> i64 {
    n * MIN
}

pub struct H {
    pub t: Timer,
    pub now: Now,
    seq: u64,
    /// 지금까지 나온 모든 효과.
    pub log: Vec<Effect>,
}

impl H {
    pub fn new(settings: Settings) -> H {
        H { t: Timer::new(settings), now: Now { mono_ms: 5_000_000, boot_ms: 9_000_000, wall_ms: WALL0 }, seq: 0, log: Vec::new() }
    }

    pub fn default() -> H {
        H::new(Settings::default())
    }

    /// 깨어 있는 시간이 흐른다(세 시계 모두 앞으로).
    pub fn wait(&mut self, ms: i64) {
        self.now.mono_ms += ms;
        self.now.boot_ms += ms;
        self.now.wall_ms += ms;
    }

    /// 절전: 절전 제외 시계(mono)는 멈추고 나머지는 흐른다.
    pub fn sleep(&mut self, ms: i64) {
        self.now.boot_ms += ms;
        self.now.wall_ms += ms;
    }

    /// 사용자가 시스템 시각을 바꿈(벽시계만 뛴다).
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
        self.try_act(a).unwrap_or_else(|e| panic!("{} 거절됨: {:?}", dbg, e))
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

    /// 지금 세션을 끝까지 진행(깨어 있는 시간으로)하고 tick 한 번.
    pub fn run_to_end(&mut self) -> Vec<Effect> {
        let r = self.rem();
        self.wait(r);
        self.tick()
    }

    /// 지금 모드를 시작해 끝까지(Ready여야 한다).
    pub fn complete(&mut self, expect: Mode) -> Vec<Effect> {
        assert_eq!(self.mode(), expect, "모드가 예상과 다름");
        assert_eq!(self.status(), Status::Ready, "Ready에서 시작해야 함");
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
