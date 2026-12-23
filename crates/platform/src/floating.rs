//! The Win32 handling that the floating timer window needs. The window itself is created by the UI (Slint); this module only
//! receives its handle.
//!
//! How it avoids taking keyboard focus (a pitfall of winit): from the second time a window is shown, winit uses `SW_SHOW`
//! (which activates), and it rewrites the extended style with its own value whenever the window state changes. So setting
//! `WS_EX_NOACTIVATE` once is not enough. This module hooks in front of the window procedure, puts the style back every
//! time it is about to change (`WM_STYLECHANGING`), removes activation when the window is shown or moved
//! (`WM_WINDOWPOSCHANGING`), and does not activate on a mouse click either (`WM_MOUSEACTIVATE`).
//!
//! All coordinates are physical pixels of the virtual screen (this program is per-monitor DPI aware).

/// A rectangle (left, top, right, bottom).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    pub fn at(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(x, y, x + w, y + h)
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// One monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub bounds: Rect,
    /// The part without the taskbar.
    pub work: Rect,
    pub dpi: u32,
    pub primary: bool,
}

/// The monitors connected right now.
pub fn monitors() -> Vec<Monitor> {
    win::monitors()
}

/// Turns the window into a floating timer: never activated, absent from the taskbar and Alt+Tab, rounded corners. Call it once
/// before the window is shown.
pub fn make_floating(hwnd: isize) -> bool {
    win::make_floating(hwnd)
}

/// Window border color (Windows 11). Keeps the edge of the window visible on a dark background too.
pub fn set_border_color(hwnd: isize, rgb: (u8, u8, u8)) -> bool {
    win::set_border_color(hwnd, rgb)
}

pub fn window_rect(hwnd: isize) -> Option<Rect> {
    win::window_rect(hwnd)
}

/// Moves the window (size, Z-order and the active window stay as they are).
pub fn move_window(hwnd: isize, x: i32, y: i32) -> bool {
    win::move_window(hwnd, x, y)
}

/// Sets the outer size of the window (position, Z-order and the active window stay as they are).
pub fn resize_window(hwnd: isize, w: i32, h: i32) -> bool {
    win::resize_window(hwnd, w, h)
}

/// The display scaling (DPI) of the monitor the window is on.
pub fn window_dpi(hwnd: isize) -> u32 {
    win::window_dpi(hwnd)
}

