//! Interface language. Korean and English are written side by side where a string is used; every other language is added
//! as one translation table per language ([`Row`]). How to add a language is described in `docs/translating.md`.
//!
//! There is one current language per process. It is set with [`set`] when the app starts and when the setting changes, and
//! code that builds text reads it through [`tr!`], [`pick`] and [`Msg`]. The timer rules do not look at the language.
//! The fixed interface text is in `crates/app/ui/strings.slint`, written the same way.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

mod ja;
mod zh_cn;
mod zh_tw;

/// The positions of Korean and English (0, 1) are also used by `ui/strings.slint`, so they do not change. New languages go at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Ko,
    En,
    Ja,
    /// Simplified Chinese
    ZhCn,
    /// Traditional Chinese (as used in Taiwan)
    ZhTw,
}

/// One row of a translation table: the Korean written in the code, the English, and the translation. Rows with the same
/// English but different Korean (a different meaning) are different rows. Placeholders for values (`{}`, `{0}`) stay as
/// they are. If the word order of the translation differs, `{}` may be rewritten as `{0}`, `{1}`.
pub type Row = (&'static str, &'static str, &'static str);

struct Info {
    /// The name saved in the settings, and also the name of the user guide file (`guide.<id>.html`)
    id: &'static str,
    /// The name shown in the language picker, written in that language.
    name: &'static str,
    /// Prefixes of the system's language names (lowercase). A longer one such as `zh-hant` matches first.
    tags: &'static [&'static str],
    /// The Windows font. The system draws characters missing from this font with another font.
    font: &'static str,
    /// The translation table. Empty for Korean and English, which are in the code.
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

    /// The position in [`Lang::ALL`].
    pub fn index(self) -> usize {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }

    pub fn from_id(s: &str) -> Option<Lang> {
        Lang::ALL.iter().copied().find(|l| l.id() == s)
    }

    /// The first language we have from a list of language names in the user's order of preference ("ko", "en-US", "ko_KR.UTF-8").
    /// English if there is none.
    pub fn from_preferred<S: AsRef<str>>(tags: impl IntoIterator<Item = S>) -> Lang {
        let known: Vec<_> = Lang::ALL.iter().map(|l| (*l, l.info().tags)).collect();
        tags.into_iter().find_map(|t| match_tag(t.as_ref(), &known)).unwrap_or(Lang::En)
    }
}

/// The language that matches one language name. The longest matching prefix wins.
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

/// One string written in two languages. Kept as a constant in tables (keymap, commands, color names).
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

/// The string for language `l`. English if the translation table does not have it.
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

/// Puts values into the `{}` (in order) or `{0}` (numbered) placeholders of a string chosen at run time.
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

/// A string with values in it: `tr!("{}분", "{} min", n)`. If the order differs between the two languages, write `{0}`, `{1}`.
/// Format specs such as `{:02}` cannot be used in a translation table, so pass the already formatted text as the value.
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
        assert_eq!(Lang::from_preferred(["fr", "de-DE", "ko"]), Lang::Ko, "languages we do not have are skipped");
        assert_eq!(Lang::from_preferred(["ko_KR.UTF-8"]), Lang::Ko, "Linux LANG");
        assert_eq!(Lang::from_preferred(["C.UTF-8"]), Lang::En);
        assert_eq!(Lang::from_preferred(["kok-IN"]), Lang::En, "a different language that shares only the first two letters (Konkani)");
        assert_eq!(Lang::from_preferred(Vec::<String>::new()), Lang::En);
    }

    /// Tells apart variants of one language that use different scripts (Simplified and Traditional Chinese) by region and script name.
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
        assert_eq!(Lang::from_preferred(["fr-FR", "de"]), Lang::En, "English when only unsupported languages are listed");
    }

    #[test]
    fn rows_and_slots() {
        const ROWS: &[Row] = &[("집중 길이", "Focus", "A"), ("집중", "Focus", "B")];
        assert_eq!(find_row(ROWS, "집중", "Focus"), Some("B"), "rows with the same English are told apart by meaning");
        assert_eq!(find_row(ROWS, "휴식", "Break"), None);
        assert_eq!(fill("{} / {}", &[&1, &"둘"]), "1 / 둘");
        assert_eq!(fill("{1}: {0}", &[&1, &"둘"]), "둘: 1");
        assert_eq!(fill("그대로", &[]), "그대로");
        assert_eq!(fill("{0}{", &[&"가"]), "가{", "an unmatched brace stays as it is");
        assert_eq!(fill("‘{}’", &[&"{0} {}"]), "‘{0} {}’", "braces inside a value are not touched");
    }
}
