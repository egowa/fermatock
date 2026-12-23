//! Autostart registration (written only to test keys) and the floating window handling.
#![cfg(windows)]

use std::path::Path;
use takt_platform::autostart::{command_for, Autostart, APPROVED_KEY, RUN_KEY};
use takt_platform::floating;

#[link(name = "advapi32")]
extern "system" {
    fn RegDeleteTreeW(key: isize, sub: *const u16) -> i32;
    fn RegSetKeyValueW(key: isize, sub: *const u16, value: *const u16, kind: u32, data: *const u8, len: u32) -> i32;
}
const HKCU: isize = 0x8000_0001u32 as i32 as isize;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Deletes the whole test key when it is done.
struct TestKey(String);
impl TestKey {
    fn new(tag: &str) -> TestKey {
        TestKey(format!(r"Software\TaktTest-{}-{}", tag, std::process::id()))
    }
}
impl Drop for TestKey {
    fn drop(&mut self) {
        unsafe { RegDeleteTreeW(HKCU, wide(&self.0).as_ptr()) };
    }
}

#[test]
fn autostart_entry_is_per_user_and_starts_in_tray() {
    let a = Autostart::for_current_exe().unwrap();
    assert_eq!((a.run_key.as_str(), a.approved_key.as_str()), (RUN_KEY, APPROVED_KEY));
    assert!(a.command.starts_with('"') && a.command.ends_with("\" --tray"), "quoted so that a path with spaces works too: {}", a.command);
    assert_eq!(command_for(Path::new(r"C:\a b\fermatock.exe")), r#""C:\a b\fermatock.exe" --tray"#);
    assert!(!a.is_enabled(), "the test executable is not registered");
}

#[test]
fn autostart_on_off_round_trip() {
    let k = TestKey::new("onoff");
    let a = Autostart::under(&k.0, Path::new(r"C:\Program Files\Takt\fermatock.exe"));
    assert!(!a.is_enabled(), "off by default");
    a.set(false).unwrap(); // turning off what is not there is fine
    a.set(true).unwrap();
    assert!(a.is_enabled());
    a.set(true).unwrap();
    // seen from an executable in another location it is off (turning it on changes the entry to that file)
    let moved = Autostart::under(&k.0, Path::new(r"D:\new\fermatock.exe"));
    assert!(!moved.is_enabled());
    moved.set(true).unwrap();
    assert!(moved.is_enabled() && !a.is_enabled());
    moved.set(false).unwrap();
    assert!(!moved.is_enabled());
}

#[test]
fn autostart_disabled_in_task_manager_shows_off_and_can_be_turned_on_again() {
    let k = TestKey::new("approved");
    let a = Autostart::under(&k.0, Path::new(r"C:\t\fermatock.exe"));
    a.set(true).unwrap();
    // what Task Manager leaves for "Disabled" (first byte 3) and for "Enabled" (2)
    let mark = |b: u8| {
        let data = [b, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        let r = unsafe { RegSetKeyValueW(HKCU, wide(&a.approved_key).as_ptr(), wide(&a.value).as_ptr(), 3, data.as_ptr(), 12) };
        assert_eq!(r, 0);
    };
    mark(2);
    assert!(a.is_enabled());
    mark(3);
    assert!(!a.is_enabled(), "turning it off in Task Manager shows");
    a.set(true).unwrap();
    assert!(a.is_enabled(), "turning it on again in the app really turns it on");
}

#[test]
fn monitors_are_listed_with_scale() {
    let ms = floating::monitors();
    assert!(!ms.is_empty());
    assert_eq!(ms.iter().filter(|m| m.primary).count(), 1);
    for m in ms {
        assert!(m.bounds.width() > 0 && m.work.height() <= m.bounds.height() && m.dpi >= 96, "{:?}", m);
    }
}

/// Applies the floating handling to a hidden test window and checks that it holds even when other code (winit) rewrites the
/// whole extended style.
#[test]
fn floating_style_survives_rewrites() {
    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, p: isize, m: isize, i: isize, l: isize) -> isize;
        fn DestroyWindow(h: isize) -> i32;
        fn GetWindowLongPtrW(h: isize, i: i32) -> isize;
        fn SetWindowLongPtrW(h: isize, i: i32, v: isize) -> isize;
        fn SendMessageW(h: isize, m: u32, w: usize, l: isize) -> isize;
    }
    const APPWINDOW: isize = 0x0004_0000;
    const NOACTIVATE: isize = 0x0800_0000;
    const TOOLWINDOW: isize = 0x80;
    unsafe {
        let h = CreateWindowExW(APPWINDOW as u32, wide("STATIC").as_ptr(), wide("t").as_ptr(), 0x8000_0000, 10, 20, 100, 40, 0, 0, 0, 0);
        assert_ne!(h, 0);
        assert!(floating::make_floating(h));
        let check = |what: &str| {
            let ex = GetWindowLongPtrW(h, -20);
            assert!(ex & NOACTIVATE != 0 && ex & TOOLWINDOW != 0 && ex & APPWINDOW == 0, "{}: {:#x}", what, ex);
        };
        check("at first");
        SetWindowLongPtrW(h, -20, APPWINDOW | 0x8);
        check("after a rewrite");
        assert!(floating::make_floating(h), "applying it twice is fine");
        SetWindowLongPtrW(h, -20, 0);
        check("after writing 0");
        assert_eq!(SendMessageW(h, 0x0021 /* WM_MOUSEACTIVATE */, 0, 0), 3, "a click does not activate it either");
        assert!(floating::move_window(h, 300, 200));
        let r = floating::window_rect(h).unwrap();
        assert_eq!((r.left, r.top, r.width(), r.height()), (300, 200, 100, 40));
        DestroyWindow(h);
    }
}

