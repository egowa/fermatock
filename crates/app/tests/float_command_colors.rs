//! Calculations that do not depend on the interface: floating window placement, command parsing, colors and contrast.

use takt_app::colors::{self, contrast, page_is_readable, CustomColors, Rgb, Target, PRESETS, WHITE};
use takt_app::command::{fill, hangul_to_keys, parse, suggestions, Command, COMMANDS};
use takt_app::float::{place, pull_in, size_at, FloatPlace};
use takt_core::Mode;
use takt_platform::floating::{Monitor, Rect};

fn mon(l: i32, t: i32, r: i32, b: i32, dpi: u32, primary: bool) -> Monitor {
    // The taskbar is the bottom 48 logical px
    Monitor { bounds: Rect::new(l, t, r, b), work: Rect::new(l, t, r, b - 48 * dpi as i32 / 96), dpi, primary }
}

fn inside(r: Rect, m: &Monitor) -> bool {
    r.left >= m.bounds.left && r.top >= m.bounds.top && r.right <= m.bounds.right && r.bottom <= m.bounds.bottom
}

// ---------- Floating window placement ----------

#[test]
fn float_default_place_fits_every_scale() {
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let m = [mon(0, 0, 3840, 2160, dpi, true)];
        let (x, y) = place(None, &m).unwrap();
        let (w, h) = size_at(dpi);
        assert!(x + w <= m[0].work.right && y + h <= m[0].work.bottom, "display scaling {} dpi: does not overlap the taskbar", dpi);
        assert!(x > 1920 && y > 1080, "bottom right");
    }
    assert_eq!(size_at(192), (256, 96), "twice the size at 200%");
}

#[test]
fn float_place_is_kept_exactly_when_monitor_is_the_same() {
    // A secondary monitor placed on the left (negative coordinates), with a different display scaling
    let ms = [mon(0, 0, 3840, 2160, 192, true), mon(-1920, 200, 0, 1280, 96, false)];
    let w = Rect::at(-1500, 400, 128, 48);
    let p = FloatPlace::of(w, &ms).unwrap();
    assert_eq!(p.monitor, ms[1].bounds);
    assert_eq!(FloatPlace::parse(&p.to_setting()), Some(p), "the same after saving and reading back");
    assert_eq!(place(Some(p), &ms), Some((-1500, 400)));
    // One placed across two monitors also stays where it is if all of it is visible on screen
    let across = FloatPlace { x: -60, y: 500, monitor: ms[1].bounds };
    assert_eq!(place(Some(across), &ms), Some((-60, 500)));
}

#[test]
fn float_comes_back_when_its_monitor_is_gone() {
    let laptop = mon(0, 0, 1920, 1080, 96, true);
    let big = mon(1920, 0, 5760, 2160, 192, false);
    // A spot 40 and 60 away from the bottom right of the big monitor
    let p = FloatPlace { x: 5760 - 256 - 40, y: 2160 - 96 - 60, monitor: big.bounds };
    assert_eq!(place(Some(p), &[laptop, big]), Some((p.x, p.y)));
    let (x, y) = place(Some(p), &[laptop]).unwrap();
    let (w, h) = size_at(96);
    let r = Rect::at(x, y, w, h);
    assert!(inside(r, &laptop), "{:?}", r);
    assert!(x > 960 && y > 540, "placed in the same corner (bottom right): {:?}", r);
    assert_eq!(place(Some(p), &[laptop, big]), Some((p.x, p.y)), "back in place when the monitor returns");
}

#[test]
fn float_follows_resolution_change_and_never_leaves_the_screen() {
    let before = mon(0, 0, 3840, 2160, 192, true);
    let after = mon(0, 0, 1280, 720, 96, true);
    for (x, y) in [(0, 0), (3584, 0), (0, 2064), (3584, 2064), (1800, 1000)] {
        let p = FloatPlace { x, y, monitor: before.bounds };
        let (nx, ny) = place(Some(p), &[after]).unwrap();
        assert!(inside(Rect::at(nx, ny, 128, 48), &after), "{:?} → {:?}", (x, y), (nx, ny));
    }
    // Broken values, very distant values
    let far = FloatPlace { x: 99_999, y: -99_999, monitor: before.bounds };
    let (x, y) = place(Some(far), &[before]).unwrap();
    assert!(inside(Rect::at(x, y, 256, 96), &before));
    assert_eq!(place(None, &[]), None, "does not move when the monitors cannot be read");
    for bad in ["", "1,2,3", "a,b,c,d,e,f", "1,2,10,10,5,5", "1,2,3,4,5,6,7"] {
        assert_eq!(FloatPlace::parse(bad), None, "{:?}", bad);
    }
}

#[test]
fn float_dropped_partly_outside_is_pulled_in() {
    let ms = [mon(0, 0, 1920, 1080, 96, true), mon(1920, 300, 3840, 1380, 96, false)];
    assert_eq!(pull_in(Rect::at(-50, 1060, 128, 48), &ms), (0, 1032));
    assert_eq!(pull_in(Rect::at(500, 1040, 128, 40), &ms), (500, 1040), "placing it over the taskbar is not prevented");
    // Half in the empty area where the heights of the two monitors do not line up
    let (x, y) = pull_in(Rect::at(1880, 100, 128, 48), &ms);
    assert!(inside(Rect::at(x, y, 128, 48), &ms[0]));
}

