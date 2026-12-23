//! 모드 색을 창에 칠한다: 본문(Slint)과 제목 표시줄·플로팅 테두리(Windows)가 같은 화면 갱신에서 바뀌게.
//!
//! - 색은 [`Fade`] 하나에서만 나온다. 색이 섞이는 동안 Windows가 화면을 한 번 합성할 때마다([`takt_platform::wait_frame`])
//!   한 걸음씩 간다([`step`]): 메인 창의 `Theme`에 그때의 색을 넣고 바로 그리게 한다. 본문을 그린 직후에 같은 색을 제목
//!   표시줄에, 이어서 플로팅 창에 넣는다([`settle`]). 합성 직후에 시작하므로 둘 다 다음 합성 전에 끝나 같은 장면에 나온다.
//! - 본문(GDI)은 제때 그려도 Windows가 모아 두었다가 한 장면 늦게 낼 때가 있다. 창의 한 점을 되읽어 바로 넘기게 한다.
//! - 합성이 아직 안 끝났거나 다음 합성 전에 못 끝낼 것 같으면 조금 기다렸다 그린다([`drawing_main`]). 한 장면을 건너뛰어도 둘은
//!   같은 색이다. 잰 값은 docs/08 문서 5절, 재는 도구는 `tools/test_color_sync.py`.
//! - 다 섞이면 합성을 기다리던 스레드도 끝난다. 색이 그대로인 동안에는 아무것도 부르지 않는다.
//! - DWM 호출은 앱 상태나 이 모듈의 상태를 빌린 채 하지 않고 이벤트 루프에 미룬다: 제목 표시줄을 다시 칠하는 창 메시지를
//!   Windows가 그 자리에서 처리하면서 Slint 타이머가 돌 수 있고, 그 타이머의 `with_app`은 빌림이 겹쳐 조용히 건너뛰어진다
//!   (시스템 시험에서 기동 완료 기록이 빠졌던 원인).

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
    /// 메인 창의 `Theme`에 넣은 색.
    shown: Palette,
    /// 제목 표시줄에 칠한 색(같으면 다시 하지 않음)과, 색을 못 바꾸는 Windows인지(Windows 10).
    caption: Option<Rgb>,
    caption_off: bool,
    /// 플로팅 창의 `Theme`에 넣은 바탕색과 테두리에 칠한 색.
    float_page: Rgb,
    border: Option<Rgb>,
    /// 본문을 그리기 시작한 때와, 최근에 그리는 데 걸린 시간.
    drawing: Option<Instant>,
    draw_time: Duration,
    /// 새 색을 넣고 아직 본문을 그리지 않았다.
    undrawn: bool,
    /// 마지막으로 색을 넣은 때.
    put_at: Instant,
}

/// 다음 합성까지 남겨 두는 여유. 그리는 시간은 들쭉날쭉하고, 제목 표시줄 색은 합성 조금 전에 넣은 것까지만 그 장면에 나온다.
const SPARE: Duration = Duration::from_millis(3);

thread_local! {
    static PAINT: RefCell<Option<Paint>> = const { RefCell::new(None) };
}

/// 지금 도는 합성 대기 스레드의 번호(0이면 없음). 번호가 달라진 스레드는 스스로 끝난다.
static PACER: AtomicU32 = AtomicU32::new(0);
/// 이벤트 루프에 넣은 걸음이 아직 처리되지 않았다(화면이 밀릴 때 쌓지 않게).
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

/// 어두운 바탕 위에서도 플로팅 창 끝이 보이게, 바탕보다 조금 밝은 테두리.
fn border_of(page: Rgb) -> Rgb {
    page.blend(colors::WHITE, 0.3)
}

/// 마지막에 이를 색(섞이는 중이어도).
pub fn target() -> Option<Palette> {
    with(|p| p.fade.target())
}

/// 이 색으로 바꾼다. `smooth`면 서서히(Windows에서 애니메이션을 껐으면 바로).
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
        // 그리기가 없어도(최소화) 제목 표시줄은 맞춘다. 그리면 `drawing_main`이 먼저 한다.
        Some(false) => Timer::single_shot(Duration::from_millis(50), catch_up),
        None => {}
    }
}

