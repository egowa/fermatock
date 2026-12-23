//! platform (Windows): the bottom layer, the part of the app that talks to the operating system.
//!
//! - [`SystemClock`]: a clock that excludes sleep + a clock that includes sleep + the UTC wall clock.
//! - Sleep and shutdown notifications arrive as [`PlatformEvent`], and [`to_action`] turns them into core's `Action`.
//!   There are two notification paths: the power callback (`PowerRegisterSuspendResumeNotification`, which also fires under
//!   Modern Standby) and the messages of a hidden top-level window (`WM_POWERBROADCAST`, `WM_QUERYENDSESSION`, `WM_ENDSESSION`).
//!   The same sleep arriving twice is harmless in core (pausing is idempotent).
//! - Data location (`%APPDATA%\<APP_ID>`) and the local date (for backup file names).
//!
//! - Single instance ([`instance`]). The tray is handled by Slint's `SystemTrayIcon` (in the app crate).
//! - Notification sounds ([`sound`]): synthesized here and played with `PlaySoundW`. Reading the system theme (light or dark)
//!   ([`system_prefers_dark`]).
//!
//! - Floating timer window handling ([`floating`]), start with Windows at sign-in ([`autostart`]). Discord status ([`discord`]).
//! - The one HTTPS request used by the update check ([`https`]).
//! - Do not disturb during a focus session ([`dnd`]), the key that works everywhere ([`hotkey`]), the floating timer's menu ([`menu`]).
//!
//! Holds no state.
//! Only the few Win32 functions that are needed are declared directly (no external crates).

use std::path::PathBuf;
use takt_core::lang::Lang;
use takt_core::{Action, Clock, Now};

pub mod autostart;
pub mod discord;
pub mod dnd;
pub mod floating;
pub mod hotkey;
pub mod https;
pub mod instance;
pub mod menu;
pub mod sound;
pub use instance::{acquire_single_instance, instance_name, quit_and_wait, send_to_first, serve_commands, InstanceGuard};

/// Opens a folder or document through Explorer (it opens in the program the user has chosen for it).
pub fn open_path(p: &std::path::Path) -> std::io::Result<()> {
    let explorer = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()).join("explorer.exe");
    std::process::Command::new(explorer).arg(p).spawn().map(|_| ())
}

/// Opens a web page in the default browser. Only `https://` addresses are accepted.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !url.starts_with("https://") {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    win::shell_open(url)
}

/// Notifications sent by Windows (only the ones the app needs to know about).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Entering sleep or hibernation.
    Suspend,
    /// Resuming from sleep.
    Resume,
    /// The "may I shut down?" question (WM_QUERYENDSESSION). It can still be canceled afterwards.
    QueryEndSession,
    /// Whether shutdown, restart or sign-out was confirmed (`ending`) or canceled (WM_ENDSESSION).
    EndSession { ending: bool },
    /// A monitor connection, the resolution, the display scaling or the taskbar position changed (so that the floating window
    /// is not left off-screen).
    DisplayChange,
    /// Console window closed, Ctrl+C, sign-out or shutdown (for the command-line runner). The value is the CTRL_* kind.
    ConsoleCtrl(u32),
}

/// Notification → core action. The app sends this action to the timer service and holds the notification handler until the
/// save has finished (Windows sleeps or ends the process soon after the handler returns).
///
/// - Entering sleep → `SystemSuspend` (saved as paused). Resuming → `SystemResume` (no automatic resume, D-04).
/// - The shutdown question can be canceled, so it does not pause (`None`). Once confirmed (`ending`) → `Shutdown`.
/// - Console termination signal → `Shutdown`.
pub fn to_action(ev: PlatformEvent) -> Option<Action> {
    match ev {
        PlatformEvent::Suspend => Some(Action::SystemSuspend),
        PlatformEvent::Resume => Some(Action::SystemResume),
        PlatformEvent::QueryEndSession => None,
        PlatformEvent::EndSession { ending: true } => Some(Action::Shutdown),
        PlatformEvent::EndSession { ending: false } => None,
        PlatformEvent::DisplayChange => None, // unrelated to the timer
        PlatformEvent::ConsoleCtrl(_) => Some(Action::Shutdown),
    }
}

