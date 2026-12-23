//! Placement of the floating timer window. It works with numbers only so it can be tested without a window.
//! Coordinates are physical pixels of the virtual screen.
//!
//! - The size is computed from the monitor's display scaling instead of using the value the window reports. Right after showing a
//!   window, Slint reports its size and scale factor as if at 100%, which can leave the window hanging off a 200% screen.
//! - If the monitor of the saved position is unchanged, the window goes to that position. If the monitor has changed, it goes toward
//!   the same corner on the nearest monitor.
//! - If the whole window does not fit inside the monitors, it is pulled into a monitor. Placing it over the taskbar is not prevented.

use takt_platform::floating::{Monitor, Rect};

/// Window size (logical px). Must match FloatWindow in `ui/main.slint` (a test checks it against the real window size).
pub const WIDTH: i32 = 128;
pub const HEIGHT: i32 = 48;
/// Distance from the bottom-right of the work area when the window is first shown (logical px).
pub const MARGIN: i32 = 24;

/// The saved position: the top-left coordinates and the monitor the window was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatPlace {
    pub x: i32,
    pub y: i32,
    pub monitor: Rect,
}

impl FloatPlace {
    /// Current window position → the value to save. The monitor is the one nearest to the window's center.
    pub fn of(window: Rect, monitors: &[Monitor]) -> Option<FloatPlace> {
        let m = nearest(center(window), monitors)?;
        Some(FloatPlace { x: window.left, y: window.top, monitor: m.bounds })
    }

    pub fn to_setting(self) -> String {
        let m = self.monitor;
        [self.x, self.y, m.left, m.top, m.right, m.bottom].map(|v| v.to_string()).join(",")
    }

    pub fn parse(s: &str) -> Option<FloatPlace> {
        let v: Vec<i32> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let [x, y, l, t, r, b] = v[..] else { return None };
        (r > l && b > t).then(|| FloatPlace { x, y, monitor: Rect::new(l, t, r, b) })
    }
}

/// Window size at a monitor's display scaling (physical px).
pub fn size_at(dpi: u32) -> (i32, i32) {
    (scale(WIDTH, dpi), scale(HEIGHT, dpi))
}

fn scale(v: i32, dpi: u32) -> i32 {
    ((v as i64 * dpi.max(48) as i64 + 48) / 96) as i32
}

fn center(r: Rect) -> (i32, i32) {
    (r.left + r.width() / 2, r.top + r.height() / 2)
}

fn nearest((x, y): (i32, i32), monitors: &[Monitor]) -> Option<&Monitor> {
    monitors.iter().min_by_key(|m| {
        let b = m.bounds;
        let dx = (b.left - x).max(x - (b.right - 1)).max(0) as i64;
        let dy = (b.top - y).max(y - (b.bottom - 1)).max(0) as i64;
        dx * dx + dy * dy
    })
}

/// Whether the whole window is inside the monitors (spanning two monitors is fine).
fn fully_visible(r: Rect, monitors: &[Monitor]) -> bool {
    let area = r.width() as i64 * r.height() as i64;
    let seen: i64 = monitors
        .iter()
        .map(|m| {
            let w = (r.right.min(m.bounds.right) - r.left.max(m.bounds.left)).max(0) as i64;
            let h = (r.bottom.min(m.bounds.bottom) - r.top.max(m.bounds.top)).max(0) as i64;
            w * h
        })
        .sum();
    seen >= area
}

/// If the window has left the screen, a position inside the nearest monitor. The same position if it can stay where it is.
pub fn pull_in(window: Rect, monitors: &[Monitor]) -> (i32, i32) {
    let here = (window.left, window.top);
    if fully_visible(window, monitors) {
        return here;
    }
    let Some(m) = nearest(center(window), monitors) else { return here };
    let b = m.bounds;
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    (fit(here.0, b.left, b.right - window.width()), fit(here.1, b.top, b.bottom - window.height()))
}

/// Where to show the window.
pub fn place(saved: Option<FloatPlace>, monitors: &[Monitor]) -> Option<(i32, i32)> {
    let Some(s) = saved else {
        let m = monitors.iter().find(|m| m.primary).or(monitors.first())?;
        let (w, h) = size_at(m.dpi);
        let gap = scale(MARGIN, m.dpi);
        return Some(pull_in(Rect::at(m.work.right - w - gap, m.work.bottom - h - gap, w, h), monitors));
    };
    if let Some(m) = monitors.iter().find(|m| m.bounds == s.monitor) {
        let (w, h) = size_at(m.dpi);
        return Some(pull_in(Rect::at(s.x, s.y, w, h), monitors));
    }
    // The monitor from back then is gone (unplugged, or its resolution changed): keep the distance to the same corner on the
    // nearest monitor.
    let m = nearest((s.x, s.y), monitors)?;
    let (w, h) = size_at(m.dpi);
    let axis = |v: i32, len: i32, old: (i32, i32), new: (i32, i32)| {
        let (near, far) = (v - old.0, old.1 - (v + len));
        if near <= far {
            new.0 + near
        } else {
            new.1 - far - len
        }
    };
    let (o, b) = (s.monitor, m.bounds);
    let x = axis(s.x, w, (o.left, o.right), (b.left, b.right));
    let y = axis(s.y, h, (o.top, o.bottom), (b.top, b.bottom));
    let r = Rect::at(x, y, w, h);
    // A position computed by moving it over must always be inside this monitor.
    Some(pull_in(r, std::slice::from_ref(m)))
}