// ---------- Commands ----------

#[test]
fn command_parse_all_seven() {
    let ok = |s: &str| parse(s).unwrap_or_else(|e| panic!("{}: {}", s, e));
    assert_eq!(ok(":timer 5"), Some(Command::Timer(5)));
    assert_eq!(ok(":timer 180"), Some(Command::Timer(180)));
    assert_eq!(ok("  TIMER   7분 "), Some(Command::Timer(7)));
    assert_eq!(ok(":add 메일 답장 보내기"), Some(Command::Add("메일 답장 보내기".into())));
    assert_eq!(ok(":start"), Some(Command::Start));
    assert_eq!(ok(":stop"), Some(Command::Stop));
    assert_eq!(ok(":reset"), Some(Command::Reset));
    assert_eq!(ok(":settings"), Some(Command::Settings));
    assert_eq!(ok(":quit"), Some(Command::Quit));
    assert_eq!(ok(""), None);
    assert_eq!(ok(" : "), None);
}

#[test]
fn command_short_names_and_errors() {
    assert_eq!(parse(":q"), Ok(Some(Command::Quit)));
    assert_eq!(parse(":t 5"), Ok(Some(Command::Timer(5))));
    assert_eq!(parse(":r"), Ok(Some(Command::Reset)));
    assert_eq!(parse(":se"), Ok(Some(Command::Settings)));
    assert!(parse(":s").unwrap_err().contains(":start, :stop, :settings"), "an ambiguous name does not run");
    assert!(parse(":st").unwrap_err().contains(":start, :stop"));
    for bad in [":timer", ":timer 0", ":timer 181", ":timer -5", ":timer 1.5", ":timer 다섯", ":add", ":add   ", ":foo", ":start 5", ":quit now"] {
        assert!(parse(bad).is_err(), "{}", bad);
    }
}

#[test]
fn command_typed_in_hangul_state() {
    assert_eq!(hangul_to_keys("샤ㅡㄷㄱ"), "timer");
    assert_eq!(parse(":샤ㅡㄷㄱ 5"), Ok(Some(Command::Timer(5))));
    // A command as it comes out when typed with Hangul input on (two-set composition) → the same command. The title is not changed.
    assert_eq!(parse(":ㅁㅇㅇ 보고서 쓰기"), Ok(Some(Command::Add("보고서 쓰기".into()))));
    assert_eq!(parse(":벼ㅑㅅ"), Ok(Some(Command::Quit)));
    assert_eq!(parse(":ㄴㅅㅁㄳ"), Ok(Some(Command::Start)));
    assert_eq!(parse(":ㄴ새ㅔ"), Ok(Some(Command::Stop)));
    assert_eq!(parse(":ㄱㄷㄴㄷㅅ"), Ok(Some(Command::Reset)));
    assert_eq!(parse(":ㄴㄷㅅ샤ㅜㅎㄴ"), Ok(Some(Command::Settings)));
}

#[test]
fn command_suggestions_and_fill() {
    assert_eq!(suggestions("").len(), COMMANDS.len());
    assert_eq!(suggestions(":s").iter().map(|s| s.name).collect::<Vec<_>>(), ["start", "stop", "settings"]);
    assert_eq!(suggestions(":timer 5").len(), 1);
    assert!(suggestions(":xyz").is_empty());
    assert_eq!(fill(suggestions(":t")[0], ":t"), ":timer ");
    assert_eq!(fill(suggestions(":t 5")[0], ":t 5"), ":timer 5");
    assert_eq!(fill(suggestions(":q")[0], ":q"), ":quit");
    // Everything shown in the list really parses
    for c in COMMANDS {
        let line = format!(":{} {}", c.name, if c.arg.is_none() { "" } else { "5" });
        assert!(matches!(parse(&line), Ok(Some(_))), "{}", line);
    }
}

// ---------- Colors ----------

const MODES: [Mode; 3] = [Mode::Focus, Mode::ShortBreak, Mode::LongBreak];

#[test]
fn colors_default_is_mode_color_design() {
    let hex = |m, d| {
        let p = colors::palette(&CustomColors::default(), m, d);
        [p.key_ink, p.page, p.accent, p.accent_weak].map(Rgb::hex)
    };
    assert_eq!(hex(Mode::Focus, false), ["#2f6b5b", "#2f6b5b", "#2f6b5b", "#eaf1ee"]);
    assert_eq!(hex(Mode::ShortBreak, false), ["#84601f", "#84601f", "#84601f", "#f4efe5"]);
    assert_eq!(hex(Mode::LongBreak, false), ["#674c7d", "#674c7d", "#674c7d", "#f1edf4"]);
    assert_eq!(hex(Mode::Focus, true), ["#2f6b5b", "#17302a", "#7fc3a9", "#24332f"]);
    assert_eq!(hex(Mode::ShortBreak, true), ["#84601f", "#33280f", "#e0b46a", "#332e24"]);
    assert_eq!(hex(Mode::LongBreak, true), ["#674c7d", "#2a2135", "#c3a6dc", "#2e2936"]);
}