/// Windows message numbers (for the simulated notifications of the tests and the command-line runner).
pub mod msg {
    pub const WM_QUERYENDSESSION: u32 = 0x0011;
    pub const WM_ENDSESSION: u32 = 0x0016;
    pub const WM_DISPLAYCHANGE: u32 = 0x007E;
    pub const WM_POWERBROADCAST: u32 = 0x0218;
    pub const PBT_APMSUSPEND: usize = 0x0004;
    pub const PBT_APMRESUMESUSPEND: usize = 0x0007;
    pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
}

/// Turns one window message into a notification (a pure function used by the window procedure).
pub fn event_from_message(message: u32, wparam: usize) -> Option<PlatformEvent> {
    match (message, wparam) {
        (msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND) => Some(PlatformEvent::Suspend),
        (msg::WM_POWERBROADCAST, msg::PBT_APMRESUMESUSPEND) | (msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC) => {
            Some(PlatformEvent::Resume)
        }
        (msg::WM_DISPLAYCHANGE, _) => Some(PlatformEvent::DisplayChange),
        (msg::WM_QUERYENDSESSION, _) => Some(PlatformEvent::QueryEndSession),
        (msg::WM_ENDSESSION, w) => Some(PlatformEvent::EndSession { ending: w != 0 }),
        _ => None,
    }
}

/// The data folder `%APPDATA%\<APP_ID>` (P-17).
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(takt_core::APP_ID))
}

/// The data folders from before the app was renamed (most recent name first). Does not check whether they exist.
pub fn old_data_dirs() -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) else { return Vec::new() };
    takt_core::old_app_ids().map(|id| base.join(id)).collect()
}

/// Free space, in bytes, that the current user can use on the disk that holds this folder.
pub fn free_space(dir: &std::path::Path) -> Option<u64> {
    win::free_space(dir)
}

fn wall_now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The real clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Now {
        Now { mono_ms: win::unbiased_ms(), boot_ms: win::tick_ms(), wall_ms: wall_now_ms() }
    }
}

/// Local date as `YYYY-MM-DD` (for the name of the once-a-day backup file).
pub fn local_date() -> String {
    win::local_date()
}

/// The parts of a local time (for display).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}

/// UTC Unix ms → local time (using the Windows time zone setting and the daylight saving time of that date).
pub fn to_local(utc_ms: i64) -> LocalTime {
    win::to_local(utc_ms)
}

/// Whether the Windows "app mode" is dark (Settings → Personalization → Colors → default app mode). Treated as light when it
/// cannot be read.
pub fn system_prefers_dark() -> bool {
    win::system_prefers_dark()
}

/// The interface language that matches the user's language settings.
///
/// Windows looks first at the "Preferred languages" list under Settings → Time & language → Language ("apps appear in the
/// first language in this list that they support"). It can differ from the Windows display language. If the list cannot be
/// read, the display language is used. Other OSes use `LC_ALL`, `LC_MESSAGES`, `LANG`.
pub fn system_language() -> Lang {
    Lang::from_preferred(win::preferred_languages())
}

/// Sets whether the window's title bar is drawn dark (`DWMWA_USE_IMMERSIVE_DARK_MODE`, Windows 11). The app supplies the window
/// handle. Returns whether it succeeded.
pub fn set_dark_title_bar(hwnd: isize, dark: bool) -> bool {
    win::set_dark_title_bar(hwnd, dark)
}

/// Background and text color of the window's title bar (`DWMWA_CAPTION_COLOR`, `DWMWA_TEXT_COLOR`; Windows 11 build 22000 or later).
/// `None` restores the Windows default color. Returns whether it succeeded (on Windows 10 it fails and the default colors stay).
pub fn set_caption_color(hwnd: isize, caption: Option<(u8, u8, u8)>, text: Option<(u8, u8, u8)>) -> bool {
    win::set_caption_color(hwnd, caption, text)
}

