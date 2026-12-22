//! 화면 글꼴에 없는 한자를 이어 그릴 글꼴 순서.
//!
//! Slint 1.19는 한자(Hani)에 이어 쓸 글꼴을 "今" 한 글자로 하나만 고른다. 그래서 한국어·영어·일본어 화면에서
//! 그 글꼴에 없는 간체(图·头·误 등)가 빈칸으로 그려진다. 다섯 언어의 글꼴을 모두 이어 두어 막는다.
//! Slint를 올릴 때마다 `unstable-fontique-012` 이름이 바뀌었는지 본다.

use slint::fontique_012::{fontique, shared_collection};
use takt_core::lang::Lang;

/// 앞에서부터 그 글자가 있는 첫 글꼴로 그린다. 화면 글꼴은 Slint가 먼저 보므로 여기서는 나머지만 잇는다.
const HAN: [Lang; 3] = [Lang::Ja, Lang::ZhCn, Lang::ZhTw];

pub fn set_fallbacks(lang: Lang) {
    apply(&mut shared_collection(), lang);
}

fn apply(fonts: &mut fontique::Collection, lang: Lang) {
    let key = || fontique::FallbackKey::new(fontique::Script::from_bytes(*b"Hani"), None);
    // 번체 화면에서는 간체보다 번체 모양을 먼저 쓴다.
    let mut order: Vec<_> = std::iter::once(lang).filter(|l| HAN.contains(l)).chain(HAN).collect();
    order.dedup();
    let mut ids: Vec<_> = order.iter().filter_map(|l| fonts.family_id(l.font())).collect();
    // Windows가 고르던 글꼴도 맨 뒤에 남긴다(위 글꼴이 없는 PC).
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

    /// 어느 언어 화면에서도 일본·간체·번체 한자가 모두 이어 쓸 글꼴에 있다.
    #[test]
    fn every_han_shape_has_a_font() {
        let mut fonts = fontique::Collection::new(fontique::CollectionOptions { shared: false, system_fonts: true });
        if HAN.iter().any(|l| fonts.family_id(l.font()).is_none()) {
            eprintln!("동아시아 글꼴이 없는 Windows라 건너뜀");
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
                assert!(found, "{} 화면에 {c}를 그릴 글꼴이 없음", lang.id());
            }
        }
    }
}