/// 새로 만든 플로팅 창에도 같은 색을 칠한다.
pub fn attach_float(w: &FloatWindow) {
    with(|p| {
        p.float = Some(w.as_weak());
        p.float_page = p.shown.page;
        w.global::<Theme>().set_page(slint_color(p.float_page));
    });
}

/// 플로팅 창의 핸들이 정해졌다: 보이기 전에 테두리를 칠한다.
pub fn float_ready(hwnd: isize) {
    with(|p| {
        if p.float_hwnd.replace(hwnd) != Some(hwnd) {
            p.border = None;
        }
    });
    catch_up();
}

/// 다른 곳에서 제목 표시줄 모양을 다시 정했다(테마): 색을 다시 칠한다.
pub fn redo_caption() {
    with(|p| (p.caption, p.caption_off) = (None, false));
    Timer::single_shot(Duration::ZERO, catch_up);
}

/// 메인 창이 곧 그려진다(`RedrawRequested`, Slint보다 먼저 받는다). 색이 바뀌었으면 합성과 겹치지 않을 때를 골라 그리게
/// 하고, 그린 직후([`settle`])에 제목 표시줄을 맞춘다.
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

/// Slint가 본문을 막 그렸다. 그린 것을 Windows에 다 넘긴 뒤 바로 이어서 제목 표시줄을 칠한다: 두 일 사이의 틈이 짧을수록
/// 그 사이에 합성이 끼어 한쪽만 나오는 일이 드물다. 플로팅 창은 그다음이다.
fn settle() {
    if let Some(Some(h)) = with(|p| p.main.upgrade().filter(|_| p.caption_behind()).and_then(|m| hwnd_of(m.window()))) {
        takt_platform::finish_drawing(h);
    }
    with(|p| {
        if let Some(t) = p.drawing.take() {
            // 오래 걸린 것은 바로, 짧아진 것은 천천히 따른다.
            p.draw_time = t.elapsed().max(p.draw_time * 7 / 8).min(Duration::from_millis(9));
        }
    });
    paint_caption();
    with(|p| p.put_float());
}

/// 플로팅 창이 곧 그려진다. 그린 직후에 테두리를 맞춘다.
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
    /// 새 색을 `Theme`에 넣는다. 메인 창이 보이면 플로팅 창에는 메인 창을 그린 다음에 넣는다([`settle`]).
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
                // Slint의 그리기 예약은 자기 박자(타이머)를 따르므로 기다리지 않고 바로 그리게 한다.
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

    /// 제목 표시줄이 본문과 다른 색인지.
    fn caption_behind(&self) -> bool {
        self.caption != Some(self.shown.page) && !self.caption_off
    }
}

/// 그리기를 거치지 않고 모두 지금 색에 맞춘다(창을 처음 띄울 때, 최소화된 동안). 이미 같으면 아무것도 부르지 않는다.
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
        // 제목 표시줄 단추도 흰색으로(다크 모양)
        takt_platform::set_dark_title_bar(h, true);
    } else {
        // Windows 10 등: 테마(apply_theme)대로 둔다.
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

/// 한 걸음: 지금 색을 넣고 바로 그리게 한다.
fn step() {
    let now = Instant::now();
    let done = with(|p| {
        // 앞 색을 아직 다 그리지 못했으면 이번 화면은 건너뛴다(창이 그려지지 않는 상태면 오래 기다리지 않는다).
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

/// 색이 섞이는 동안만 도는 스레드: 화면이 합성될 때마다 [`step`]을 부른다.
fn start_pacer() {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    if PACER.load(SeqCst) == 0 {
        let id = NEXT.fetch_add(1, SeqCst).max(1);
        PACER.store(id, SeqCst);
        // 다른 프로그램이 CPU를 다 쓰고 있어도 색이 섞이는 동안은 제때 그린다.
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
    // 화면이 꺼져 합성이 멈춰도 끝 색까지는 간다.
    Timer::single_shot(fade::LENGTH + Duration::from_millis(100), || {
        if with(|p| p.fade.due(Instant::now())) == Some(true) {
            step();
        }
    });
}
