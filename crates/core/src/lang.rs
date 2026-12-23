//! 화면 언어. 한국어와 영어는 문구를 쓰는 자리에 나란히 적고, 그 밖의 언어는 언어마다 번역 표 하나([`Row`])로 더한다.
//! 언어를 더하는 순서는 `docs/11-languages.md` 5절.
//!
//! 지금 언어는 프로세스에 하나다. 앱이 시작할 때와 설정이 바뀔 때 [`set`]으로 정하고, 문구를 만드는 쪽은 [`tr!`]·
//! [`pick`]·[`Msg`]로 읽는다. 타이머 규칙은 언어를 보지 않는다. 고정 화면 문구는 `ui/strings.slint`에 같은 방식으로 있다.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

mod ja;
mod zh_cn;
mod zh_tw;

/// 한국어와 영어의 자리(0, 1)는 `ui/strings.slint`도 쓰므로 바꾸지 않는다. 새 언어는 뒤에 더한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ko,
    En,
    Ja,
    /// 중국어 간체
    ZhCn,
    /// 중국어 번체(대만에서 쓰는 말)
    ZhTw,
}

/// 번역 표의 한 줄: 코드에 적힌 한국어, 영어, 번역. 영어가 같아도 한국어가 다르면(뜻이 다르면) 다른 줄이다.
/// 값이 들어갈 자리(`{}`, `{0}`)는 그대로 둔다. 번역의 말 순서가 다르면 `{}`를 `{0}`, `{1}`로 바꿔 적어도 된다.
pub type Row = (&'static str, &'static str, &'static str);

struct Info {
    /// 설정에 저장하는 이름이자 설명 파일 이름(`guide.<id>.html`)
    id: &'static str,
    /// 언어 고르는 자리에 보이는 이름. 그 언어로 적는다.
    name: &'static str,
    /// 시스템의 언어 이름 앞부분(소문자). `zh-hant`처럼 더 긴 쪽이 먼저 맞는다.
    tags: &'static [&'static str],
    /// Windows 글꼴. 이 글꼴에 없는 글자는 시스템이 다른 글꼴로 이어 그린다.
    font: &'static str,
    /// 번역 표. 한국어와 영어는 코드에 있으므로 비어 있다.
    rows: &'static [Row],
}

impl Lang {
    pub const ALL: &'static [Lang] = &[Lang::Ko, Lang::En, Lang::Ja, Lang::ZhCn, Lang::ZhTw];

    fn info(self) -> &'static Info {
        match self {
            Lang::Ko => &Info { id: "ko", name: "한국어", tags: &["ko"], font: "Malgun Gothic", rows: &[] },
            Lang::En => &Info { id: "en", name: "English", tags: &["en"], font: "Segoe UI", rows: &[] },
            Lang::Ja => &Info { id: "ja", name: "日本語", tags: &["ja"], font: "Yu Gothic UI", rows: ja::ROWS },
            Lang::ZhCn => &Info { id: "zh-CN", name: "简体中文", tags: &["zh", "zh-hans"], font: "Microsoft YaHei UI", rows: zh_cn::ROWS },
            Lang::ZhTw => &Info {
                id: "zh-TW",
                name: "繁體中文",
                tags: &["zh-hant", "zh-tw", "zh-hk", "zh-mo"],
                font: "Microsoft JhengHei UI",
                rows: zh_tw::ROWS,
            },
        }
    }

    pub fn id(self) -> &'static str {
        self.info().id
    }

    pub fn name(self) -> &'static str {
        self.info().name
    }

    pub fn font(self) -> &'static str {
        self.info().font
    }

    pub fn rows(self) -> &'static [Row] {
        self.info().rows
    }

    /// [`Lang::ALL`]에서의 자리.
    pub fn index(self) -> usize {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }

    pub fn from_id(s: &str) -> Option<Lang> {
        Lang::ALL.iter().copied().find(|l| l.id() == s)
    }

    /// 사용자가 좋아하는 순서로 적힌 언어 이름("ko", "en-US", "ko_KR.UTF-8")에서 우리가 가진 첫 언어. 없으면 영어.
    pub fn from_preferred<S: AsRef<str>>(tags: impl IntoIterator<Item = S>) -> Lang {
        let known: Vec<_> = Lang::ALL.iter().map(|l| (*l, l.info().tags)).collect();
        tags.into_iter().find_map(|t| match_tag(t.as_ref(), &known)).unwrap_or(Lang::En)
    }
}

