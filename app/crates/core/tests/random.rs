//! 3-3. 무작위 순서 시험: 동작을 무작위로 수천 번 넣고 매 단계 불변식을 확인한다.
//!
//! 불변식(03 문서 3-3)
//! 1. 세션당 완료 기록은 많아야 하나.
//! 2. 같은 세션 안에서 남은 시간은 늘지 않는다(Running 중이든 일시정지·설정 변경·절전 통지를 거치든).
//!    비정상 종료 복원만 예외이며, 그때도 마지막 저장값으로만 돌아간다(그 이상은 늘지 않는다).
//! 3. 완료 없이 기록 없음: 기록은 집중 세션의 완료 사건과 함께만 나오고, 그 세션은 실제로 깨어 있는
//!    Running 시간으로 길이를 다 채웠다(절전·일시정지·꺼져 있던 시간은 세지 않는다).
//! 4. 상태 모양: Ready면 세션 ID 없음·남은 시간 = 길이, Running이면 실행 정보 있음, 0 ≤ 남은 시간 ≤ 길이.
//!
//! 시드는 고정이라 같은 결과가 나온다. 다른 시드로 더 돌리려면 `TAKT_RANDOM_SEEDS=<개수>`,
//! 단계 수는 `TAKT_RANDOM_STEPS=<수>`.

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
    /// 세션별로 실제 깨어 있는 Running 시간(시험 쪽에서 따로 센 값).
    awake_running: HashMap<String, i64>,
    /// 세션별 시작 당시 길이.
    target_at_start: HashMap<String, i64>,
    recorded: HashSet<String>,
    /// 마지막 동작 이후 Running 중에 흐른 깨어 있는 시간과, 그 구간이 시작될 때의 남은 시간.
    pending_ms: i64,
    pending_start_rem: i64,
    completions: u64,
    records: u64,
    crashes: u64,
    sleeps_detected: u64,
}

fn check_shape(s: &TimerState, ctx: &str) {
    assert!(s.target_ms > 0, "{}: 길이 > 0", ctx);
    match s.status {
        Status::Ready => {
            assert!(s.session_id.is_none(), "{}: Ready에 세션 ID", ctx);
            assert!(s.run.is_none(), "{}: Ready에 실행 정보", ctx);
            assert_eq!(s.remaining_ms, s.target_ms, "{}: Ready 남은 시간", ctx);
        }
        Status::Running => {
            assert!(s.session_id.is_some() && s.run.is_some(), "{}: Running 모양", ctx);
        }
        Status::Paused => {
            assert!(s.session_id.is_some() && s.run.is_none(), "{}: Paused 모양", ctx);
        }
    }
    assert!((0..=s.target_ms).contains(&s.remaining_ms), "{}: 남은 시간 범위 {}", ctx, s.remaining_ms);
}

