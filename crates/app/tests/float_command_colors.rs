//! 6단계의 화면과 무관한 계산: 플로팅 자리(6-1), 명령어 해석(6-2), 색과 대비(6-3).

use takt_app::colors::{self, contrast, page_is_readable, CustomColors, Rgb, Target, PRESETS, WHITE};
use takt_app::command::{fill, hangul_to_keys, parse, suggestions, Command, COMMANDS};
use takt_app::float::{place, pull_in, size_at, FloatPlace};
use takt_core::Mode;
use takt_platform::floating::{Monitor, Rect};

fn mon(l: i32, t: i32, r: i32, b: i32, dpi: u32, primary: bool) -> Monitor {
    // 작업 표시줄은 아래 48 논리 px
    Monitor { bounds: Rect::new(l, t, r, b), work: Rect::new(l, t, r, b - 48 * dpi as i32 / 96), dpi, primary }
}

fn inside(r: Rect, m: &Monitor) -> bool {
    r.left >= m.bounds.left && r.top >= m.bounds.top && r.right <= m.bounds.right && r.bottom <= m.bounds.bottom
}

// ---------- 6-1 플로팅 자리 ----------

#[test]
fn float_default_place_fits_every_scale() {
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let m = [mon(0, 0, 3840, 2160, dpi, true)];
        let (x, y) = place(None, &m).unwrap();
        let (w, h) = size_at(dpi);
        assert!(x + w <= m[0].work.right && y + h <= m[0].work.bottom, "배율 {}: 작업 표시줄에 걸리지 않음", dpi);
        assert!(x > 1920 && y > 1080, "오른쪽 아래");
    }
    assert_eq!(size_at(192), (256, 96), "200%에서는 두 배(04 문서 5절)");
}

#[test]
fn float_place_is_kept_exactly_when_monitor_is_the_same() {
    // 왼쪽(음수 좌표)에 둔 보조 모니터, 배율이 다름
    let ms = [mon(0, 0, 3840, 2160, 192, true), mon(-1920, 200, 0, 1280, 96, false)];
    let w = Rect::at(-1500, 400, 128, 48);
    let p = FloatPlace::of(w, &ms).unwrap();
    assert_eq!(p.monitor, ms[1].bounds);
    assert_eq!(FloatPlace::parse(&p.to_setting()), Some(p), "저장했다 읽어도 같음");
    assert_eq!(place(Some(p), &ms), Some((-1500, 400)));
    // 두 모니터에 걸쳐 둔 것도 화면에 다 보이면 그대로
    let across = FloatPlace { x: -60, y: 500, monitor: ms[1].bounds };
    assert_eq!(place(Some(across), &ms), Some((-60, 500)));
}

#[test]
fn float_comes_back_when_its_monitor_is_gone() {
    let laptop = mon(0, 0, 1920, 1080, 96, true);
    let big = mon(1920, 0, 5760, 2160, 192, false);
    // 큰 모니터 오른쪽 아래에서 40, 60 떨어진 자리
    let p = FloatPlace { x: 5760 - 256 - 40, y: 2160 - 96 - 60, monitor: big.bounds };
    assert_eq!(place(Some(p), &[laptop, big]), Some((p.x, p.y)));
    let (x, y) = place(Some(p), &[laptop]).unwrap();
    let (w, h) = size_at(96);
    let r = Rect::at(x, y, w, h);
    assert!(inside(r, &laptop), "{:?}", r);
    assert!(x > 960 && y > 540, "같은 구석(오른쪽 아래)에 둔다: {:?}", r);
    assert_eq!(place(Some(p), &[laptop, big]), Some((p.x, p.y)), "모니터가 돌아오면 제자리");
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
    // 망가진 값, 아주 먼 값
    let far = FloatPlace { x: 99_999, y: -99_999, monitor: before.bounds };
    let (x, y) = place(Some(far), &[before]).unwrap();
    assert!(inside(Rect::at(x, y, 256, 96), &before));
    assert_eq!(place(None, &[]), None, "모니터를 못 읽으면 옮기지 않는다");
    for bad in ["", "1,2,3", "a,b,c,d,e,f", "1,2,10,10,5,5", "1,2,3,4,5,6,7"] {
        assert_eq!(FloatPlace::parse(bad), None, "{:?}", bad);
    }
}

#[test]
fn float_dropped_partly_outside_is_pulled_in() {
    let ms = [mon(0, 0, 1920, 1080, 96, true), mon(1920, 300, 3840, 1380, 96, false)];
    assert_eq!(pull_in(Rect::at(-50, 1060, 128, 48), &ms), (0, 1032));
    assert_eq!(pull_in(Rect::at(500, 1040, 128, 40), &ms), (500, 1040), "작업 표시줄 위는 막지 않음");
    // 두 모니터 높이가 어긋난 빈 곳에 반쯤 걸침
    let (x, y) = pull_in(Rect::at(1880, 100, 128, 48), &ms);
    assert!(inside(Rect::at(x, y, 128, 48), &ms[0]));
}

