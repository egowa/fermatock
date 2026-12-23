//! 모드 색과 강조색(6-3 사용자 정의 색). 화면이 쓰는 네 색([`Palette`])을 여기서 정한다.
//!
//! - 사용자가 고르는 것은 넷: 집중·짧은 휴식·긴 휴식의 배경색("창 바탕 = 모드 색")과 강조색(체크, 고른 할 일,
//!   강조 단추). 강조색을 고르지 않으면 모드 색을 따라간다.
//! - 고른 색은 그대로 저장하고, 그릴 때 색조는 두고 밝기만 글자가 읽히는 만큼 맞춘다(WCAG 대비 4.5:1 이상). 그래서
//!   아주 밝은 색을 골라도 흰 글자가 읽히고, 다크에서는 같은 색조의 어두운 바탕이 된다.
//! - 고르지 않은 색은 기본값 그대로다. 대비 표는 docs/08 문서 6절, 새 규칙은 docs/09 문서.

use takt_core::lang::{msg, Msg};
use takt_core::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const WHITE: Rgb = Rgb(255, 255, 255);
/// 다크의 시작 단추 앞면(`ui/theme.slint`의 key-face).
const KEY_FACE_DARK: Rgb = Rgb(0xee, 0xf0, 0xec);
/// 카드 바탕·흐린 글자·강조 위 글자(`ui/theme.slint`의 surface, faint, on-accent)와 같은 값.
const SURFACE: [Rgb; 2] = [WHITE, Rgb(0x1f, 0x23, 0x27)];
const FAINT: [Rgb; 2] = [Rgb(0x5f, 0x67, 0x6f), Rgb(0x95, 0x9e, 0xa7)];
const ON_ACCENT_DARK: Rgb = Rgb(0x15, 0x18, 0x1b);
/// 글자 대비 기준.
pub const MIN_CONTRAST: f64 = 4.5;

/// 고를 수 있는 색 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
    Accent,
}

impl Target {
    pub const ALL: [Target; 4] = [Target::Focus, Target::ShortBreak, Target::LongBreak, Target::Accent];
    pub fn from_index(i: i32) -> Option<Target> {
        usize::try_from(i).ok().and_then(|i| Target::ALL.get(i).copied())
    }
    pub fn of_mode(m: Mode) -> Target {
        match m {
            Mode::Focus => Target::Focus,
            Mode::ShortBreak => Target::ShortBreak,
            Mode::LongBreak => Target::LongBreak,
        }
    }
}

/// 사용자가 고른 색. `None`이면 기본색.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CustomColors([Option<Rgb>; 4]);

impl CustomColors {
    pub fn get(&self, t: Target) -> Option<Rgb> {
        self.0[t as usize]
    }
    pub fn set(&mut self, t: Target, c: Option<Rgb>) {
        self.0[t as usize] = c;
    }
}

/// 설정 화면의 색 견본(이름은 화면 낭독기가 읽는다). 모두 밝기를 고치지 않아도 글자가 읽히는 색이다.
pub const PRESETS: &[(Msg, Rgb)] = &[
    (msg("소나무", "Pine"), Rgb(0x2f, 0x6b, 0x5b)),
    (msg("바다", "Sea"), Rgb(0x1f, 0x68, 0x74)),
    (msg("파랑", "Blue"), Rgb(0x2f, 0x5f, 0x96)),
    (msg("남색", "Indigo"), Rgb(0x45, 0x50, 0x8c)),
    (msg("자두", "Plum"), Rgb(0x67, 0x4c, 0x7d)),
    (msg("장미", "Rose"), Rgb(0x8c, 0x44, 0x62)),
    (msg("벽돌", "Brick"), Rgb(0x94, 0x49, 0x35)),
    (msg("호박", "Amber"), Rgb(0x84, 0x60, 0x1f)),
    (msg("올리브", "Olive"), Rgb(0x5a, 0x67, 0x2b)),
    (msg("먹", "Ink"), Rgb(0x4a, 0x52, 0x5a)),
];

