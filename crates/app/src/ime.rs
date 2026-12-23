//! 조합 중에 창이 포커스를 잃으면 main.rs가 조합 중이던 글자를 입력 칸에 직접 넣는다(Slint #10861 우회).
//! 그 뒤 입력기가 같은 글자를 확정해 보내면 두 번 들어가므로 여기서 가려낸다.

use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(1500);

/// 직접 넣은 글자 하나. 뒤따라오는 확정을 한 번만 거른다.
#[derive(Default)]
pub struct Rescued {
    text: Option<(String, Instant)>,
    /// 넣은 뒤 창으로 돌아왔다. 이때부터 오는 확정은 새로 친 글자일 수 있다.
    back: bool,
}

impl Rescued {
    pub fn put(&mut self, text: String, now: Instant) {
        *self = Self { text: Some((text, now)), back: false };
    }

    pub fn focused(&mut self) {
        self.back = true;
    }

    /// 이 확정이 이미 넣은 글자인가. 병음은 조합 중(ni'hao)과 확정(nihao, 你好)의 글자가 달라,
    /// 창으로 돌아오기 전에 온 것은 글자를 견주지 않는다.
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
        assert!(after(false, 5, "nihao"), "병음은 확정한 글자가 달라도 같은 것");
        assert!(after(false, 5, "你好"));
        assert!(after(true, 5, "ni'hao"), "돌아온 뒤라도 같은 글자면 같은 것");
        assert!(!after(true, 5, "你好"), "돌아온 뒤에 새로 친 글자는 남긴다");
        assert!(!after(false, 1500, "nihao"));
        let t = Instant::now();
        let mut r = Rescued::default();
        assert!(!r.is_echo("한", t));
        r.put("한".into(), t);
        assert!(r.is_echo("한", t) && !r.is_echo("한", t), "한 번만 거른다");
    }
}