/// Uninstall: deletes only the entry for this executable, together with the trace of it having been turned off in Task Manager.
#[test]
fn autostart_forget_removes_only_this_exe() {
    let k = TestKey::new("forget");
    let a = Autostart::under(&k.0, Path::new(r"C:\Users\a\AppData\Local\Programs\Takt\fermatock.exe"));
    let other = Autostart::under(&k.0, Path::new(r"D:\dev\fermatock.exe"));
    assert_eq!(a.forget(), Ok(false), "nothing happens when there is no entry");
    other.set(true).unwrap();
    assert_eq!(a.forget(), Ok(false));
    assert!(other.is_enabled(), "the entry of the app in another location stays");
    a.set(true).unwrap();
    let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    unsafe { RegSetKeyValueW(HKCU, wide(&a.approved_key).as_ptr(), wide(&a.value).as_ptr(), 3, off.as_ptr(), off.len() as u32) };
    assert!(!a.is_enabled());
    assert_eq!(a.forget(), Ok(true), "an entry that was turned off is deleted too");
    a.set(true).unwrap();
    assert!(a.is_enabled(), "no trace of having been turned off is left");
}

/// After the app was renamed: moves the entry under the old name to the new executable. One that was turned off is not turned
/// on, and an entry of someone else that merely has the same name is left alone.
#[test]
fn autostart_moves_from_the_old_name() {
    let run = |tag: &str, command: &str, off: bool, already: bool| {
        let k = TestKey::new(tag);
        let new = Autostart::under(&k.0, Path::new(r"C:\new\brandnew.exe"));
        let old = Autostart { value: "OldName".into(), command: command.into(), ..new.clone() };
        old.set(true).unwrap();
        if off {
            let b = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            unsafe { RegSetKeyValueW(HKCU, wide(&old.approved_key).as_ptr(), wide(&old.value).as_ptr(), 3, b.as_ptr(), 12) };
        }
        let elsewhere = Autostart { command: r#""D:\x\brandnew.exe" --tray"#.into(), ..new.clone() };
        if already {
            elsewhere.set(true).unwrap();
        }
        new.take_over(["Older", "OldName"].into_iter()).unwrap();
        let left = old.forget().unwrap();
        (new.is_enabled(), left, elsewhere.is_enabled())
    };
    let ours = r#""C:\Programs\OldName\oldname.exe" --tray"#;
    assert_eq!(run("move", ours, false, false), (true, false, false), "one that was on moves to the new one");
    assert_eq!(run("moveoff", ours, true, false), (false, false, false), "one that was turned off is deleted without being turned on");
    assert_eq!(run("moveboth", ours, false, true), (false, false, true), "an existing entry under the new name stays as it is");
    assert_eq!(run("moveother", r#""C:\Other\OldName.exe""#, false, false), (false, true, false), "another program's entry is not touched");
}
