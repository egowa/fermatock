//! The order of fallback fonts for Han characters that the interface font does not have.
//!
//! Slint 1.19 picks only one fallback font for Han characters (Hani), by the single character "今". As a result, simplified
//! characters missing from that font (图, 头, 误 and so on) are drawn as blanks in the Korean, English and Japanese interfaces.
//! Chaining the fonts of all five languages prevents that.
//! On every Slint upgrade, check whether the `unstable-fontique-012` name has changed.

use slint::fontique_012::{fontique, shared_collection};
use takt_core::lang::Lang;

/// A character is drawn with the first font in this order that has it. Slint looks at the interface font first, so only the rest
/// are chained here.
const HAN: [Lang; 3] = [Lang::Ja, Lang::ZhCn, Lang::ZhTw];

pub fn set_fallbacks(lang: Lang) {
    apply(&mut shared_collection(), lang);
}

fn apply(fonts: &mut fontique::Collection, lang: Lang) {
    let key = || fontique::FallbackKey::new(fontique::Script::from_bytes(*b"Hani"), None);
    // In the Traditional Chinese interface, traditional shapes come before simplified ones.
    let mut order: Vec<_> = std::iter::once(lang).filter(|l| HAN.contains(l)).chain(HAN).collect();
    order.dedup();
    let mut ids: Vec<_> = order.iter().filter_map(|l| fonts.family_id(l.font())).collect();
    // The fonts Windows used to pick stay at the very end (for PCs without the fonts above).
    let system: Vec<_> = fonts.fallback_families(key()).collect();
    ids.extend(system);
    let mut seen = Vec::new();
    ids.retain(|id| !seen.contains(id) && { seen.push(*id); true });
    if !ids.is_empty() {
        fonts.set_fallbacks(key(), ids.into_iter());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In every interface language, Japanese, simplified and traditional Han characters are all covered by the fallback fonts.
    #[test]
    fn every_han_shape_has_a_font() {
        let mut fonts = fontique::Collection::new(fontique::CollectionOptions { shared: false, system_fonts: true });
        if HAN.iter().any(|l| fonts.family_id(l.font()).is_none()) {
            eprintln!("skipped: this Windows has no East Asian fonts");
            return;
        }
        let mut cache = fontique::SourceCache::default();
        for lang in Lang::ALL {
            apply(&mut fonts, *lang);
            for c in "直角海図誤描图头误对简报专圖頭誤對簡報專".chars() {
                let mut query = fonts.query(&mut cache);
                query.set_fallbacks(fontique::Script::from_bytes(*b"Hani"));
                let mut found = false;
                query.matches_with(|f| {
                    found = f.charmap().and_then(|m| m.map(c)).is_some_and(|g| g != 0);
                    if found { fontique::QueryStatus::Stop } else { fontique::QueryStatus::Continue }
                });
                assert!(found, "no font can draw {c} in the {} interface", lang.id());
            }
        }
    }
}
