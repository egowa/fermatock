//! A small popup menu for the floating timer. It is a normal Windows menu, so the arrow keys, Enter, Esc and screen readers work.
//!
//! The menu runs on a thread of its own. `TrackPopupMenuEx` does not return until the menu closes, and on the UI thread that would
//! stop the time display and delay a session that ends meanwhile.
//!
//! A menu closes on a click elsewhere only if its owner is the foreground window, so a hidden owner window comes to the front while
//! the menu is open. The window that was in front before gets the keyboard back when the menu closes.

use std::sync::atomic::{AtomicBool, Ordering};

static OPEN: AtomicBool = AtomicBool::new(false);

/// Shows the menu with its corner at this point (physical pixels). `None` is a separator. `chosen` is called on the menu thread
/// with the index of the chosen item, and not at all if the menu is dismissed. Does nothing while a menu is already open.
pub fn popup(at: (i32, i32), items: Vec<Option<String>>, chosen: impl FnOnce(usize) + Send + 'static) {
    if OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let run = move || {
        let picked = win::track(at, &items);
        OPEN.store(false, Ordering::SeqCst);
        if let Some(i) = picked {
            chosen(i);
        }
    };
    if std::thread::Builder::new().name("takt-menu".into()).stack_size(256 * 1024).spawn(run).is_err() {
        OPEN.store(false, Ordering::SeqCst);
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *mut c_void) -> isize;
        fn DestroyWindow(h: isize) -> i32;
        fn CreatePopupMenu() -> isize;
        fn DestroyMenu(m: isize) -> i32;
        fn AppendMenuW(m: isize, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenuEx(m: isize, flags: u32, x: i32, y: i32, h: isize, params: *const c_void) -> i32;
        fn GetForegroundWindow() -> isize;
        fn SetForegroundWindow(h: isize) -> i32;
    }

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const MF_SEPARATOR: u32 = 0x800;
    const TPM_RIGHTBUTTON: u32 = 0x2;
    const TPM_NONOTIFY: u32 = 0x80;
    const TPM_RETURNCMD: u32 = 0x100;

    pub fn track((x, y): (i32, i32), items: &[Option<String>]) -> Option<usize> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe {
            let owner = CreateWindowExW(WS_EX_TOOLWINDOW, wide("Static").as_ptr(), wide("").as_ptr(), WS_POPUP, x, y, 0, 0, 0, 0, 0, std::ptr::null_mut());
            let menu = CreatePopupMenu();
            if owner == 0 || menu == 0 {
                return None;
            }
            for (i, item) in items.iter().enumerate() {
                match item {
                    // An & would underline the next letter.
                    Some(t) => AppendMenuW(menu, 0, i + 1, wide(&t.replace('&', "&&")).as_ptr()),
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()),
                };
            }
            let before = GetForegroundWindow();
            SetForegroundWindow(owner);
            let id = TrackPopupMenuEx(menu, TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD, x, y, owner, std::ptr::null());
            // If the menu was closed by a click on another window, that window is in front now and stays there.
            if GetForegroundWindow() == owner && before != 0 {
                SetForegroundWindow(before);
            }
            DestroyMenu(menu);
            DestroyWindow(owner);
            usize::try_from(id - 1).ok()
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub fn track(_: (i32, i32), _: &[Option<String>]) -> Option<usize> {
        None
    }
}
