//! platform(Windows): 03 문서 1절의 아래 상자.
//!
//! - [`SystemClock`]: 절전 제외 시계 + 절전 포함 시계 + UTC 벽시계.
//! - 절전·종료 통지를 [`PlatformEvent`]로 받아 [`to_action`]으로 core의 `Action`으로 바꾼다(3-5).
//!   통지 경로는 둘이다: 전원 콜백(`PowerRegisterSuspendResumeNotification`, Modern Standby에서도 오는 방식)과
//!   숨은 최상위 창의 메시지(`WM_POWERBROADCAST`, `WM_QUERYENDSESSION`, `WM_ENDSESSION`). 같은 절전이
//!   두 번 들어와도 core에서 무해하다(일시정지는 멱등).
//! - 데이터 위치(`%APPDATA%\<APP_ID>`), 현지 날짜(백업 파일 이름).
//!
//! - 단일 실행(4단계, [`instance`]). 트레이는 Slint의 `SystemTrayIcon`이 맡는다(앱 크레이트).
//! - 알림음(5단계, [`sound`]): 직접 합성 + `PlaySoundW`. 시스템 테마(라이트·다크) 읽기([`system_prefers_dark`]).
//!
//! - 플로팅 타이머 창 처리(6단계, [`floating`]), 로그인 때 자동 실행(6단계, [`autostart`]). Discord 활동 상태([`discord`]).
//! - 새 버전 확인에 쓰는 HTTPS 요청 하나([`https`]).
//!
//! 상태는 갖지 않는다.
//! Win32 함수는 필요한 몇 개만 직접 선언한다(외부 크레이트 없음).

use std::path::PathBuf;
use takt_core::lang::Lang;
use takt_core::{Action, Clock, Now};

pub mod autostart;
pub mod discord;
pub mod floating;
pub mod https;
pub mod instance;
pub mod sound;
pub use instance::{acquire_single_instance, instance_name, quit_and_wait, send_to_first, serve_commands, InstanceGuard};

/// 폴더나 문서를 탐색기로 연다(사용자가 정해 둔 프로그램으로 열림).
pub fn open_path(p: &std::path::Path) -> std::io::Result<()> {
    let explorer = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()).join("explorer.exe");
    std::process::Command::new(explorer).arg(p).spawn().map(|_| ())
}

/// 웹 페이지를 기본 브라우저로 연다. `https://` 주소만 받는다.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !url.starts_with("https://") {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    win::shell_open(url)
}

/// Windows가 보내는 통지(앱이 알아야 하는 것만).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    /// 절전·최대절전 진입.
    Suspend,
    /// 절전에서 복귀.
    Resume,
    /// "종료해도 되나?" 질문(WM_QUERYENDSESSION). 이후 취소될 수 있다.
    QueryEndSession,
    /// 종료·재시작·로그오프가 확정됐는지(`ending`) 또는 취소됐는지(WM_ENDSESSION).
    EndSession { ending: bool },
    /// 모니터 연결·해상도·배율 또는 작업 표시줄 자리가 바뀌었다(플로팅 창이 화면 밖에 남지 않게, 6단계).
    DisplayChange,
    /// 콘솔 창 닫기·Ctrl+C·로그오프·종료(명령줄 실행기용). 값은 CTRL_* 종류.
    ConsoleCtrl(u32),
}

/// 통지 → core 동작. 앱은 이 동작을 타이머 서비스에 보내고, 저장이 끝날 때까지 통지 처리를 붙잡는다
/// (Windows는 통지 처리가 끝나면 곧 절전하거나 프로세스를 끝낸다).
///
/// - 절전 진입 → `SystemSuspend`(일시정지로 저장). 복귀 → `SystemResume`(자동 재개 없음, D-04).
/// - 종료 질문은 취소될 수 있으므로 일시정지하지 않는다(`None`). 확정(`ending`)되면 `Shutdown`.
/// - 콘솔 종료 신호 → `Shutdown`.
pub fn to_action(ev: PlatformEvent) -> Option<Action> {
    match ev {
        PlatformEvent::Suspend => Some(Action::SystemSuspend),
        PlatformEvent::Resume => Some(Action::SystemResume),
        PlatformEvent::QueryEndSession => None,
        PlatformEvent::EndSession { ending: true } => Some(Action::Shutdown),
        PlatformEvent::EndSession { ending: false } => None,
        PlatformEvent::DisplayChange => None, // 타이머와 무관
        PlatformEvent::ConsoleCtrl(_) => Some(Action::Shutdown),
    }
}