/// Changes only the background color of a title bar that is already colored (called repeatedly while the color blends).
pub fn set_caption_background(hwnd: isize, rgb: (u8, u8, u8)) -> bool {
    win::set_caption_background(hwnd, rgb)
}

/// Waits until Windows composes the next frame (`DwmFlush`). Do not call it from the UI thread.
/// If it cannot wait for composition, it sleeps for about one frame.
pub fn wait_frame() {
    if !win::wait_frame() {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Keeps painting from overlapping Windows' composition: sleeps until this frame's composition has finished and `need` (the time
/// painting will take) is left before the next composition. At most two frames; if the composition time is unknown, no sleep.
pub fn avoid_frame_edge(need: std::time::Duration) {
    let began = std::time::Instant::now();
    while let Some(f) = win::frame_timing() {
        if f.clear_for(need) || began.elapsed() > f.period * 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_micros(300));
    }
}

/// Makes Windows put what was drawn to the window (GDI) into the next composition instead of batching it. Reading back one
/// pixel of the window finishes the drawing that is pending for that window.
pub fn finish_drawing(hwnd: isize) {
    win::finish_drawing(hwnd)
}

/// Where the present moment falls within one frame.
struct FrameTiming {
    period: std::time::Duration,
    /// Time elapsed since the last vblank.
    since: std::time::Duration,
    /// Whether [`wait_frame`] has seen the composition after that vblank finish.
    composed: bool,
}

impl FrameTiming {
    fn clear_for(&self, need: std::time::Duration) -> bool {
        // With no thread watching composition, it counts as finished once a third of the frame has passed (measured: 1.3 to 4 ms).
        let composed = self.composed || self.since >= self.period / 3;
        // If the refresh rate is high or the PC is too busy to paint within one frame, only aim to start right after composition ends.
        composed && self.since <= self.period.saturating_sub(need).max(self.period * 2 / 5)
    }
}

/// Lets this thread run ahead of others for a moment (`false` puts it back).
pub fn hurry(on: bool) {
    win::hurry(on)
}

/// Whether "Animation effects" is turned on in Windows Settings.
pub fn animations_enabled() -> bool {
    win::animations_enabled()
}

pub type Handler = std::sync::Arc<dyn Fn(PlatformEvent) + Send + Sync>;

/// Starts receiving notifications (once per process). Spawns one thread that owns a hidden window and registers the power callback.
/// `handler` is called on that thread (or on a system thread). It must not return until the save has finished.
pub fn start_watcher(handler: Handler) -> Result<(), String> {
    win::start_watcher(handler)
}

/// Also receives console termination signals (Ctrl+C, window close, sign-out, shutdown) as notifications (for the command-line runner).
pub fn watch_console() -> Result<(), String> {
    win::watch_console()
}

/// The title of this process's hidden watcher window (other processes use it to find the window).
pub fn watcher_window_title(pid: u32) -> String {
    format!("takt-platform-{}", pid)
}

/// Simulated notification for tests: sends a message to the hidden watcher window of process `pid` and returns the window's reply.
/// It takes the same path (the window procedure) as a message from Windows itself. It is only sent to the app's own window.
pub fn send_to_watcher(pid: u32, message: u32, wparam: usize) -> Result<isize, String> {
    win::send_to_watcher(pid, message, wparam)
}

#[cfg(windows)]
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod win {
    use super::{event_from_message, Handler, PlatformEvent};
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};
    use takt_core::lang::pick;
    use takt_core::tr;

    type HWND = isize;
    type BOOL = i32;
    type WNDPROC = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;

    #[repr(C)]
    struct WNDCLASSEXW {
        cbSize: u32,
        style: u32,
        lpfnWndProc: WNDPROC,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: isize,
        hIcon: isize,
        hCursor: isize,
        hbrBackground: isize,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
        hIconSm: isize,
    }

    #[repr(C)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        wParam: usize,
        lParam: isize,
        time: u32,
        pt: [i32; 2],
        lPrivate: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct SYSTEMTIME {
        wYear: u16,
        wMonth: u16,
        wDayOfWeek: u16,
        wDay: u16,
        wHour: u16,
        wMinute: u16,
        wSecond: u16,
        wMilliseconds: u16,
    }

    type PowerCallback = unsafe extern "system" fn(context: *mut c_void, kind: u32, setting: *mut c_void) -> u32;

    #[repr(C)]
    struct DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        callback: PowerCallback,
        context: *mut c_void,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn QueryUnbiasedInterruptTime(t: *mut u64) -> BOOL;
        fn GetTickCount64() -> u64;
        fn GetDiskFreeSpaceExW(dir: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> BOOL;
        fn GetUserDefaultUILanguage() -> u16;
        fn GetLocalTime(t: *mut SYSTEMTIME);
        fn FileTimeToSystemTime(ft: *const u64, st: *mut SYSTEMTIME) -> BOOL;
        fn SystemTimeToTzSpecificLocalTime(tz: *const c_void, utc: *const SYSTEMTIME, local: *mut SYSTEMTIME) -> BOOL;
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> BOOL>, add: BOOL) -> BOOL;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: HWND,
            menu: isize,
            inst: isize,
            param: *mut c_void,
        ) -> HWND;
        fn DefWindowProcW(h: HWND, m: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(m: *mut MSG, h: HWND, min: u32, max: u32) -> BOOL;
        fn TranslateMessage(m: *const MSG) -> BOOL;
        fn DispatchMessageW(m: *const MSG) -> isize;
        fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
        fn SendMessageTimeoutW(h: HWND, m: u32, w: usize, l: isize, flags: u32, timeout: u32, result: *mut usize) -> isize;
    }

    #[link(name = "powrprof")]
    extern "system" {
        fn PowerRegisterSuspendResumeNotification(
            flags: u32,
            recipient: *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
            handle: *mut *mut c_void,
        ) -> u32;
    }

    const CLASS: &str = "TaktPlatformWatcher";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const c_void, size: u32) -> i32;
        fn DwmFlush() -> i32;
        fn DwmGetCompositionTimingInfo(hwnd: HWND, info: *mut u8) -> i32;
    }

    /// When composition was last seen to finish (QPC).
    static COMPOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

    #[link(name = "kernel32")]
    extern "system" {
        fn QueryPerformanceCounter(v: *mut i64) -> BOOL;
        fn QueryPerformanceFrequency(v: *mut i64) -> BOOL;
    }

    fn qpc() -> i64 {
        let mut v = 0;
        unsafe { QueryPerformanceCounter(&mut v) };
        v
    }

    pub fn wait_frame() -> bool {
        let ok = unsafe { DwmFlush() == 0 };
        if ok {
            COMPOSED.store(qpc(), std::sync::atomic::Ordering::SeqCst);
        }
        ok
    }

    pub fn frame_timing() -> Option<super::FrameTiming> {
        // DWM_TIMING_INFO(pshpack1): cbSize, rateRefresh(u32×2), qpcRefreshPeriod(u64), rateCompose(u32×2), qpcVBlank(u64), …
        const SIZE: usize = 292;
        let mut b = [0u8; SIZE];
        b[..4].copy_from_slice(&(SIZE as u32).to_ne_bytes());
        let mut freq = 0i64;
        let ok = unsafe { DwmGetCompositionTimingInfo(0, b.as_mut_ptr()) == 0 && QueryPerformanceFrequency(&mut freq) != 0 };
        let at = |i: usize| i64::from_ne_bytes(b[i..i + 8].try_into().unwrap_or_default());
        let (period, vblank) = (at(12), at(28));
        if !ok || freq <= 0 || period <= 0 || period > freq / 10 {
            return None;
        }
        let d = |ticks: i64| std::time::Duration::from_secs_f64(ticks as f64 / freq as f64);
        let now = qpc();
        let since = (now - vblank).rem_euclid(period);
        Some(super::FrameTiming { period: d(period), since: d(since), composed: COMPOSED.load(std::sync::atomic::Ordering::SeqCst) >= now - since })
    }

    pub fn finish_drawing(hwnd: isize) {
        #[link(name = "gdi32")]
        extern "system" {
            fn GetPixel(dc: isize, x: i32, y: i32) -> u32;
        }
        #[link(name = "user32")]
        extern "system" {
            fn GetDC(hwnd: HWND) -> isize;
            fn ReleaseDC(hwnd: HWND, dc: isize) -> i32;
        }
        unsafe {
            let dc = GetDC(hwnd);
            if dc != 0 {
                GetPixel(dc, 0, 0);
                ReleaseDC(hwnd, dc);
            }
        }
    }

    pub fn hurry(on: bool) {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> BOOL;
        }
        const THREAD_PRIORITY_NORMAL: i32 = 0;
        const THREAD_PRIORITY_HIGHEST: i32 = 2;
        unsafe {
            SetThreadPriority(GetCurrentThread(), if on { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_NORMAL });
        }
    }

    pub fn shell_open(what: &str) -> std::io::Result<()> {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(hwnd: isize, verb: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize;
        }
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // Greater than 32 means success; anything else is an error code.
        match unsafe { ShellExecuteW(0, w("open").as_ptr(), w(what).as_ptr(), std::ptr::null(), std::ptr::null(), 1) } {
            33.. => Ok(()),
            e => Err(std::io::Error::from_raw_os_error(e as i32)),
        }
    }

    pub fn animations_enabled() -> bool {
        #[link(name = "user32")]
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, ini: u32) -> BOOL;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on: BOOL = 1;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut BOOL as *mut c_void, 0) == 0 || on != 0 }
    }

    pub fn set_caption_background(hwnd: isize, (r, g, b): (u8, u8, u8)) -> bool {
        const DWMWA_CAPTION_COLOR: u32 = 35;
        let c = r as u32 | (g as u32) << 8 | (b as u32) << 16;
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &c as *const u32 as *const c_void, 4) == 0 }
    }

    pub fn set_caption_color(hwnd: isize, caption: Option<(u8, u8, u8)>, text: Option<(u8, u8, u8)>) -> bool {
        const DWMWA_CAPTION_COLOR: u32 = 35;
        const DWMWA_TEXT_COLOR: u32 = 36;
        const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
        // COLORREF = 0x00BBGGRR
        let cref = |c: Option<(u8, u8, u8)>| c.map(|(r, g, b)| r as u32 | (g as u32) << 8 | (b as u32) << 16).unwrap_or(DWMWA_COLOR_DEFAULT);
        let (c, t) = (cref(caption), cref(text));
        unsafe {
            let a = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &c as *const u32 as *const c_void, 4) == 0;
            let b = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &t as *const u32 as *const c_void, 4) == 0;
            a && b
        }
    }

    pub fn set_dark_title_bar(hwnd: isize, dark: bool) -> bool {
        const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
        let v: BOOL = dark as BOOL;
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const BOOL as *const c_void, 4) == 0 }
    }

    pub fn system_prefers_dark() -> bool {
        const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
        const RRF_RT_REG_DWORD: u32 = 0x10;
        let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let name = wide("AppsUseLightTheme");
        let mut v: u32 = 1;
        let mut len = 4u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as *mut c_void, &mut len) };
        r == 0 && v == 0
    }

    pub fn preferred_languages() -> Vec<String> {
        const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
        const RRF_RT_REG_MULTI_SZ: u32 = 0x20;
        const LANG_KOREAN: u16 = 0x12;
        let (sub, name) = (wide("Control Panel\\International\\User Profile"), wide("Languages"));
        let mut buf = [0u16; 1024];
        let mut len = std::mem::size_of_val(&buf) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_MULTI_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len)
        };
        if r == 0 {
            let list: Vec<String> = buf.split(|c| *c == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect();
            if !list.is_empty() {
                return list;
            }
        }
        // the low 10 bits are the language, the rest is the region
        let display = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
        vec![if display == LANG_KOREAN { "ko" } else { "en" }.into()]
    }

    pub fn unbiased_ms() -> i64 {
        let mut t = 0u64;
        unsafe { QueryUnbiasedInterruptTime(&mut t) };
        (t / 10_000) as i64
    }

    pub fn free_space(dir: &std::path::Path) -> Option<u64> {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
        (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut available, &mut total, &mut free) } != 0).then_some(available)
    }

    pub fn tick_ms() -> i64 {
        unsafe { GetTickCount64() as i64 }
    }

    pub fn local_date() -> String {
        let mut t = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut t) };
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }

    pub fn to_local(utc_ms: i64) -> super::LocalTime {
        // in 100 ns units since 1601-01-01
        let ft = ((utc_ms.max(0) as u64) + 11_644_473_600_000) * 10_000;
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        unsafe {
            if FileTimeToSystemTime(&ft, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
                return super::LocalTime::default();
            }
        }
        super::LocalTime { year: local.wYear, month: local.wMonth, day: local.wDay, hour: local.wHour, minute: local.wMinute }
    }

    static HANDLER: OnceLock<Handler> = OnceLock::new();

    fn deliver(ev: PlatformEvent) {
        if let Some(h) = HANDLER.get() {
            h(ev);
        }
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
        if let Some(ev) = event_from_message(m, w) {
            deliver(ev);
            return match ev {
                PlatformEvent::QueryEndSession => 1, // do not block the shutdown
                PlatformEvent::EndSession { .. } => 0,
                _ => 1, // WM_POWERBROADCAST: TRUE
            };
        }
        DefWindowProcW(h, m, w, l)
    }

    unsafe extern "system" fn power_callback(_ctx: *mut c_void, kind: u32, _setting: *mut c_void) -> u32 {
        match kind as usize {
            super::msg::PBT_APMSUSPEND => deliver(PlatformEvent::Suspend),
            super::msg::PBT_APMRESUMESUSPEND | super::msg::PBT_APMRESUMEAUTOMATIC => deliver(PlatformEvent::Resume),
            _ => {}
        }
        0
    }

    pub fn start_watcher(handler: Handler) -> Result<(), String> {
        HANDLER.set(handler).map_err(|_| pick("통지 받기는 프로세스에 한 번만 시작한다", "the watcher can only start once").to_string())?;
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("takt-platform".into())
            .spawn(move || unsafe {
                let inst = GetModuleHandleW(std::ptr::null());
                let class = wide(CLASS);
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: wndproc,
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: inst,
                    hIcon: 0,
                    hCursor: 0,
                    hbrBackground: 0,
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class.as_ptr(),
                    hIconSm: 0,
                };
                if RegisterClassExW(&wc) == 0 {
                    let _ = tx.send(Err(pick("창 클래스 등록 실패", "window class registration failed").into()));
                    return;
                }
                // A message-only window does not receive broadcast messages such as WM_ENDSESSION, so create an invisible top-level window.
                let title = wide(&super::watcher_window_title(std::process::id()));
                let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, std::ptr::null_mut());
                if hwnd == 0 {
                    let _ = tx.send(Err(pick("통지 창 만들기 실패", "watcher window failed").into()));
                    return;
                }
                let params =
                    Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { callback: power_callback, context: std::ptr::null_mut() }));
                let mut reg = std::ptr::null_mut();
                let rc = PowerRegisterSuspendResumeNotification(2 /* DEVICE_NOTIFY_CALLBACK */, params, &mut reg);
                let _ = tx.send(if rc == 0 { Ok(()) } else { Err(tr!("전원 통지 등록 실패({})", "power notification registration failed ({})", rc)) });
                let mut m: MSG = std::mem::zeroed();
                while GetMessageW(&mut m, 0, 0, 0) > 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?
    }

    static CONSOLE_ONCE: Mutex<bool> = Mutex::new(false);

    unsafe extern "system" fn console_handler(kind: u32) -> BOOL {
        deliver(PlatformEvent::ConsoleCtrl(kind));
        1
    }

    pub fn watch_console() -> Result<(), String> {
        let mut once = CONSOLE_ONCE.lock().unwrap();
        if *once {
            return Ok(());
        }
        if unsafe { SetConsoleCtrlHandler(Some(console_handler), 1) } == 0 {
            return Err(pick("콘솔 신호 등록 실패", "console signal registration failed").into());
        }
        *once = true;
        Ok(())
    }

    pub fn send_to_watcher(pid: u32, message: u32, wparam: usize) -> Result<isize, String> {
        let class = wide(CLASS);
        let title = wide(&super::watcher_window_title(pid));
        let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
        if hwnd == 0 {
            return Err(tr!("프로세스 {}의 통지 창이 없습니다", "process {} has no watcher window", pid));
        }
        let mut result = 0usize;
        let ok = unsafe {
            SendMessageTimeoutW(hwnd, message, wparam, 0, 0x0002 /* SMTO_ABORTIFHUNG */, 10_000, &mut result)
        };
        if ok == 0 {
            return Err(pick("메시지 전달 실패(시간 초과)", "message timed out").into());
        }
        Ok(result as isize)
    }
}

