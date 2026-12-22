//! 6단계: 자동 실행 등록(시험용 키에만 쓴다)과 플로팅 창 처리.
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

/// 끝나면 시험용 키를 통째로 지운다.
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
    assert!(a.command.starts_with('"') && a.command.ends_with("\" --tray"), "빈칸이 든 경로도 되게 따옴표: {}", a.command);
    assert_eq!(command_for(Path::new(r"C:\a b\fermatock.exe")), r#""C:\a b\fermatock.exe" --tray"#);
    assert!(!a.is_enabled(), "시험 실행 파일은 등록돼 있지 않다");
}

#[test]
fn autostart_on_off_round_trip() {
    let k = TestKey::new("onoff");
    let a = Autostart::under(&k.0, Path::new(r"C:\Program Files\Takt\fermatock.exe"));
    assert!(!a.is_enabled(), "기본은 꺼짐");
    a.set(false).unwrap(); // 없는 것을 꺼도 괜찮다
    a.set(true).unwrap();
    assert!(a.is_enabled());
    a.set(true).unwrap();
    // 다른 위치의 실행 파일에서 보면 꺼진 것(켜면 그 파일로 바뀐다)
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
    // 작업 관리자가 "사용 안 함"으로 남기는 모양(첫 바이트 3)과 "사용"(2)
    let mark = |b: u8| {
        let data = [b, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        let r = unsafe { RegSetKeyValueW(HKCU, wide(&a.approved_key).as_ptr(), wide(&a.value).as_ptr(), 3, data.as_ptr(), 12) };
        assert_eq!(r, 0);
    };
    mark(2);
    assert!(a.is_enabled());
    mark(3);
    assert!(!a.is_enabled(), "작업 관리자에서 끈 것이 보인다");
    a.set(true).unwrap();
    assert!(a.is_enabled(), "앱에서 다시 켜면 실제로 켜진다");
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

/// 숨은 시험 창에 플로팅 처리를 걸고, 다른 코드(winit)가 확장 스타일을 통째로 다시 써도 유지되는지.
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
        check("처음");
        SetWindowLongPtrW(h, -20, APPWINDOW | 0x8);
        check("다시 쓴 뒤");
        assert!(floating::make_floating(h), "두 번 걸어도 괜찮다");
        SetWindowLongPtrW(h, -20, 0);
        check("0으로 쓴 뒤");
        assert_eq!(SendMessageW(h, 0x0021 /* WM_MOUSEACTIVATE */, 0, 0), 3, "눌러도 활성화하지 않음");
        assert!(floating::move_window(h, 300, 200));
        let r = floating::window_rect(h).unwrap();
        assert_eq!((r.left, r.top, r.width(), r.height()), (300, 200, 100, 40));
        DestroyWindow(h);
    }
}

/// 7단계(제거): 이 실행 파일로 된 등록만 지운다. 작업 관리자에서 꺼 둔 흔적도 함께.
#[test]
fn autostart_forget_removes_only_this_exe() {
    let k = TestKey::new("forget");
    let a = Autostart::under(&k.0, Path::new(r"C:\Users\a\AppData\Local\Programs\Takt\fermatock.exe"));
    let other = Autostart::under(&k.0, Path::new(r"D:\dev\fermatock.exe"));
    assert_eq!(a.forget(), Ok(false), "없으면 아무 일도 없음");
    other.set(true).unwrap();
    assert_eq!(a.forget(), Ok(false));
    assert!(other.is_enabled(), "다른 위치의 앱 등록은 그대로");
    a.set(true).unwrap();
    let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    unsafe { RegSetKeyValueW(HKCU, wide(&a.approved_key).as_ptr(), wide(&a.value).as_ptr(), 3, off.as_ptr(), off.len() as u32) };
    assert!(!a.is_enabled());
    assert_eq!(a.forget(), Ok(true), "꺼 둔 등록도 지운다");
    a.set(true).unwrap();
    assert!(a.is_enabled(), "꺼 둔 흔적이 남지 않았다");
}

/// 앱 이름이 바뀐 뒤: 옛 이름의 등록을 새 실행 파일로 옮긴다. 꺼 둔 것은 켜지 않고, 이름만 같은 남의 것은 두고 온다.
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
    assert_eq!(run("move", ours, false, false), (true, false, false), "켜져 있던 것은 새것으로");
    assert_eq!(run("moveoff", ours, true, false), (false, false, false), "꺼 둔 것은 켜지 않고 지운다");
    assert_eq!(run("moveboth", ours, false, true), (false, false, true), "새 이름의 등록이 있으면 그대로");
    assert_eq!(run("moveother", r#""C:\Other\OldName.exe""#, false, false), (false, true, false), "다른 프로그램의 것은 건드리지 않음");
}
