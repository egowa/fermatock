//! Paints the mode color onto the windows so that the body (Slint) and the title bar and floating-window border (Windows) change
//! in the same frame.
//!
//! - The color comes from one [`Fade`] only. While the colors blend, it takes one step ([`step`]) each time Windows composes the
//!   screen ([`takt_platform::wait_frame`]): it puts the color of that moment into the main window's `Theme` and has it drawn right
//!   away. Right after the body is drawn, the same color is put on the title bar and then on the floating window ([`settle`]).
//!   Because this starts right after a composition, both finish before the next one and appear in the same frame.
//! - The body (GDI) can be drawn on time and still be held back by Windows and shown one frame late. Reading back one pixel of the
//!   window makes Windows hand it over at once.
//! - If the composition has not finished yet, or the drawing is unlikely to finish before the next composition, it waits a little
//!   and then draws ([`drawing_main`]). Even when a frame is skipped the two have the same color. The measurements are in
//!   docs/design.md; the measuring tool is `tools/test_color_sync.py`.
//! - When the blend is complete, the thread that waits for composition ends too. While the color stays the same, nothing is called.
//! - DWM calls are not made while the app state or this module's state is borrowed; they are deferred to the event loop. Windows
//!   may handle the window message that repaints the title bar on the spot, a Slint timer can run during that, and that timer's
//!   `with_app` is silently skipped because the borrows overlap (this is why the startup-complete record went missing in the
//!   system test).

use super::{hwnd_of, slint_color, FloatWindow, MainWindow, Theme};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Timer};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use takt_app::colors::{self, Palette, Rgb};
use takt_app::fade::{self, Fade};
use takt_platform::floating;

struct Paint {
    main: slint::Weak<MainWindow>,
    float: Option<slint::Weak<FloatWindow>>,
    float_hwnd: Option<isize>,
    fade: Fade,
    /// The color put into the main window's `Theme`.
    shown: Palette,
    /// The color painted on the title bar (not repainted if unchanged), and whether this Windows cannot change the color (Windows 10).
    caption: Option<Rgb>,
    caption_off: bool,
    /// The background color put into the floating window's `Theme`, and the color painted on its border.
    float_page: Rgb,
    border: Option<Rgb>,
    /// When drawing of the body started, and how long drawing took recently.
    drawing: Option<Instant>,
    draw_time: Duration,
    /// A new color was put in and the body has not been drawn yet.
    undrawn: bool,
    /// When a color was last put in.
    put_at: Instant,
}

/// Margin left before the next composition. Drawing time varies, and a title bar color appears in a frame only if it was set a
/// little before that composition.
const SPARE: Duration = Duration::from_millis(3);

thread_local! {
    static PAINT: RefCell<Option<Paint>> = const { RefCell::new(None) };
}

