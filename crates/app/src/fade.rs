//! The color shown while the mode color changes. The window body, the title bar and the floating window all use the one color
//! produced here.
//!
//! Slint draws the body and Windows draws the title bar. If each kept its own time they would drift apart, so the color is decided
//! once here and both are painted with it within the same frame (the painting side is the `paint` module in `main.rs`).

use crate::colors::{Palette, Rgb};
use std::time::{Duration, Instant};

/// How long the colors blend when the mode changes.
pub const LENGTH: Duration = Duration::from_millis(200);

/// Starts slowly and ends slowly (0..1 → 0..1).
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
    /// When the blend started, if one is in progress.
    began: Option<Instant>,
}

impl Fade {
    pub fn new(p: Palette) -> Fade {
        Fade { from: p, to: p, began: None }
    }

    /// The color it ends at.
    pub fn target(&self) -> Palette {
        self.to
    }

    pub fn running(&self) -> bool {
        self.began.is_some()
    }

    /// The blend time has fully passed but the last step has not been taken yet.
    pub fn due(&self, now: Instant) -> bool {
        self.began.is_some_and(|b| now.saturating_duration_since(b) >= LENGTH)
    }

    /// Starts blending to a new color. In the middle of a blend it continues from the color shown now.
    pub fn start(&mut self, to: Palette, now: Instant) {
        self.from = self.at(now);
        self.to = to;
        self.began = Some(now);
    }

    /// Goes straight to this color without blending.
    pub fn jump(&mut self, to: Palette) {
        *self = Fade::new(to);
    }

    /// The color at `now`. Once the blend is complete it is exactly the final color, and from then on `running` is false.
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