/// Whether the contrast is at least 4.5:1 at every place where text sits in the interface.
fn check_readable(p: &colors::Palette, dark: bool, ctx: &str) {
    let ok = |a: Rgb, b: Rgb, what: &str| {
        let c = contrast(a, b);
        assert!(c >= 4.5, "{} {}: {:.2} ({} / {})", ctx, what, c, a.hex(), b.hex());
    };
    let c = |s: &str| Rgb::parse(s).unwrap();
    let (face, surface, faint, on_accent) =
        if dark { ("#eef0ec", "#1f2327", "#959ea7", "#15181b") } else { ("#ffffff", "#ffffff", "#5f676f", "#ffffff") };
    ok(WHITE, p.page, "white text / background");
    ok(p.page.blend(WHITE, 224.0 / 255.0), p.page, "dimmed white text / background");
    ok(WHITE, colors::key2_face(p.page), "white text / Reset button");
    ok(WHITE, colors::add_face(p.page, dark), "white text / Add button");
    ok(WHITE, p.page.blend(WHITE, if dark { 64.0 } else { 8.0 } / 255.0), "white text / Add button (hovered)");
    ok(p.key_ink, c(face), "Start button text");
    ok(p.accent, c(surface), "accent / card");
    ok(c(on_accent), p.accent, "check mark / accent");
    ok(c(faint), p.accent_weak, "faint text / selected row");
}

#[test]
fn colors_any_choice_stays_readable() {
    for m in MODES {
        for dark in [false, true] {
            check_readable(&colors::palette(&CustomColors::default(), m, dark), dark, "default");
        }
    }
    // Sample the RGB cube evenly (9×9×9 = 729 colors) as the background and the accent. Includes white, black and neon colors.
    let steps = [0u8, 32, 64, 96, 128, 160, 192, 224, 255];
    for r in steps {
        for g in steps {
            for b in steps {
                let c = Rgb(r, g, b);
                let mut both = CustomColors::default();
                both.set(Target::Focus, Some(c));
                let page_only = both;
                both.set(Target::Accent, Some(Rgb(b, r, g)));
                for (set, name) in [(page_only, "background only"), (both, "both")] {
                    for dark in [false, true] {
                        check_readable(&colors::palette(&set, Mode::Focus, dark), dark, &format!("{} {} dark={}", name, c.hex(), dark));
                    }
                }
            }
        }
    }
}

#[test]
fn colors_presets_need_no_adjustment_and_keep_the_chosen_value() {
    for (name, c) in PRESETS {
        assert!(page_is_readable(*c), "{:?}", name);
        for t in Target::ALL {
            let mut set = CustomColors::default();
            set.set(t, Some(*c));
            assert!(!colors::was_darkened(&set, t), "{:?} {:?}", name, t);
            assert_eq!(colors::value(&set, t, Mode::Focus), *c);
        }
    }
}

#[test]
fn colors_targets_are_independent_and_accent_follows_mode_color() {
    let red = Rgb::parse("#94 4935".replace(' ', "").as_str()).unwrap();
    let mut set = CustomColors::default();
    set.set(Target::ShortBreak, Some(red));
    let d = CustomColors::default();
    assert_eq!(colors::palette(&set, Mode::Focus, false), colors::palette(&d, Mode::Focus, false), "other modes stay the same");
    let p = colors::palette(&set, Mode::ShortBreak, false);
    assert_eq!((p.page, p.accent), (red, red), "with no accent color chosen, it follows the mode color");
    set.set(Target::Accent, Some(Rgb(0x2f, 0x5f, 0x96)));
    for m in MODES {
        assert_eq!(colors::palette(&set, m, false).accent, Rgb(0x2f, 0x5f, 0x96), "the accent color applies to every mode");
    }
    assert_eq!(colors::palette(&set, Mode::ShortBreak, false).page, red, "the accent color does not change the background");
    // The dark background is dark and keeps its hue
    let dark = colors::palette(&set, Mode::ShortBreak, true).page;
    assert!(contrast(WHITE, dark) > 10.0 && dark.0 > dark.1 && dark.0 > dark.2, "{}", dark.hex());
    // A color that is too bright is drawn darker and the user is told. The saved value stays the same.
    let mut bright = CustomColors::default();
    bright.set(Target::Focus, Rgb::parse("ff0"));
    assert!(colors::was_darkened(&bright, Target::Focus));
    assert_eq!(colors::value(&bright, Target::Focus, Mode::Focus).hex(), "#ffff00");
}

#[test]
fn colors_hex_parse() {
    assert_eq!(Rgb::parse(" #2F6b5B "), Some(Rgb(0x2f, 0x6b, 0x5b)));
    assert_eq!(Rgb::parse("abc"), Some(Rgb(0xaa, 0xbb, 0xcc)));
    for bad in ["", "#", "#12345", "#1234567", "빨강", "#gggggg", "+12345"] {
        assert_eq!(Rgb::parse(bad), None, "{:?}", bad);
    }
}