/// 화면이 쓰는 색.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// 시작 단추 글자(라이트의 모드 색, 다크에서도 같은 색).
    pub key_ink: Rgb,
    /// 창 바탕·제목 표시줄·플로팅 타이머.
    pub page: Rgb,
    pub accent: Rgb,
    pub accent_weak: Rgb,
}

impl Rgb {
    /// `#2f6b5b`, `2f6b5b`, `#abc`.
    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.trim();
        let h = h.strip_prefix('#').unwrap_or(h);
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let long = match h.len() {
            6 => h.to_string(),
            3 => h.chars().flat_map(|c| [c, c]).collect(),
            _ => return None,
        };
        let v = u32::from_str_radix(&long, 16).ok()?;
        Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    fn luminance(self) -> f64 {
        let f = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(self.0) + 0.7152 * f(self.1) + 0.0722 * f(self.2)
    }

    /// 이 색 위에 `top`을 `alpha`만큼 덮은 색.
    pub fn blend(self, top: Rgb, alpha: f64) -> Rgb {
        let f = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * alpha).round() as u8;
        Rgb(f(self.0, top.0), f(self.1, top.1), f(self.2, top.2))
    }

    /// 색조(0~360), 채도(0~1), 밝기(0~1).
    fn hsl(self) -> (f64, f64, f64) {
        let [r, g, b] = [self.0, self.1, self.2].map(|c| c as f64 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (l, d) = ((max + min) / 2.0, max - min);
        if d == 0.0 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s, l)
    }

    fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match (h / 60.0) as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let f = |v: f64| ((v + l - c / 2.0) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgb(f(r), f(g), f(b))
    }
}

/// WCAG 2 대비비(1~21).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// "초기화" 단추 앞면: 바탕 위의 타이머 판(14% 검정) 위에 18% 흰색(`ui/theme.slint`의 panel, key2-face).
pub fn key2_face(page: Rgb) -> Rgb {
    page.blend(Rgb(0, 0, 0), 36.0 / 255.0).blend(WHITE, 46.0 / 255.0)
}

/// 라이트의 "추가" 단추 앞면: 바탕 위에 10% 흰색(`ui/theme.slint`의 key-add-face). 다크는 어두워서 18% 그대로. 앞면 밑에
/// 턱(28% 검정)이 비치므로 글자가 놓이는 자리는 실제로 이보다 더 어둡다. 여기서는 가장 밝은 자리(턱이 없는 위쪽)로 따진다.
pub fn add_face(page: Rgb, dark: bool) -> Rgb {
    page.blend(WHITE, if dark { 46.0 } else { 26.0 } / 255.0)
}

/// 이 색을 창 바탕으로 쓸 때 그 위의 글자가 모두 읽히는지: 흰 글자, 88% 흰 글자, 초기화·"추가" 단추 글자(모두 4.5:1 이상).
pub fn page_is_readable(c: Rgb) -> bool {
    contrast(WHITE, key2_face(c)) >= MIN_CONTRAST
        && contrast(WHITE, add_face(c, false)) >= MIN_CONTRAST
        && contrast(c.blend(WHITE, 224.0 / 255.0), c) >= MIN_CONTRAST
}

/// 밝기를 `step`씩 옮겨 가며 처음으로 `ok`인 색. 이미 되면 그대로.
fn shift_until(c: Rgb, step: f64, ok: impl Fn(Rgb) -> bool) -> Rgb {
    let (h, s, l) = c.hsl();
    let mut cur = c;
    let mut l = l;
    while !ok(cur) && (0.0..=1.0).contains(&l) {
        l += step;
        cur = Rgb::from_hsl(h, s, l.clamp(0.0, 1.0));
    }
    cur
}

/// 라이트의 모드 색(시작 단추 글자색이기도 하다: 라이트의 흰 단추, 다크의 옅은 단추 위에서 읽혀야 한다).
fn light_page(c: Rgb) -> Rgb {
    shift_until(c, -0.005, |c| page_is_readable(c) && contrast(c, KEY_FACE_DARK) >= MIN_CONTRAST)
}

fn dark_page(c: Rgb) -> Rgb {
    let (h, s, l) = c.hsl();
    shift_until(Rgb::from_hsl(h, (s * 0.9).min(0.6), l.min(0.14)), -0.005, page_is_readable)
}