fn run_seed(seed: u64, steps: u64, model: &mut Model) {
    // 시험 도우미의 세션 ID는 시드마다 다시 1부터 시작하므로 세션별 장부는 시드마다 새로 연다.
    model.awake_running.clear();
    model.target_at_start.clear();
    model.recorded.clear();
    model.pending_ms = 0;
    let mut r = Rng(seed);
    let mut h = H::new(random_settings(&mut r));
    // 마지막으로 "저장된" 상태(SaveState 효과마다 갱신, 30초 checkpoint도 흉내).
    let mut saved = h.t.state.checkpoint_view(h.now);
    let mut last_checkpoint_mono = h.now.mono_ms;

    let mut trace: Vec<String> = Vec::new();
    for step in 0..steps {
        let ctx = format!("seed={} step={}", seed, step);
        let before_id = h.t.state.session_id.clone();
        let before_rem = h.rem();
        let before_status = h.status();
        // 같은 호출 안에서 설정이 바뀌어도, 밀려 있던 완료는 바뀌기 전 설정으로 처리된다.
        let before_settings = h.t.settings.clone();
        let before_next_focus = h.t.state.next_focus_ms;
        let mut crashed = false;
        let mut settle = true;

        let roll = r.below(100);
        let effects: Vec<Effect> = match roll {
            0..=29 => {
                // 깨어 있는 시간 경과(짧게 또는 길게) 후 tick 여부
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
                // `:timer`: 다음 집중 한 번의 길이(범위 밖 값도 섞는다)
                let ms = if r.chance(20) { None } else { Some((r.below(8) as i64) * MIN) };
                h.try_act(Action::SetNextFocusLength(ms)).unwrap_or_else(|_| {
                    settle = false;
                    vec![]
                })
            }
            69..=70 => {
                let ms = (r.below(200) as i64 - 10) * MIN; // 범위 밖 값도 섞는다
                h.try_act(Action::SetSessionLength(ms)).unwrap_or_else(|_| {
                    settle = false; // 거절되면 상태가 그대로다(밀린 완료도 다음 동작에서 처리)
                    vec![]
                })
            }
            71..=73 => {
                let mut s = random_settings(&mut r);
                if r.chance(15) {
                    s.long_break_interval = 0; // 거절돼야 하는 값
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
                // 30초 checkpoint 흉내
                if h.status() == Status::Running && h.now.mono_ms - last_checkpoint_mono >= 30_000 {
                    saved = h.t.state.checkpoint_view(h.now);
                    last_checkpoint_mono = h.now.mono_ms;
                }
                h.tick()
            }
            _ => {
                // 비정상 종료 → 재시작: 마지막 저장값으로 복원
                crashed = true;
                model.crashes += 1;
                let (restored, _) = TimerState::restore(saved.clone(), &h.t.settings);
                if let (Some(a), Some(b)) = (&before_id, &restored.session_id) {
                    if a == b {
                        assert!(restored.remaining_ms >= before_rem, "{}: 복원은 실제보다 적게 남기지 않는다", ctx);
                        assert!(restored.remaining_ms <= saved.remaining_ms, "{}: 저장값보다 늘지 않는다", ctx);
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
        // 저장 흉내: SaveState가 있으면 이 순간의 상태가 저장된다(기록과 같은 트랜잭션).
        if effects.contains(&Effect::SaveState) {
            saved = h.t.state.checkpoint_view(h.now);
            last_checkpoint_mono = h.now.mono_ms;
        }

        // 새로 시작된 세션의 길이 기억
        if let Some(id) = &h.t.state.session_id {
            model.target_at_start.entry(id.clone()).or_insert(h.t.state.target_ms);
        }

        // 마지막 동작 이후 흐른 깨어 있는 시간을, 그 사이 Running이던 세션들에 순서대로 나눠 준다
        // (시험 쪽의 독립 계산. 늦은 tick에 자동 시작이 이어진 경우도 포함).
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
                let mut next_focus = before_next_focus; // 이어진 첫 집중에만 쓰인다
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

        // 불변식 1, 3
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
                    assert!(model.recorded.insert(rec.session_id.clone()), "{}: 같은 세션 기록 두 번 {}", ctx, rec.session_id);
                    assert!(completed_focus.contains(&rec.session_id), "{}: 완료 사건 없는 기록", ctx);
                    let ran = model.awake_running.get(&rec.session_id).copied().unwrap_or(0);
                    assert!(
                        ran >= rec.duration_ms,
                        "{}: 깨어 있던 Running 시간 {} < 기록 길이 {}\n{}",
                        ctx,
                        ran,
                        rec.duration_ms,
                        trace[trace.len().saturating_sub(14)..].join("\n")
                    );
                    if let Some(t) = model.target_at_start.get(&rec.session_id) {
                        assert_eq!(rec.duration_ms, *t, "{}: 기록 길이 = 시작 때 길이", ctx);
                    }
                }
                Effect::Completed { .. } => model.completions += 1,
                Effect::SleepDetected { .. } => model.sleeps_detected += 1,
                _ => {}
            }
        }

        // 불변식 2
        let after_id = h.t.state.session_id.clone();
        if !crashed && before_id.is_some() && before_id == after_id && before_status != Status::Ready {
            assert!(h.rem() <= before_rem, "{}: 같은 세션의 남은 시간이 늘었다 {} → {}", ctx, before_rem, h.rem());
        }

        // 불변식 4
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
        "무작위 시험: 시드 {} × {} 단계 = {} 동작, 완료 사건 {}, 집중 기록 {}, 비정상 종료 {}, 절전 감지 {}",
        seeds,
        steps,
        seeds * steps,
        model.completions,
        model.records,
        model.crashes,
        model.sleeps_detected
    );
    // 시험이 실제로 의미 있는 경우를 지나갔는지
    assert!(model.records > 100, "완료 기록이 너무 적다: {}", model.records);
    assert!(model.crashes > 100);
    assert!(model.sleeps_detected > 10);
}