/// 언어 이름 하나에 맞는 언어. 앞부분이 가장 길게 맞는 것을 고른다.
fn match_tag<T: Copy>(tag: &str, known: &[(T, &[&str])]) -> Option<T> {
    let tag = tag.split(['.', '@']).next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
    let fits = |p: &str| tag.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'));
    known.iter().flat_map(|(l, ps)| ps.iter().map(move |p| (*l, *p))).filter(|(_, p)| fits(p)).max_by_key(|(_, p)| p.len()).map(|(l, _)| l)
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set(l: Lang) {
    CURRENT.store(l.index(), Ordering::Relaxed);
}

pub fn current() -> Lang {
    Lang::ALL[CURRENT.load(Ordering::Relaxed)]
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
        pick(self.ko, self.en)
    }
}

pub fn pick(ko: &'static str, en: &'static str) -> &'static str {
    find(current(), ko, en)
}

/// 언어 `l`의 문구. 번역 표에 없으면 영어.
pub fn find<'a>(l: Lang, ko: &'a str, en: &'a str) -> &'a str {
    match l {
        Lang::Ko => ko,
        Lang::En => en,
        _ => find_row(l.rows(), ko, en).unwrap_or(en),
    }
}

fn find_row(rows: &[Row], ko: &str, en: &str) -> Option<&'static str> {
    rows.iter().find(|r| r.0 == ko && r.1 == en).map(|r| r.2)
}

/// 실행 중에 고른 문구의 `{}`(차례대로)나 `{0}`(번호) 자리에 값을 넣는다.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let (mut rest, mut next) = (template, 0);
    while let Some((before, after)) = rest.split_once('{') {
        let Some((slot, tail)) = after.split_once('}') else { break };
        out.push_str(before);
        let i = slot.parse().unwrap_or_else(|_| {
            next += 1;
            next - 1
        });
        if let Some(a) = args.get(i) {
            out.push_str(&a.to_string());
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// 값이 들어가는 문구: `tr!("{}분", "{} min", n)`. 두 언어의 순서가 다르면 `{0}`, `{1}`로 적는다.
/// `{:02}` 같은 모양 지정은 번역 표에서 쓸 수 없으므로, 모양을 맞춘 글자를 값으로 넣는다.
#[macro_export]
macro_rules! tr {
    ($ko:literal, $en:literal $(, $a:expr)* $(,)?) => {
        $crate::lang::fill($crate::lang::pick($ko, $en), &[$(&$a),*])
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
        assert_eq!(Lang::from_preferred(["fr", "de-DE", "ko"]), Lang::Ko, "없는 언어는 건너뛴다");
        assert_eq!(Lang::from_preferred(["ko_KR.UTF-8"]), Lang::Ko, "리눅스 LANG");
        assert_eq!(Lang::from_preferred(["C.UTF-8"]), Lang::En);
        assert_eq!(Lang::from_preferred(["kok-IN"]), Lang::En, "앞 두 글자만 같은 다른 언어(콘칸어)");
        assert_eq!(Lang::from_preferred(Vec::<String>::new()), Lang::En);
    }

    /// 같은 언어라도 글자가 다른 것(중국어 간체·번체)을 지역과 글자 이름으로 가려낸다.
    #[test]
    fn chinese_is_split_by_region_and_script() {
        for tag in ["zh", "zh-CN", "zh-SG", "zh-Hans", "zh-Hans-CN", "zh-Hans-SG", "zh-Hans-HK", "zh_CN.UTF-8"] {
            assert_eq!(Lang::from_preferred([tag]), Lang::ZhCn, "{}", tag);
        }
        for tag in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant", "zh-Hant-TW", "zh-Hant-HK", "zh-Hant-MO", "zh_TW.UTF-8"] {
            assert_eq!(Lang::from_preferred([tag]), Lang::ZhTw, "{}", tag);
        }
        assert_eq!(Lang::from_preferred(["ja-JP", "zh-Hans-CN", "ko"]), Lang::Ja);
        assert_eq!(Lang::from_preferred(["fr-FR", "zh-Hant-TW", "ja"]), Lang::ZhTw);
        assert_eq!(Lang::from_preferred(["fr-FR", "de"]), Lang::En, "지원하지 않는 언어뿐이면 영어");
    }

    #[test]
    fn rows_and_slots() {
        const ROWS: &[Row] = &[("집중 길이", "Focus", "A"), ("집중", "Focus", "B")];
        assert_eq!(find_row(ROWS, "집중", "Focus"), Some("B"), "영어가 같아도 뜻으로 가린다");
        assert_eq!(find_row(ROWS, "휴식", "Break"), None);
        assert_eq!(fill("{} / {}", &[&1, &"둘"]), "1 / 둘");
        assert_eq!(fill("{1}: {0}", &[&1, &"둘"]), "둘: 1");
        assert_eq!(fill("그대로", &[]), "그대로");
        assert_eq!(fill("{0}{", &[&"가"]), "가{", "짝이 없는 괄호는 그대로");
        assert_eq!(fill("‘{}’", &[&"{0} {}"]), "‘{0} {}’", "값 안의 괄호는 건드리지 않는다");
    }
}