fn accent_for(c: Rgb, dark: bool) -> Rgb {
    if dark {
        let (h, s, l) = c.hsl();
        // 기본 강조색(7.4~8.2:1)과 비슷한 밝기로. 아주 진한 색은 형광처럼 튀지 않게 채도를 줄인다.
        shift_until(Rgb::from_hsl(h, s.min(0.65), l), 0.005, |c| contrast(c, SURFACE[1]) >= 7.0 && contrast(c, ON_ACCENT_DARK) >= MIN_CONTRAST)
    } else {
        shift_until(c, -0.005, |c| contrast(c, WHITE) >= MIN_CONTRAST)
    }
}

/// 고른 할 일 줄의 옅은 바탕. 그 위의 흐린 글자도 읽혀야 한다.
fn weak_for(accent: Rgb, dark: bool) -> Rgb {
    let (surface, faint) = (SURFACE[dark as usize], FAINT[dark as usize]);
    (0..=10).rev().map(|i| surface.blend(accent, i as f64 / 100.0)).find(|c| contrast(faint, *c) >= MIN_CONTRAST).unwrap_or(surface)
}

/// 기본색.
fn default_palette(mode: Mode, dark: bool) -> Palette {
    let c = |v: u32| Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let [key, page_dark, accent_dark, weak_light, weak_dark] = match mode {
        Mode::Focus => [0x2f6b5b, 0x17302a, 0x7fc3a9, 0xeaf1ee, 0x24332f],
        Mode::ShortBreak => [0x84601f, 0x33280f, 0xe0b46a, 0xf4efe5, 0x332e24],
        Mode::LongBreak => [0x674c7d, 0x2a2135, 0xc3a6dc, 0xf1edf4, 0x2e2936],
    }
    .map(c);
    if dark {
        Palette { key_ink: key, page: page_dark, accent: accent_dark, accent_weak: weak_dark }
    } else {
        Palette { key_ink: key, page: key, accent: key, accent_weak: weak_light }
    }
}

/// 지금 모드·테마에서 화면이 쓸 색.
pub fn palette(custom: &CustomColors, mode: Mode, dark: bool) -> Palette {
    let mut p = default_palette(mode, dark);
    let own = custom.get(Target::of_mode(mode));
    if let Some(c) = own {
        p.key_ink = light_page(c);
        p.page = if dark { dark_page(c) } else { p.key_ink };
    }
    if let Some(c) = custom.get(Target::Accent).or(own.map(light_page)) {
        p.accent = accent_for(c, dark);
        p.accent_weak = weak_for(p.accent, dark);
    }
    p
}

/// 설정 화면 견본에 칠할 색: 고른 색이 지금 테마에서 실제로 보일 모습.
pub fn shown(custom: &CustomColors, t: Target, mode: Mode, dark: bool) -> Rgb {
    match t {
        Target::Focus => palette(custom, Mode::Focus, dark).page,
        Target::ShortBreak => palette(custom, Mode::ShortBreak, dark).page,
        Target::LongBreak => palette(custom, Mode::LongBreak, dark).page,
        Target::Accent => palette(custom, mode, dark).accent,
    }
}

/// 설정 화면에 적을 색 값: 고른 색 그대로, 고르지 않았으면 기본(라이트) 색.
pub fn value(custom: &CustomColors, t: Target, mode: Mode) -> Rgb {
    custom.get(t).unwrap_or_else(|| match t {
        Target::Accent => palette(custom, mode, false).accent,
        Target::ShortBreak => default_palette(Mode::ShortBreak, false).key_ink,
        Target::LongBreak => default_palette(Mode::LongBreak, false).key_ink,
        Target::Focus => default_palette(Mode::Focus, false).key_ink,
    })
}

/// 고른 색이 너무 밝아 라이트에서 어둡게 맞췄는지(설정 화면이 알려 준다).
pub fn was_darkened(custom: &CustomColors, t: Target) -> bool {
    custom.get(t).is_some_and(|c| if t == Target::Accent { accent_for(c, false) != c } else { light_page(c) != c })
}