// ---------- 6-2 명령어 ----------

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
    assert!(parse(":s").unwrap_err().contains(":start, :stop, :settings"), "겹치면 실행하지 않는다");
    assert!(parse(":st").unwrap_err().contains(":start, :stop"));
    for bad in [":timer", ":timer 0", ":timer 181", ":timer -5", ":timer 1.5", ":timer 다섯", ":add", ":add   ", ":foo", ":start 5", ":quit now"] {
        assert!(parse(bad).is_err(), "{}", bad);
    }
}

#[test]
fn command_typed_in_hangul_state() {
    assert_eq!(hangul_to_keys("샤ㅡㄷㄱ"), "timer");
    assert_eq!(parse(":샤ㅡㄷㄱ 5"), Ok(Some(Command::Timer(5))));
    // 명령을 한글 입력 상태에서 친 모양(두벌식 조합) → 같은 명령. 제목은 바꾸지 않는다.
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
    // 목록에 보이는 것은 모두 실제로 해석된다
    for c in COMMANDS {
        let line = format!(":{} {}", c.name, if c.arg.is_none() { "" } else { "5" });
        assert!(matches!(parse(&line), Ok(Some(_))), "{}", line);
    }
}

// ---------- 6-3 색 ----------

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

/// 화면에서 글자가 놓이는 자리마다 4.5:1 이상인지.
fn check_readable(p: &colors::Palette, dark: bool, ctx: &str) {
    let ok = |a: Rgb, b: Rgb, what: &str| {
        let c = contrast(a, b);
        assert!(c >= 4.5, "{} {}: {:.2} ({} / {})", ctx, what, c, a.hex(), b.hex());
    };
    let c = |s: &str| Rgb::parse(s).unwrap();
    let (face, surface, faint, on_accent) =
        if dark { ("#eef0ec", "#1f2327", "#959ea7", "#15181b") } else { ("#ffffff", "#ffffff", "#5f676f", "#ffffff") };
    ok(WHITE, p.page, "흰 글자 / 바탕");
    ok(p.page.blend(WHITE, 224.0 / 255.0), p.page, "옅은 흰 글자 / 바탕");
    ok(WHITE, colors::key2_face(p.page), "흰 글자 / 초기화 단추");
    ok(WHITE, colors::add_face(p.page, dark), "흰 글자 / 추가 단추");
    ok(WHITE, p.page.blend(WHITE, if dark { 64.0 } else { 8.0 } / 255.0), "흰 글자 / 추가 단추(올렸을 때)");
    ok(p.key_ink, c(face), "시작 단추 글자");
    ok(p.accent, c(surface), "강조 / 카드");
    ok(c(on_accent), p.accent, "체크 표시 / 강조");
    ok(c(faint), p.accent_weak, "흐린 글자 / 고른 줄");
}

#[test]
fn colors_any_choice_stays_readable() {
    for m in MODES {
        for dark in [false, true] {
            check_readable(&colors::palette(&CustomColors::default(), m, dark), dark, "기본");
        }
    }
    // RGB 정육면체를 고르게(9×9×9 = 729색) 배경과 강조에 넣어 본다. 흰색·검정·형광색 포함.
    let steps = [0u8, 32, 64, 96, 128, 160, 192, 224, 255];
    for r in steps {
        for g in steps {
            for b in steps {
                let c = Rgb(r, g, b);
                let mut both = CustomColors::default();
                both.set(Target::Focus, Some(c));
                let page_only = both;
                both.set(Target::Accent, Some(Rgb(b, r, g)));
                for (set, name) in [(page_only, "배경만"), (both, "둘 다")] {
                    for dark in [false, true] {
                        check_readable(&colors::palette(&set, Mode::Focus, dark), dark, &format!("{} {} 다크={}", name, c.hex(), dark));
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
    assert_eq!(colors::palette(&set, Mode::Focus, false), colors::palette(&d, Mode::Focus, false), "다른 모드는 그대로");
    let p = colors::palette(&set, Mode::ShortBreak, false);
    assert_eq!((p.page, p.accent), (red, red), "강조색을 고르지 않으면 모드 색을 따라간다");
    set.set(Target::Accent, Some(Rgb(0x2f, 0x5f, 0x96)));
    for m in MODES {
        assert_eq!(colors::palette(&set, m, false).accent, Rgb(0x2f, 0x5f, 0x96), "강조색은 모든 모드에");
    }
    assert_eq!(colors::palette(&set, Mode::ShortBreak, false).page, red, "강조색은 바탕을 바꾸지 않는다");
    // 다크 바탕은 어둡고 색조가 남는다
    let dark = colors::palette(&set, Mode::ShortBreak, true).page;
    assert!(contrast(WHITE, dark) > 10.0 && dark.0 > dark.1 && dark.0 > dark.2, "{}", dark.hex());
    // 너무 밝은 색은 어둡게 그리고 알려 준다. 저장 값은 그대로.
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