/// The id of the composition-wait thread running now (0 if none). A thread whose id no longer matches ends itself.
static PACER: AtomicU32 = AtomicU32::new(0);
/// A step posted to the event loop has not been handled yet (so that steps do not pile up when the screen falls behind).
static QUEUED: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut Paint) -> R) -> Option<R> {
    PAINT.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn init(main: &MainWindow, first: Palette) {
    let mut p = Paint {
        main: main.as_weak(),
        float: None,
        float_hwnd: None,
        fade: Fade::new(first),
        shown: first,
        caption: None,
        caption_off: false,
        float_page: first.page,
        border: None,
        drawing: None,
        draw_time: Duration::from_millis(4),
        undrawn: false,
        put_at: Instant::now(),
    };
    p.put(first);
    PAINT.with(|g| *g.borrow_mut() = Some(p));
}

/// A border slightly lighter than the background, so that the edge of the floating window shows on a dark background too.
fn border_of(page: Rgb) -> Rgb {
    page.blend(colors::WHITE, 0.3)
}

/// The color it ends at (even in the middle of a blend).
pub fn target() -> Option<Palette> {
    with(|p| p.fade.target())
}

/// Changes to this color. Gradually if `smooth` (at once if animations are turned off in Windows).
pub fn set(to: Palette, smooth: bool) {
    let fading = with(|p| {
        if p.fade.target() == to {
            return false;
        }
        if smooth && takt_platform::animations_enabled() {
            p.fade.start(to, Instant::now());
            return true;
        }
        p.fade.jump(to);
        p.put(to);
        if PACER.swap(0, SeqCst) != 0 {
            takt_platform::hurry(false);
        }
        false
    });
    match fading {
        Some(true) => start_pacer(),
        // The title bar is brought in line even when nothing is drawn (minimized). If something is drawn, `drawing_main` gets there first.
        Some(false) => Timer::single_shot(Duration::from_millis(50), catch_up),
        None => {}
    }
}

/// Paints a newly created floating window with the same color too.
pub fn attach_float(w: &FloatWindow) {
    with(|p| {
        p.float = Some(w.as_weak());
        p.float_page = p.shown.page;
        w.global::<Theme>().set_page(slint_color(p.float_page));
    });
}

/// The floating window's handle is known: paint the border before the window is shown.
pub fn float_ready(hwnd: isize) {
    with(|p| {
        if p.float_hwnd.replace(hwnd) != Some(hwnd) {
            p.border = None;
        }
    });
    catch_up();
}

/// The title bar appearance was set again elsewhere (theme): repaint the color.
pub fn redo_caption() {
    with(|p| (p.caption, p.caption_off) = (None, false));
    Timer::single_shot(Duration::ZERO, catch_up);
}

/// The main window is about to be drawn (`RedrawRequested`, received before Slint gets it). If the color has changed, picks a moment
/// that does not collide with composition for the drawing, and brings the title bar in line right after the drawing ([`settle`]).
pub fn drawing_main() {
    let Some((fresh, wait)) = with(|p| (std::mem::take(&mut p.undrawn), p.caption_behind().then_some(p.draw_time))) else { return };
    if let Some(need) = wait {
        takt_platform::avoid_frame_edge(need + SPARE);
        with(|p| p.drawing = Some(Instant::now()));
    }
    if fresh || wait.is_some() {
        Timer::single_shot(Duration::ZERO, settle);
    }
}

/// Slint has just drawn the body. Once everything drawn has been handed over to Windows, the title bar is painted immediately: the
/// shorter the gap between the two, the less often a composition falls in between and shows only one of them. The floating window
/// comes after that.
fn settle() {
    if let Some(Some(h)) = with(|p| p.main.upgrade().filter(|_| p.caption_behind()).and_then(|m| hwnd_of(m.window()))) {
        takt_platform::finish_drawing(h);
    }
    with(|p| {
        if let Some(t) = p.drawing.take() {
            // A longer time is followed at once, a shorter one slowly.
            p.draw_time = t.elapsed().max(p.draw_time * 7 / 8).min(Duration::from_millis(9));
        }
    });
    paint_caption();
    with(|p| p.put_float());
}

/// The floating window is about to be drawn. The border is brought in line right after the drawing.
pub fn drawing_float() {
    if with(|p| p.border != Some(border_of(p.float_page))) == Some(true) {
        Timer::single_shot(Duration::ZERO, || {
            if let Some(Some(h)) = with(|p| p.float_hwnd) {
                takt_platform::finish_drawing(h);
            }
            paint_border();
        });
    }
}

impl Paint {
    /// Puts a new color into `Theme`. If the main window is visible, the floating window gets it after the main window is drawn
    /// ([`settle`]).
    fn put(&mut self, p: Palette) {
        self.shown = p;
        self.put_at = Instant::now();
        self.undrawn = false;
        if let Some(m) = self.main.upgrade() {
            self.undrawn = m.window().is_visible() && !m.window().is_minimized();
            let t = m.global::<Theme>();
            t.set_key_ink(slint_color(p.key_ink));
            t.set_page(slint_color(p.page));
            t.set_accent(slint_color(p.accent));
            t.set_accent_weak(slint_color(p.accent_weak));
            if self.undrawn {
                // Slint schedules drawing on its own beat (a timer), so request the redraw right away instead of waiting.
                m.window().with_winit_window(|w| w.request_redraw());
            }
        }
        if !self.undrawn {
            self.put_float();
        }
    }

    fn put_float(&mut self) {
        if self.float_page == self.shown.page {
            return;
        }
        self.float_page = self.shown.page;
        if let Some(f) = self.float.as_ref().and_then(|f| f.upgrade()) {
            f.global::<Theme>().set_page(slint_color(self.float_page));
            if f.window().is_visible() {
                f.window().with_winit_window(|w| w.request_redraw());
            }
        }
    }

    /// Whether the title bar has a different color from the body.
    fn caption_behind(&self) -> bool {
        self.caption != Some(self.shown.page) && !self.caption_off
    }
}

/// Brings everything in line with the current color without going through drawing (when the window is first shown, while it is
/// minimized). Calls nothing if they already match.
fn catch_up() {
    paint_caption();
    with(|p| p.put_float());
    paint_border();
}

fn paint_caption() {
    let todo = with(|p| {
        let page = p.shown.page;
        let hwnd = p.main.upgrade().filter(|_| p.caption_behind()).and_then(|m| hwnd_of(m.window()))?;
        Some((hwnd, page, p.caption.replace(page).is_none()))
    });
    let Some(Some((h, c, first))) = todo else { return };
    let rgb = (c.0, c.1, c.2);
    if !first {
        takt_platform::set_caption_background(h, rgb);
    } else if takt_platform::set_caption_color(h, Some(rgb), Some((255, 255, 255))) {
        // The title bar buttons become white too (dark appearance)
        takt_platform::set_dark_title_bar(h, true);
    } else {
        // Windows 10 and the like: leave it as the theme (apply_theme) set it.
        with(|p| (p.caption, p.caption_off) = (None, true));
    }
}

fn paint_border() {
    let todo = with(|p| {
        let line = border_of(p.float_page);
        let hwnd = p.float_hwnd.filter(|_| p.border != Some(line))?;
        p.border = Some(line);
        Some((hwnd, line))
    });
    if let Some(Some((h, c))) = todo {
        floating::set_border_color(h, (c.0, c.1, c.2));
    }
}

/// One step: puts the current color in and has it drawn right away.
fn step() {
    let now = Instant::now();
    let done = with(|p| {
        // If the previous color has not been fully drawn yet, skip this frame (but do not wait long when the window is not being drawn).
        if p.undrawn && now.saturating_duration_since(p.put_at) < Duration::from_millis(50) {
            return false;
        }
        let c = p.fade.step(now);
        if c != p.shown {
            p.put(c);
        }
        !p.fade.running()
    });
    if done == Some(true) && PACER.swap(0, SeqCst) != 0 {
        takt_platform::hurry(false);
        Timer::single_shot(Duration::from_millis(50), catch_up);
    }
}

/// A thread that runs only while the colors blend: it calls [`step`] each time the screen is composed.
fn start_pacer() {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    if PACER.load(SeqCst) == 0 {
        let id = NEXT.fetch_add(1, SeqCst).max(1);
        PACER.store(id, SeqCst);
        // Even when another program is using all of the CPU, draw on time while the colors blend.
        takt_platform::hurry(true);
        QUEUED.store(false, SeqCst);
        let spawned = std::thread::Builder::new().name("takt-fade".into()).spawn(move || {
            takt_platform::hurry(true);
            while PACER.load(SeqCst) == id {
                takt_platform::wait_frame();
                if PACER.load(SeqCst) == id && !QUEUED.swap(true, SeqCst) {
                    let _ = slint::invoke_from_event_loop(|| {
                        QUEUED.store(false, SeqCst);
                        step();
                    });
                }
            }
        });
        if spawned.is_err() {
            PACER.store(0, SeqCst);
            takt_platform::hurry(false);
        }
    }
    // Even if the display turns off and composition stops, the blend still reaches the final color.
    Timer::single_shot(fade::LENGTH + Duration::from_millis(100), || {
        if with(|p| p.fade.due(Instant::now())) == Some(true) {
            step();
        }
    });
}