/// Windows 메시지 번호(시험과 명령줄 실행기의 가상 통지용).
pub mod msg {
    pub const WM_QUERYENDSESSION: u32 = 0x0011;
    pub const WM_ENDSESSION: u32 = 0x0016;
    pub const WM_DISPLAYCHANGE: u32 = 0x007E;
    pub const WM_POWERBROADCAST: u32 = 0x0218;
    pub const PBT_APMSUSPEND: usize = 0x0004;
    pub const PBT_APMRESUMESUSPEND: usize = 0x0007;
    pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
}

/// 창 메시지 하나를 통지로 바꾼다(창 프로시저가 쓰는 순수 함수).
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

/// 데이터 폴더 `%APPDATA%\<APP_ID>`(P-17).
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(takt_core::APP_ID))
}

/// 앱 이름이 바뀌기 전의 데이터 폴더들(최근 이름부터). 있는지는 보지 않는다.
pub fn old_data_dirs() -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) else { return Vec::new() };
    takt_core::old_app_ids().map(|id| base.join(id)).collect()
}

/// 이 폴더가 있는 디스크에서 지금 사용자가 쓸 수 있는 빈 공간(바이트).
pub fn free_space(dir: &std::path::Path) -> Option<u64> {
    win::free_space(dir)
}

fn wall_now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// 실제 시계.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Now {
        Now { mono_ms: win::unbiased_ms(), boot_ms: win::tick_ms(), wall_ms: wall_now_ms() }
    }
}

/// 현지 날짜 `YYYY-MM-DD`(하루 한 번 백업 파일 이름).
pub fn local_date() -> String {
    win::local_date()
}

/// 현지 시각의 각 부분(화면 표시용).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}

/// UTC 유닉스 ms → 현지 시각(Windows 시간대 설정, 그 날짜의 일광 절약 시간 반영).
pub fn to_local(utc_ms: i64) -> LocalTime {
    win::to_local(utc_ms)
}

/// Windows "앱 모드"가 다크인지(설정 → 개인 설정 → 색 → 기본 앱 모드). 읽을 수 없으면 라이트로 본다.
pub fn system_prefers_dark() -> bool {
    win::system_prefers_dark()
}

/// 사용자의 언어 설정에 맞는 화면 언어.
///
/// Windows는 설정 → 시간 및 언어 → 언어의 "기본 설정 언어" 목록을 먼저 본다("앱은 이 목록에서 지원하는 첫 언어로
/// 표시됩니다"). Windows 표시 언어와 다를 수 있다. 목록을 못 읽으면 표시 언어. 다른 OS는 `LC_ALL`·`LC_MESSAGES`·`LANG`.
pub fn system_language() -> Lang {
    Lang::from_preferred(win::preferred_languages())
}

/// 창 제목 표시줄을 다크로 그릴지 정한다(`DWMWA_USE_IMMERSIVE_DARK_MODE`, Windows 11). 창 핸들은 앱이 준다.
/// 돌려준 값은 성공했는지.
pub fn set_dark_title_bar(hwnd: isize, dark: bool) -> bool {
    win::set_dark_title_bar(hwnd, dark)
}

/// 창 제목 표시줄 바탕색과 글자색(`DWMWA_CAPTION_COLOR`·`DWMWA_TEXT_COLOR`, Windows 11 22000 이상).
/// `None`이면 Windows 기본색으로 돌린다. 돌려준 값은 성공했는지(Windows 10에서는 실패하고 기본색 그대로).
pub fn set_caption_color(hwnd: isize, caption: Option<(u8, u8, u8)>, text: Option<(u8, u8, u8)>) -> bool {
    win::set_caption_color(hwnd, caption, text)
}

/// 이미 칠한 제목 표시줄의 바탕색만 바꾼다(색이 섞이는 동안 여러 번 부른다).
pub fn set_caption_background(hwnd: isize, rgb: (u8, u8, u8)) -> bool {
    win::set_caption_background(hwnd, rgb)
}

