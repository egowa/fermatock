//! 3-2. 순환 카운터 C1~C6: 01 문서 2.1절의 규칙표를 그대로 옮긴 표 기반 테스트.
//! C6(사후 할당·해제·기록 삭제)은 저장 계층에서 일어나므로 takt-store의 테스트
//! `c6_assign_unassign_delete_do_not_touch_cycle_count`가 맡는다.

mod common;
use common::*;
use takt_core::{Action, Mode, Settings, Status, TimerState};

#[derive(Clone, Copy, Debug)]
enum S {
    /// Focus Ready에서 시작해 끝까지
    F,
    /// ShortBreak Ready에서 시작해 끝까지
    Sb,
    /// LongBreak Ready에서 시작해 끝까지
    Lb,
    Start,
    Reset,
    Switch(Mode),
    Wait(i64),
    Sleep(i64),
    Interval(u32),
    ResetCycle,
    /// 저장 → 정상 재시작
    Restart,
    /// Running 중 checkpoint 후 비정상 종료 → 재시작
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
    Row { id: "C1-1", rule: "집중이 정상 완료될 때만 1 늘어난다", steps: &[F], cycle: 1, mode: ShortBreak, status: Ready },
    Row {
        id: "C1-2", rule: "완료 전 Reset은 늘지 않는다", steps: &[Start, Wait(600_000), Reset], cycle: 0, mode: Focus, status: Ready
    },
    Row { id: "C1-3", rule: "휴식 완료는 늘지 않는다", steps: &[F, Sb], cycle: 1, mode: Focus, status: Ready },
    Row {
        id: "C1-4",
        rule: "일시정지·재개를 거쳐 완료해도 1",
        steps: &[Start, Wait(60_000), S::Suspend, Start, Wait(1_440_000)],
        cycle: 1,
        mode: ShortBreak,
        status: Ready,
    },
    // C2
    Row { id: "C2-1", rule: "간격 미만이면 짧은 휴식", steps: &[F, Sb, F, Sb, F], cycle: 3, mode: ShortBreak, status: Ready },
    Row { id: "C2-2", rule: "cycle ≥ interval이면 긴 휴식", steps: &FOUR, cycle: 4, mode: LongBreak, status: Ready },
    Row { id: "C2-3", rule: "간격 1이면 매번 긴 휴식", steps: &[Interval(1), F], cycle: 1, mode: LongBreak, status: Ready },
    // C3
    Row { id: "C3-a1", rule: "긴 휴식 완료(자동 선택)로 0", steps: four_then!(Lb), cycle: 0, mode: Focus, status: Ready },
    Row {
        id: "C3-a2", rule: "수동으로 고른 긴 휴식 완료도 0", steps: &[F, Switch(LongBreak), Lb], cycle: 0, mode: Focus, status: Ready
    },
    Row {
        id: "C3-b",
        rule: "간격 도달 상태에서 긴 휴식을 건너뛰고 새 집중 시작하면 0",
        steps: four_then!(Switch(Focus), Start),
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-c", rule: "사용자가 직접 초기화하면 0", steps: &[F, Sb, F, ResetCycle], cycle: 0, mode: ShortBreak, status: Ready
    },
    Row {
        id: "C3-d1",
        rule: "마지막 집중 완료 후 2시간 넘게 지나 새 집중 시작하면 0",
        steps: &[F, Sb, Wait(H2), Start],
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d2",
        rule: "정확히 2시간이면 유지(넘을 때만)",
        steps: &[F, Switch(Focus), Wait(H2), Start],
        cycle: 1,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d3",
        rule: "절전으로 보낸 시간도 쉰 시간(벽시계 기준)",
        steps: &[F, Switch(Focus), Sleep(3 * H2), Start],
        cycle: 0,
        mode: Focus,
        status: Running,
    },
    Row {
        id: "C3-d4",
        rule: "2시간 규칙은 새 집중 시작 때만(휴식 시작은 무관)",
        steps: &[F, Wait(3 * H2), Sb],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C3-d5",
        rule: "2시간 넘게 일시정지한 집중을 재개해도 유지(새 집중이 아님)",
        steps: &[F, Switch(Focus), Start, S::Suspend, Wait(3 * H2), Start],
        cycle: 1,
        mode: Focus,
        status: Running,
    },
    // C4
    Row {
        id: "C4-1",
        rule: "초기화(Reset)는 바꾸지 않는다",
        steps: &[F, Switch(Focus), Start, Wait(300_000), Reset],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C4-2",
        rule: "세션 폐기(진행 중 모드 전환)는 바꾸지 않는다",
        steps: &[F, Switch(Focus), Start, Switch(LongBreak)],
        cycle: 1,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C4-3",
        rule: "수동 모드 전환은 바꾸지 않는다",
        steps: &[F, Switch(LongBreak), Switch(ShortBreak), Switch(Focus)],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row { id: "C4-4", rule: "짧은 휴식 완료는 바꾸지 않는다", steps: &[F, Sb, F, Sb], cycle: 2, mode: Focus, status: Ready },
    Row {
        id: "C4-5",
        rule: "짧은 휴식 건너뛰기(집중으로 전환)는 바꾸지 않는다",
        steps: &[F, Switch(Focus)],
        cycle: 1,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C4-6",
        rule: "긴 휴식 중단(Reset)은 바꾸지 않는다",
        steps: four_then!(Start, Wait(300_000), Reset),
        cycle: 4,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C4-7",
        rule: "긴 휴식 중단(집중으로 전환)도 바꾸지 않는다",
        steps: four_then!(Start, Wait(300_000), Switch(Focus)),
        cycle: 4,
        mode: Focus,
        status: Ready,
    },
    Row {
        id: "C4-8", rule: "앱 종료·재시작은 바꾸지 않는다", steps: &[F, Sb, F, Restart], cycle: 2, mode: ShortBreak, status: Ready
    },
    Row {
        id: "C4-9",
        rule: "비정상 종료는 바꾸지 않는다",
        steps: &[F, Switch(Focus), Start, Wait(60_000), Crash],
        cycle: 1,
        mode: Focus,
        status: Paused,
    },
    Row {
        id: "C4-10",
        rule: "절전은 바꾸지 않는다",
        steps: &[F, Switch(Focus), Start, S::Suspend, Sleep(3_600_000), S::Resume],
        cycle: 1,
        mode: Focus,
        status: Paused,
    },
    // C5
    Row {
        id: "C5-1", rule: "간격을 바꿔도 값은 유지", steps: &[F, Sb, F, Interval(8)], cycle: 2, mode: ShortBreak, status: Ready
    },
    Row {
        id: "C5-2",
        rule: "간격을 줄이면 다음 C2 판단부터 새 값(3 ≥ 3 → 긴 휴식)",
        steps: &[F, Sb, F, Interval(3), Sb, F],
        cycle: 3,
        mode: LongBreak,
        status: Ready,
    },
    Row {
        id: "C5-3",
        rule: "간격을 늘리면 다음 C2 판단부터 새 값(4 < 6 → 짧은 휴식)",
        steps: &[F, Sb, F, Sb, F, Interval(6), Sb, F],
        cycle: 4,
        mode: ShortBreak,
        status: Ready,
    },
    Row {
        id: "C5-4",
        rule: "간격을 지금 값 아래로 줄인 뒤 새 집중 시작은 C3-(b)로 0",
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
            failures.push(format!("{} ({}): 기대 {:?}, 실제 {:?}", row.id, row.rule, want, got));
        }
    }
    assert!(failures.is_empty(), "순환 카운터 규칙 위반:\n{}", failures.join("\n"));
    // 표의 행 수를 확인(규칙을 빠뜨리지 않았는지)
    for prefix in ["C1", "C2", "C3-a", "C3-b", "C3-c", "C3-d", "C4", "C5"] {
        assert!(ROWS.iter().any(|r| r.id.starts_with(prefix)), "{} 행이 없음", prefix);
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
    // 짧은 휴식을 180분으로 설정하고 자동 시작 → 휴식 뒤 자동으로 시작되는 집중도 "새 집중 시작"이다.
    let mut h = H::new(Settings { short_break_ms: 180 * MIN, auto_start_breaks: true, auto_start_focus: true, ..Settings::default() });
    h.act(Action::Start);
    h.wait(25 * MIN);
    h.tick(); // 집중 완료(cycle 1) → 휴식 자동 시작
    assert_eq!(h.cycle(), 1);
    h.wait(180 * MIN);
    h.tick(); // 휴식 완료 → 집중 자동 시작. 마지막 집중 완료 후 3시간 > 2시간
    assert_eq!((h.mode(), h.status(), h.cycle()), (Focus, Running, 0));
}
