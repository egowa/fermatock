//! The key that works in every program. No key is pressed: Windows' message is posted to the app's hidden window instead.

use takt_platform::hotkey::Combo;

#[test]
fn combinations_are_written_and_read_back() {
    for s in ["Ctrl+Alt+Shift+Space", "Ctrl+Alt+P", "Ctrl+Shift+7", "Alt+Shift+F1", "Ctrl+Alt+F11"] {
        assert_eq!(Combo::parse(s).unwrap_or_else(|| panic!("{}", s)).to_string(), s);
    }
    assert_eq!(Combo::default().to_string(), "Ctrl+Alt+Shift+Space");
    // One modifier or none, F12 (reserved for debuggers), other keys, nonsense
    for s in ["Ctrl+C", "Alt+Space", "Shift+A", "F5", "P", "Ctrl+Alt", "Ctrl+Alt+F12", "Ctrl+Alt+F0", "Ctrl+Alt+a", "Ctrl+Alt+Tab", "Win+Alt+P", "Ctrl+Alt+", ""] {
        assert_eq!(Combo::parse(s), None, "{}", s);
    }
    assert_eq!(Combo::new(true, true, false, 0x1B), None, "Esc");
}

#[cfg(windows)]
#[test]
fn registered_changed_removed_and_refused() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use takt_platform::hotkey::{window_title, Hotkey};

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(h: isize, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(h: isize, id: i32) -> i32;
        fn FindWindowExW(parent: isize, after: isize, class: *const u16, title: *const u16) -> isize;
        fn PostMessageW(h: isize, m: u32, w: usize, l: isize) -> i32;
    }
    const ALL: u32 = 1 | 2 | 4;
    // Whether this thread, standing in for another program, can have the combination
    let free = |key: u32| unsafe {
        let ok = RegisterHotKey(0, 7, ALL, key) != 0;
        if ok {
            UnregisterHotKey(0, 7);
        }
        ok
    };
    let (f7, f8) = (0x76, 0x77);
    if !free(f7) || !free(f8) {
        eprintln!("skipped: another program on this PC has the test combinations");
        return;
    }

    let presses = Arc::new(AtomicU32::new(0));
    let p = presses.clone();
    let h = Hotkey::start(Box::new(move || {
        p.fetch_add(1, Ordering::SeqCst);
    }))
    .unwrap();
    assert!(free(f7), "nothing is registered at first");
    assert!(h.set(Combo::parse("Ctrl+Alt+Shift+F7")));
    assert!(!free(f7));
    assert!(h.set(Combo::parse("Ctrl+Alt+Shift+F8")));
    assert!(free(f7) && !free(f8), "the previous one is given back");
    assert!(h.set(None));
    assert!(free(f8));

    // Another program has it
    assert!(unsafe { RegisterHotKey(0, 7, ALL, f7) } != 0);
    assert!(!h.set(Combo::parse("Ctrl+Alt+Shift+F7")));
    unsafe { UnregisterHotKey(0, 7) };
    assert!(h.set(Combo::parse("Ctrl+Alt+Shift+F7")), "works once that program lets go");

    let title: Vec<u16> = window_title(std::process::id()).encode_utf16().chain([0]).collect();
    let w = unsafe { FindWindowExW(-3, 0, std::ptr::null(), title.as_ptr()) };
    assert_ne!(w, 0);
    assert_ne!(unsafe { PostMessageW(w, 0x0312, 1, 0) }, 0);
    let t0 = Instant::now();
    while presses.load(Ordering::SeqCst) == 0 && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(presses.load(Ordering::SeqCst), 1);
    assert!(h.set(None));
}
