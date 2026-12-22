//! 화면 언어(한국어·영어). 두 언어의 문구를 쓰는 자리에 나란히 적어 한쪽만 빠지는 일이 없게 한다.
//!
//! 지금 언어는 프로세스에 하나다. 앱이 시작할 때와 설정이 바뀔 때 [`set`]으로 정하고, 문구를 만드는 쪽은 [`tr!`]·
//! [`pick`]·[`Msg`]로 읽는다. 타이머 규칙은 언어를 보지 않는다. 고정 화면 문구는 `ui/strings.slint`에 같은 방식으로 있다.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ko,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(l: Lang) {
    ENGLISH.store(l == Lang::En, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if ENGLISH.load(Ordering::Relaxed) {
        Lang::En
    } else {
        Lang::Ko
    }
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Ko, Lang::En];

    pub fn id(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
        }
    }

    pub fn from_id(s: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.id() == s)
    }

    /// 사용자가 좋아하는 순서로 적힌 언어 이름("ko", "en-US", "ko_KR.UTF-8")에서 우리가 가진 첫 언어. 없으면 영어.
    pub fn from_preferred<S: AsRef<str>>(tags: impl IntoIterator<Item = S>) -> Lang {
        tags.into_iter()
            .find_map(|t| Lang::from_id(&t.as_ref().split(['-', '_', '.']).next().unwrap_or("").to_ascii_lowercase()))
            .unwrap_or(Lang::En)
    }
}

/// 두 언어로 적은 문구 하나. 표(키맵, 명령어, 색 이름)에 상수로 둔다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Msg {
    pub ko: &'static str,
    pub en: &'static str,
}

pub const fn msg(ko: &'static str, en: &'static str) -> Msg {
    Msg { ko, en }
}

impl Msg {
    pub fn get(self) -> &'static str {
        match current() {
            Lang::Ko => self.ko,
            Lang::En => self.en,
        }
    }
}

pub fn pick(ko: &'static str, en: &'static str) -> &'static str {
    msg(ko, en).get()
}

/// 값이 들어가는 문구: `tr!("{}분", "{} min", n)`. 두 언어의 순서가 다르면 `{0}`, `{1}`로 적는다.
#[macro_export]
macro_rules! tr {
    ($ko:literal, $en:literal $(, $a:expr)* $(,)?) => {
        match $crate::lang::current() {
            $crate::Lang::Ko => format!($ko $(, $a)*),
            $crate::Lang::En => format!($en $(, $a)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_language_is_the_first_we_have() {
        assert_eq!(Lang::from_preferred(["ko"]), Lang::Ko);
        assert_eq!(Lang::from_preferred(["ko-KR", "en-US"]), Lang::Ko);
        assert_eq!(Lang::from_preferred(["en-US", "ko"]), Lang::En);
        assert_eq!(Lang::from_preferred(["ja", "zh-Hans-CN", "ko"]), Lang::Ko, "없는 언어는 건너뛴다");
        assert_eq!(Lang::from_preferred(["ko_KR.UTF-8"]), Lang::Ko, "리눅스 LANG");
        assert_eq!(Lang::from_preferred(["C.UTF-8"]), Lang::En);
        assert_eq!(Lang::from_preferred(["kok-IN"]), Lang::En, "앞 두 글자만 같은 다른 언어(콘칸어)");
        assert_eq!(Lang::from_preferred(Vec::<String>::new()), Lang::En);
    }
}
