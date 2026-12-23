//! Mode colors and the accent color (user-defined colors). The four colors the interface uses ([`Palette`]) are decided here.
//!
//! - The user chooses four colors: the backgrounds of focus, short break and long break ("window background = mode color")
//!   and the accent color (check marks, the selected task, accent buttons). When no accent color is chosen, it follows the mode color.
//! - A chosen color is stored as it is. When drawing, the hue is kept and only the lightness is adjusted until text is readable
//!   (WCAG contrast of at least 4.5:1). So white text is readable even on a very light color, and in the dark theme the color
//!   becomes a dark background of the same hue.
//! - A color that is not chosen keeps its default. The contrast table is in docs/design.md.

use takt_core::lang::{msg, Msg};
use takt_core::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const WHITE: Rgb = Rgb(255, 255, 255);
/// Face of the start button in the dark theme (key-face in `ui/theme.slint`).
const KEY_FACE_DARK: Rgb = Rgb(0xee, 0xf0, 0xec);
/// The same values as the card background, faint text and text on the accent color (surface, faint, on-accent in `ui/theme.slint`).
const SURFACE: [Rgb; 2] = [WHITE, Rgb(0x1f, 0x23, 0x27)];
const FAINT: [Rgb; 2] = [Rgb(0x5f, 0x67, 0x6f), Rgb(0x95, 0x9e, 0xa7)];
const ON_ACCENT_DARK: Rgb = Rgb(0x15, 0x18, 0x1b);
/// Minimum contrast for text.
pub const MIN_CONTRAST: f64 = 4.5;

/// One of the colors the user can choose.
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

/// The colors the user chose. `None` means the default color.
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

/// Color swatches on the Settings screen (the screen reader reads the names). Text is readable on all of them without adjusting the
/// lightness.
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

/// The colors the interface uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Start button text (the mode color of the light theme; the same color in the dark theme).
    pub key_ink: Rgb,
    /// Window background, title bar and floating timer.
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

    /// This color with `top` laid over it at opacity `alpha`.
    pub fn blend(self, top: Rgb, alpha: f64) -> Rgb {
        let f = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * alpha).round() as u8;
        Rgb(f(self.0, top.0), f(self.1, top.1), f(self.2, top.2))
    }

    /// Hue (0 to 360), saturation (0 to 1), lightness (0 to 1).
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

/// WCAG 2 contrast ratio (1 to 21).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Face of the "Reset" button: 18% white over the timer panel (14% black) over the background (panel, key2-face in `ui/theme.slint`).
pub fn key2_face(page: Rgb) -> Rgb {
    page.blend(Rgb(0, 0, 0), 36.0 / 255.0).blend(WHITE, 46.0 / 255.0)
}

/// Face of the "Add" button in the light theme: 10% white over the background (key-add-face in `ui/theme.slint`). The dark theme is
/// dark enough to keep 18%. The lip (28% black) shows through under the face, so the spot where the text sits is in fact darker than
/// this. The brightest spot (the top, where there is no lip) is what counts here.
pub fn add_face(page: Rgb, dark: bool) -> Rgb {
    page.blend(WHITE, if dark { 46.0 } else { 26.0 } / 255.0)
}

/// Whether all text is readable when this color is the window background: white text, 88% white text, and the text of the Reset and
/// "Add" buttons (all at least 4.5:1).
pub fn page_is_readable(c: Rgb) -> bool {
    contrast(WHITE, key2_face(c)) >= MIN_CONTRAST
        && contrast(WHITE, add_face(c, false)) >= MIN_CONTRAST
        && contrast(c.blend(WHITE, 224.0 / 255.0), c) >= MIN_CONTRAST
}

/// The first color that passes `ok` while the lightness moves by `step`. A color that already passes is returned as it is.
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

/// Mode color of the light theme (also the start button's text color: it must be readable on the white button of the light theme and
/// on the pale button of the dark theme).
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
        // About as light as the default accent colors (7.4 to 8.2:1). A very saturated color gets less saturation so that it does not
        // glare like a neon color.
        shift_until(Rgb::from_hsl(h, s.min(0.65), l), 0.005, |c| contrast(c, SURFACE[1]) >= 7.0 && contrast(c, ON_ACCENT_DARK) >= MIN_CONTRAST)
    } else {
        shift_until(c, -0.005, |c| contrast(c, WHITE) >= MIN_CONTRAST)
    }
}

/// Pale background of the selected task row. The faint text on it must be readable too.
fn weak_for(accent: Rgb, dark: bool) -> Rgb {
    let (surface, faint) = (SURFACE[dark as usize], FAINT[dark as usize]);
    (0..=10).rev().map(|i| surface.blend(accent, i as f64 / 100.0)).find(|c| contrast(faint, *c) >= MIN_CONTRAST).unwrap_or(surface)
}

/// Default colors.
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

/// The colors the interface uses in the current mode and theme.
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

/// Color to paint on a Settings swatch: how the chosen color really looks in the current theme.
pub fn shown(custom: &CustomColors, t: Target, mode: Mode, dark: bool) -> Rgb {
    match t {
        Target::Focus => palette(custom, Mode::Focus, dark).page,
        Target::ShortBreak => palette(custom, Mode::ShortBreak, dark).page,
        Target::LongBreak => palette(custom, Mode::LongBreak, dark).page,
        Target::Accent => palette(custom, mode, dark).accent,
    }
}

/// Color code to show on the Settings screen: the chosen color as it is, or the default (light) color when none is chosen.
pub fn value(custom: &CustomColors, t: Target, mode: Mode) -> Rgb {
    custom.get(t).unwrap_or_else(|| match t {
        Target::Accent => palette(custom, mode, false).accent,
        Target::ShortBreak => default_palette(Mode::ShortBreak, false).key_ink,
        Target::LongBreak => default_palette(Mode::LongBreak, false).key_ink,
        Target::Focus => default_palette(Mode::Focus, false).key_ink,
    })
}

/// Whether the chosen color was too light and was darkened for the light theme (the Settings screen says so).
pub fn was_darkened(custom: &CustomColors, t: Target) -> bool {
    custom.get(t).is_some_and(|c| if t == Target::Accent { accent_for(c, false) != c } else { light_page(c) != c })
}