#[cfg(windows)]
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod win {
    use super::{Monitor, Rect};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};

    #[repr(C)]
    struct MONITORINFO {
        cbSize: u32,
        rcMonitor: Rect4,
        rcWork: Rect4,
        dwFlags: u32,
    }
    type Rect4 = [i32; 4];

    #[repr(C)]
    struct STYLESTRUCT {
        styleOld: u32,
        styleNew: u32,
    }

    #[repr(C)]
    struct WINDOWPOS {
        hwnd: isize,
        hwndInsertAfter: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    }

    type WndProc = unsafe extern "system" fn(isize, u32, usize, isize) -> isize;
    type MonitorProc = unsafe extern "system" fn(isize, isize, *const Rect4, isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowLongPtrW(h: isize, index: i32, value: isize) -> isize;
        fn GetWindowLongPtrW(h: isize, index: i32) -> isize;
        fn CallWindowProcW(prev: isize, h: isize, m: u32, w: usize, l: isize) -> isize;
        fn DefWindowProcW(h: isize, m: u32, w: usize, l: isize) -> isize;
        fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetDpiForWindow(h: isize) -> u32;
        fn GetWindowRect(h: isize, r: *mut Rect4) -> i32;
        fn EnumDisplayMonitors(dc: isize, clip: *const Rect4, f: MonitorProc, data: isize) -> i32;
        fn GetMonitorInfoW(m: isize, info: *mut MONITORINFO) -> i32;
    }
    #[link(name = "shcore")]
    extern "system" {
        fn GetDpiForMonitor(m: isize, kind: i32, x: *mut u32, y: *mut u32) -> i32;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const c_void, size: u32) -> i32;
    }

    const GWLP_WNDPROC: i32 = -4;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_WINDOWPOSCHANGING: u32 = 0x0046;
    const WM_STYLECHANGING: u32 = 0x007C;
    const MA_NOACTIVATE: isize = 3;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;

    /// The window procedure from before the hook. There is only one floating window per process.
    static PREV: AtomicIsize = AtomicIsize::new(0);

    fn floating_style(ex: u32) -> u32 {
        (ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW
    }

    unsafe extern "system" fn proc(h: isize, m: u32, w: usize, l: isize) -> isize {
        match m {
            WM_STYLECHANGING if w as i32 == GWL_EXSTYLE && l != 0 => {
                let s = &mut *(l as *mut STYLESTRUCT);
                s.styleNew = floating_style(s.styleNew);
            }
            WM_WINDOWPOSCHANGING if l != 0 => {
                (*(l as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE;
            }
            WM_MOUSEACTIVATE => return MA_NOACTIVATE,
            _ => {}
        }
        match PREV.load(Ordering::Relaxed) {
            0 => DefWindowProcW(h, m, w, l),
            prev => CallWindowProcW(prev, h, m, w, l),
        }
    }

    pub fn make_floating(hwnd: isize) -> bool {
        unsafe {
            let ours = proc as WndProc as usize as isize;
            if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) != ours {
                let prev = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
                if prev == 0 {
                    return false;
                }
                PREV.store(prev, Ordering::Relaxed);
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours);
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, floating_style(ex) as isize);
            // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND. On Windows 10 it fails and the window stays square.
            let round: u32 = 2;
            DwmSetWindowAttribute(hwnd, 33, &round as *const u32 as *const c_void, 4);
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0
        }
    }

    pub fn set_border_color(hwnd: isize, (r, g, b): (u8, u8, u8)) -> bool {
        const DWMWA_BORDER_COLOR: u32 = 34;
        let c = r as u32 | (g as u32) << 8 | (b as u32) << 16;
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &c as *const u32 as *const c_void, 4) == 0 }
    }

    pub fn window_rect(hwnd: isize) -> Option<Rect> {
        let mut r = [0i32; 4];
        (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then(|| Rect::new(r[0], r[1], r[2], r[3]))
    }

    pub fn move_window(hwnd: isize, x: i32, y: i32) -> bool {
        unsafe { SetWindowPos(hwnd, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) != 0 }
    }

    pub fn resize_window(hwnd: isize, w: i32, h: i32) -> bool {
        unsafe { SetWindowPos(hwnd, 0, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) != 0 }
    }

    pub fn window_dpi(hwnd: isize) -> u32 {
        unsafe { GetDpiForWindow(hwnd) }
    }

    unsafe extern "system" fn collect(m: isize, _dc: isize, _r: *const Rect4, data: isize) -> i32 {
        let out = &mut *(data as *mut Vec<Monitor>);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: [0; 4], rcWork: [0; 4], dwFlags: 0 };
        if GetMonitorInfoW(m, &mut info) != 0 {
            let (mut x, mut y) = (96u32, 96u32);
            GetDpiForMonitor(m, 0 /* MDT_EFFECTIVE_DPI */, &mut x, &mut y);
            let r = |a: Rect4| Rect::new(a[0], a[1], a[2], a[3]);
            out.push(Monitor { bounds: r(info.rcMonitor), work: r(info.rcWork), dpi: x, primary: info.dwFlags & 1 != 0 });
        }
        1
    }

    pub fn monitors() -> Vec<Monitor> {
        let mut out: Vec<Monitor> = Vec::new();
        unsafe { EnumDisplayMonitors(0, std::ptr::null(), collect, &mut out as *mut Vec<Monitor> as isize) };
        out
    }
}

#[cfg(not(windows))]
mod win {
    use super::{Monitor, Rect};
    pub fn monitors() -> Vec<Monitor> {
        Vec::new()
    }
    pub fn make_floating(_: isize) -> bool {
        false
    }
    pub fn set_border_color(_: isize, _: (u8, u8, u8)) -> bool {
        false
    }
    pub fn window_rect(_: isize) -> Option<Rect> {
        None
    }
    pub fn move_window(_: isize, _: i32, _: i32) -> bool {
        false
    }
    pub fn resize_window(_: isize, _: i32, _: i32) -> bool {
        false
    }
    pub fn window_dpi(_: isize) -> u32 {
        96
    }
}