/// Windows가 다음 화면을 합성할 때까지 기다린다(`DwmFlush`). 화면 스레드에서 부르지 않는다.
/// 합성을 기다릴 수 없으면 한 화면쯤 쉰다.
pub fn wait_frame() {
    if !win::wait_frame() {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// 그리기를 Windows의 합성과 겹치지 않게 한다: 이번 화면의 합성이 끝났고 다음 합성까지 `need`(그리는 데 걸릴 시간)가
/// 남은 때까지 쉰다. 길어야 화면 두 장이고, 합성 시각을 모르면 쉬지 않는다.
pub fn avoid_frame_edge(need: std::time::Duration) {
    let began = std::time::Instant::now();
    while let Some(f) = win::frame_timing() {
        if f.clear_for(need) || began.elapsed() > f.period * 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_micros(300));
    }
}

/// 창에 그린 것(GDI)을 Windows가 모아 두지 않고 다음 합성에 넣게 한다. 창의 한 점을 되읽으면 그 창에 밀린 그리기가 끝난다.
pub fn finish_drawing(hwnd: isize) {
    win::finish_drawing(hwnd)
}

/// 지금이 화면 한 장의 어디쯤인지.
struct FrameTiming {
    period: std::time::Duration,
    /// 마지막 vblank에서 지난 시간.
    since: std::time::Duration,
    /// 그 vblank 뒤의 합성이 끝난 것을 [`wait_frame`]이 보았는지.
    composed: bool,
}

impl FrameTiming {
    fn clear_for(&self, need: std::time::Duration) -> bool {
        // 합성을 지켜보는 스레드가 없을 때는 화면 1/3이 지나면 끝난 것으로 본다(잰 값은 1.3~4 ms).
        let composed = self.composed || self.since >= self.period / 3;
        // 주사율이 높거나 PC가 바빠 한 장 안에 못 그릴 것 같으면, 합성이 끝나자마자 시작하는 데까지만 맞춘다.
        composed && self.since <= self.period.saturating_sub(need).max(self.period * 2 / 5)
    }
}

/// 이 스레드를 잠깐 먼저 돌게 한다(`false`면 원래대로).
pub fn hurry(on: bool) {
    win::hurry(on)
}

/// Windows 설정의 "애니메이션 효과"가 켜져 있는지.
pub fn animations_enabled() -> bool {
    win::animations_enabled()
}

pub type Handler = std::sync::Arc<dyn Fn(PlatformEvent) + Send + Sync>;

/// 통지 받기를 시작한다(프로세스에 한 번). 숨은 창을 가진 스레드를 하나 띄우고 전원 콜백을 등록한다.
/// `handler`는 그 스레드(또는 시스템 스레드)에서 불린다. 저장이 끝날 때까지 돌아오지 않아야 한다.
pub fn start_watcher(handler: Handler) -> Result<(), String> {
    win::start_watcher(handler)
}

/// 콘솔 종료 신호(Ctrl+C, 창 닫기, 로그오프, 종료)도 통지로 받는다(명령줄 실행기용).
pub fn watch_console() -> Result<(), String> {
    win::watch_console()
}

/// 이 프로세스의 숨은 통지 창 제목(다른 프로세스가 찾을 때 쓴다).
pub fn watcher_window_title(pid: u32) -> String {
    format!("takt-platform-{}", pid)
}

/// 시험용 가상 통지: 프로세스 `pid`의 숨은 통지 창에 메시지를 보내고 창의 답을 돌려준다.
/// 실제 Windows가 보내는 것과 같은 경로(창 프로시저)를 지난다. 앱 자신의 창에만 보낸다.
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

    /// 마지막으로 합성이 끝난 것을 본 때(QPC).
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
        // 32보다 크면 성공이고, 그 이하는 오류 번호다.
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
        // 낮은 10비트가 언어, 나머지는 지역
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
        // 1601-01-01부터의 100 ns 단위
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
                PlatformEvent::QueryEndSession => 1, // 종료를 막지 않는다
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
                // 메시지 전용 창은 WM_ENDSESSION 같은 방송 메시지를 받지 못하므로 보이지 않는 최상위 창을 만든다.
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
    //! Windows 밖에서는 컴파일만 되게 한다(Linux 지원은 범위 밖, NFR-04).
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
        assert!(!clear(16.7, 2.0, false, 7.0), "이번 합성이 아직 안 끝남");
        assert!(!clear(16.7, 12.0, true, 7.0), "다음 합성에 걸침");
        assert!(clear(16.7, 6.0, false, 7.0), "지켜보는 스레드가 없으면 1/3이 지났을 때부터");
    }

    #[test]
    fn every_frame_has_a_window_to_start_even_if_painting_takes_longer() {
        // 144 Hz(한 장 6.9 ms), 또는 PC가 바빠 그리는 데 12 ms
        assert!(clear(6.9, 2.0, true, 7.0));
        assert!(!clear(6.9, 5.0, true, 7.0));
        assert!(clear(16.7, 5.0, true, 12.0));
        assert!(!clear(16.7, 9.0, true, 12.0));
    }
}
