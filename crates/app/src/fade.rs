//! 모드 색이 바뀌는 동안의 색. 창 본문, 제목 표시줄, 플로팅 창이 모두 여기서 나온 색 하나를 쓴다.
//!
//! 본문은 Slint가, 제목 표시줄은 Windows가 그린다. 저마다 시간을 재면 어긋나므로 색은 여기서 한 번만 정하고,
//! 그 색으로 두 곳을 같은 화면 갱신 안에 칠한다(칠하는 쪽은 `main.rs`의 `paint` 모듈).

use crate::colors::{Palette, Rgb};
use std::time::{Duration, Instant};

/// 모드를 바꿀 때 색이 섞이는 시간.
pub const LENGTH: Duration = Duration::from_millis(200);

/// 천천히 시작해 천천히 끝난다(0~1 → 0~1).
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Palette, b: Palette, k: f64) -> Palette {
    let f = |a: Rgb, b: Rgb| a.blend(b, k);
    Palette { key_ink: f(a.key_ink, b.key_ink), page: f(a.page, b.page), accent: f(a.accent, b.accent), accent_weak: f(a.accent_weak, b.accent_weak) }
}

#[derive(Clone, Copy, Debug)]
pub struct Fade {
    from: Palette,
    to: Palette,
    /// 섞이는 중이면 시작한 때.
    began: Option<Instant>,
}

impl Fade {
    pub fn new(p: Palette) -> Fade {
        Fade { from: p, to: p, began: None }
    }

    /// 마지막에 이를 색.
    pub fn target(&self) -> Palette {
        self.to
    }

    pub fn running(&self) -> bool {
        self.began.is_some()
    }

    /// 섞는 시간이 다 지났는데 아직 마지막 걸음을 하지 않았다.
    pub fn due(&self, now: Instant) -> bool {
        self.began.is_some_and(|b| now.saturating_duration_since(b) >= LENGTH)
    }

    /// 새 색으로 섞기 시작한다. 섞이는 도중이면 지금 보이는 색에서 이어 간다.
    pub fn start(&mut self, to: Palette, now: Instant) {
        self.from = self.at(now);
        self.to = to;
        self.began = Some(now);
    }

    /// 섞지 않고 바로 이 색으로.
    pub fn jump(&mut self, to: Palette) {
        *self = Fade::new(to);
    }

    /// `now`의 색. 다 섞였으면 정확히 마지막 색이고, 그때부터 `running`이 거짓이다.
    pub fn step(&mut self, now: Instant) -> Palette {
        if self.due(now) {
            self.jump(self.to);
        }
        self.at(now)
    }

    fn at(&self, now: Instant) -> Palette {
        match self.began {
            Some(b) => {
                let t = now.saturating_duration_since(b).as_secs_f64() / LENGTH.as_secs_f64();
                if t >= 1.0 {
                    self.to
                } else {
                    mix(self.from, self.to, ease(t))
                }
            }
            None => self.to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colors::{palette, CustomColors};
    use takt_core::Mode;

    fn p(m: Mode) -> Palette {
        palette(&CustomColors::default(), m, false)
    }

    #[test]
    fn starts_at_first_color_and_ends_exactly_at_last() {
        let (a, b, t0) = (p(Mode::Focus), p(Mode::ShortBreak), Instant::now());
        let mut f = Fade::new(a);
        assert!(!f.running());
        f.start(b, t0);
        assert_eq!(f.step(t0), a);
        let mid = f.step(t0 + LENGTH / 2);
        assert!(mid != a && mid != b && f.running());
        assert_eq!(f.step(t0 + LENGTH), b);
        assert!(!f.running());
        assert_eq!(f.step(t0 + LENGTH * 9), b);
    }

    #[test]
    fn changing_again_midway_continues_from_shown_color() {
        let (a, b, c, t0) = (p(Mode::Focus), p(Mode::ShortBreak), p(Mode::LongBreak), Instant::now());
        let mut f = Fade::new(a);
        f.start(b, t0);
        let t1 = t0 + LENGTH / 3;
        let shown = f.step(t1);
        f.start(c, t1);
        assert_eq!(f.step(t1), shown);
        assert_eq!(f.target(), c);
        assert_eq!(f.step(t1 + LENGTH), c);
    }

    #[test]
    fn instant_change_does_not_blend() {
        let t0 = Instant::now();
        let mut f = Fade::new(p(Mode::Focus));
        f.start(p(Mode::ShortBreak), t0);
        f.jump(p(Mode::LongBreak));
        assert!(!f.running());
        assert_eq!(f.step(t0), p(Mode::LongBreak));
    }
}