#[cfg(not(windows))]
mod win {
    //! Outside Windows this only has to compile (Linux support is out of scope).
    use super::Handler;
    use takt_core::lang::pick;

    pub fn free_space(_: &std::path::Path) -> Option<u64> {
        None
    }
    pub fn unbiased_ms() -> i64 {
        0
    }
    pub fn tick_ms() -> i64 {
        0
    }
    pub fn local_date() -> String {
        "1970-01-01".into()
    }
    pub fn to_local(_: i64) -> super::LocalTime {
        super::LocalTime::default()
    }
    pub fn start_watcher(_: Handler) -> Result<(), String> {
        Err(pick("Windows 전용", "Windows only").into())
    }
    pub fn watch_console() -> Result<(), String> {
        Err(pick("Windows 전용", "Windows only").into())
    }
    pub fn send_to_watcher(_: u32, _: u32, _: usize) -> Result<isize, String> {
        Err(pick("Windows 전용", "Windows only").into())
    }
    pub fn preferred_languages() -> Vec<String> {
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()).take(1).collect()
    }
    pub fn system_prefers_dark() -> bool {
        false
    }
    pub fn set_caption_color(_: isize, _: Option<(u8, u8, u8)>, _: Option<(u8, u8, u8)>) -> bool {
        false
    }

    pub fn set_dark_title_bar(_: isize, _: bool) -> bool {
        false
    }

    pub fn set_caption_background(_: isize, _: (u8, u8, u8)) -> bool {
        false
    }

    pub fn wait_frame() -> bool {
        false
    }

    pub fn frame_timing() -> Option<super::FrameTiming> {
        None
    }

    pub fn finish_drawing(_: isize) {}

    pub fn hurry(_: bool) {}
    pub fn shell_open(_: &str) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn animations_enabled() -> bool {
        true
    }
}

