//! When the window loses keyboard focus during composition, main.rs puts the text being composed into the text field itself
//! (a workaround for Slint #10861). If the input method then commits the same text, it would be entered twice, so it is filtered out here.

use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(1500);

/// One piece of text that was put in directly. The commit that follows it is dropped only once.
#[derive(Default)]
pub struct Rescued {
    text: Option<(String, Instant)>,
    /// The window got keyboard focus back after the text was put in. A commit that arrives from then on may be newly typed text.
    back: bool,
}

impl Rescued {
    pub fn put(&mut self, text: String, now: Instant) {
        *self = Self { text: Some((text, now)), back: false };
    }

    pub fn focused(&mut self) {
        self.back = true;
    }

    /// Is this commit the text that was already put in? With Pinyin the text differs between composition (ni'hao) and
    /// commit (nihao, 你好), so the text is not compared for a commit that arrives before the window gets keyboard focus back.
    pub fn is_echo(&mut self, commit: &str, now: Instant) -> bool {
        match self.text.take() {
            Some((text, at)) => now.duration_since(at) < WAIT && (!self.back || text == commit),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(back: bool, wait_ms: u64, commit: &str) -> bool {
        let t = Instant::now();
        let mut r = Rescued::default();
        r.put("ni'hao".into(), t);
        if back {
            r.focused();
        }
        r.is_echo(commit, t + Duration::from_millis(wait_ms))
    }

    #[test]
    fn a_late_commit_is_dropped_once_but_new_text_is_kept() {
        assert!(after(false, 5, "nihao"), "with Pinyin a commit counts as the same even if its text differs");
        assert!(after(false, 5, "你好"));
        assert!(after(true, 5, "ni'hao"), "after coming back, the same text still counts as the same");
        assert!(!after(true, 5, "你好"), "text newly typed after coming back is kept");
        assert!(!after(false, 1500, "nihao"));
        let t = Instant::now();
        let mut r = Rescued::default();
        assert!(!r.is_echo("한", t));
        r.put("한".into(), t);
        assert!(r.is_echo("한", t) && !r.is_echo("한", t), "dropped only once");
    }
}
