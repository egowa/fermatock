//! One key combination that works while other programs are in front (`RegisterHotKey`).
//!
//! It does not watch the keyboard: Windows is told one combination and reports only that one. If another program has already
//! registered it, registering fails and [`Hotkey::set`] says so.
//!
//! The registration belongs to a thread with a message loop, so a small thread with a message-only window owns it. It is started
//! the first time the setting is turned on.

use std::fmt;

/// A combination: two or three of Ctrl, Alt and Shift, plus a letter, a digit, F1 to F11 or Space.
///
/// At least two modifiers are required, because the combination is taken away from every other program: a global Ctrl+C would
/// break copying. The Windows key is left out because Windows keeps those combinations for itself, and F12 because it is
/// reserved for debuggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// Virtual key code.
    key: u8,
}

const SPACE: u8 = 0x20;
const F1: u8 = 0x70;
const F11: u8 = 0x7A;

impl Default for Combo {
    /// Space, as in the window, with all three modifiers. See P-107 in docs/decisions.md.
    fn default() -> Combo {
        Combo { ctrl: true, alt: true, shift: true, key: SPACE }
    }
}

impl Combo {
    /// `None` if this is not an allowed combination.
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: u8) -> Option<Combo> {
        let known = matches!(key, b'A'..=b'Z' | b'0'..=b'9' | SPACE | F1..=F11);
        (known && ctrl as u8 + alt as u8 + shift as u8 >= 2).then_some(Combo { ctrl, alt, shift, key })
    }

    /// Reads the form written by `Display` ("Ctrl+Alt+Shift+Space").
    pub fn parse(s: &str) -> Option<Combo> {
        let (mut ctrl, mut alt, mut shift, mut key) = (false, false, false, None);
        for part in s.split('+') {
            match part {
                "Ctrl" => ctrl = true,
                "Alt" => alt = true,
                "Shift" => shift = true,
                "Space" => key = Some(SPACE),
                _ => {
                    key = match part.as_bytes() {
                        [c] => Some(*c),
                        [b'F', ..] => part[1..].parse::<u8>().ok().filter(|n| (1..=11).contains(n)).map(|n| F1 + n - 1),
                        _ => return None,
                    }
                }
            }
        }
        Combo::new(ctrl, alt, shift, key?)
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.key {
            SPACE => f.write_str("Space"),
            k @ F1..=F11 => write!(f, "F{}", k - F1 + 1),
            k => write!(f, "{}", k as char),
        }
    }
}

/// The combination held down right now, with the key at this scan code as the last one. For choosing a combination: call it while
/// handling the key message. The scan code goes through the current keyboard layout, so the letter is the one printed on the key.
pub fn pressed(scancode: u32) -> Option<Combo> {
    win::pressed(scancode)
}

/// Title of the hidden window of this process (test tools find the window by it).
pub fn window_title(pid: u32) -> String {
    format!("takt-hotkey-{}", pid)
}

pub struct Hotkey {
    hwnd: isize,
}

impl Hotkey {
    /// Once per process. `on_press` is called on the hotkey thread and must return quickly.
    pub fn start(on_press: Box<dyn Fn() + Send + Sync>) -> Option<Hotkey> {
        win::start(on_press).map(|hwnd| Hotkey { hwnd })
    }

    /// Registers this combination in place of the previous one (`None`: only removes it). `false` if it could not be registered.
    pub fn set(&self, combo: Option<Combo>) -> bool {
        win::set(self.hwnd, combo)
    }
}

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod win {
    use super::{window_title, Combo};
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(h: isize, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(h: isize, id: i32) -> i32;
        fn GetKeyState(key: i32) -> i16;
        fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
        fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *mut c_void) -> isize;
        fn SetWindowLongPtrW(h: isize, index: i32, value: isize) -> isize;
        fn DefWindowProcW(h: isize, m: u32, w: usize, l: isize) -> isize;
        fn SendMessageW(h: isize, m: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(m: *mut MSG, h: isize, min: u32, max: u32) -> i32;
        fn DispatchMessageW(m: *const MSG) -> isize;
    }

    #[repr(C)]
    #[derive(Default)]
    struct MSG {
        hwnd: isize,
        message: u32,
        w: usize,
        l: isize,
        time: u32,
        pt: [i32; 2],
        private: u32,
    }

    const ID: i32 = 1;
    const WM_HOTKEY: u32 = 0x0312;
    /// To the hotkey window: w = modifiers, l = key (0 only removes). Answers 1 if it worked.
    const SET: u32 = 0x8000 + 1; // WM_APP + 1
    const MOD_ALT: u32 = 1;
    const MOD_CONTROL: u32 = 2;
    const MOD_SHIFT: u32 = 4;
    const MOD_NOREPEAT: u32 = 0x4000;

    static ON_PRESS: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    unsafe extern "system" fn proc(h: isize, m: u32, w: usize, l: isize) -> isize {
        match m {
            WM_HOTKEY => {
                if let Some(f) = ON_PRESS.get() {
                    f();
                }
                0
            }
            SET => {
                UnregisterHotKey(h, ID);
                (l == 0 || RegisterHotKey(h, ID, w as u32 | MOD_NOREPEAT, l as u32) != 0) as isize
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }

    pub fn start(on_press: Box<dyn Fn() + Send + Sync>) -> Option<isize> {
        ON_PRESS.set(on_press).ok()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let run = move || unsafe {
            const HWND_MESSAGE: isize = -3;
            const GWLP_WNDPROC: i32 = -4;
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let (class, title) = (wide("Static"), wide(&window_title(std::process::id())));
            let h = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, std::ptr::null_mut());
            if h != 0 {
                SetWindowLongPtrW(h, GWLP_WNDPROC, proc as unsafe extern "system" fn(isize, u32, usize, isize) -> isize as usize as isize);
            }
            let _ = tx.send(h);
            let mut m = MSG::default();
            while h != 0 && GetMessageW(&mut m, 0, 0, 0) > 0 {
                DispatchMessageW(&m);
            }
        };
        std::thread::Builder::new().name("takt-hotkey".into()).stack_size(128 * 1024).spawn(run).ok()?;
        rx.recv().ok().filter(|h| *h != 0)
    }

    pub fn set(hwnd: isize, combo: Option<Combo>) -> bool {
        let (mods, key) = match combo {
            Some(c) => ((c.ctrl as u32 * MOD_CONTROL) | (c.alt as u32 * MOD_ALT) | (c.shift as u32 * MOD_SHIFT), c.key),
            None => (0, 0),
        };
        unsafe { SendMessageW(hwnd, SET, mods as usize, key as isize) == 1 }
    }

    pub fn pressed(scancode: u32) -> Option<Combo> {
        const MAPVK_VSC_TO_VK: u32 = 1;
        const SHIFT: i32 = 0x10;
        const CONTROL: i32 = 0x11;
        const MENU: i32 = 0x12;
        const LWIN: i32 = 0x5B;
        const RWIN: i32 = 0x5C;
        let down = |k: i32| unsafe { GetKeyState(k) } < 0;
        if down(LWIN) || down(RWIN) {
            return None;
        }
        let key = unsafe { MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK) };
        Combo::new(down(CONTROL), down(MENU), down(SHIFT), u8::try_from(key).ok()?)
    }
}

#[cfg(not(windows))]
mod win {
    use super::Combo;
    pub fn pressed(_: u32) -> Option<Combo> {
        None
    }
    pub fn start(_: Box<dyn Fn() + Send + Sync>) -> Option<isize> {
        None
    }
    pub fn set(_: isize, _: Option<Combo>) -> bool {
        false
    }
}