#[cfg(test)]
mod frame_tests {
    use super::FrameTiming;
    use std::time::Duration;

    fn clear(period: f64, since: f64, composed: bool, need: f64) -> bool {
        let ms = |v: f64| Duration::from_secs_f64(v / 1000.0);
        FrameTiming { period: ms(period), since: ms(since), composed }.clear_for(ms(need))
    }

    #[test]
    fn paints_only_when_composition_is_done_and_there_is_time_before_the_next() {
        assert!(clear(16.7, 4.0, true, 7.0));
        assert!(!clear(16.7, 2.0, false, 7.0), "this frame's composition has not finished yet");
        assert!(!clear(16.7, 12.0, true, 7.0), "runs into the next composition");
        assert!(clear(16.7, 6.0, false, 7.0), "with no watching thread, from the point where a third has passed");
    }

    #[test]
    fn every_frame_has_a_window_to_start_even_if_painting_takes_longer() {
        // 144 Hz (6.9 ms per frame), or a PC so busy that painting takes 12 ms
        assert!(clear(6.9, 2.0, true, 7.0));
        assert!(!clear(6.9, 5.0, true, 7.0));
        assert!(clear(16.7, 5.0, true, 12.0));
        assert!(!clear(16.7, 9.0, true, 12.0));
    }
}
