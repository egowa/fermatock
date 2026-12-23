//! 단일 실행(4-5, P-13): 두 번째 실행은 첫 실행에 명령 한 줄("show")을 넘기고 끝난다.
//!
//! - 첫 실행인지: 이름 붙은 뮤텍스(`Local\…`, 로그인 세션 안에서만 보임).
//! - 명령 전달: 이름 붙은 파이프(원격 연결 거부). 세션 번호를 이름에 넣어 다른 로그인 사용자와 섞이지 않는다.
//! - 두 번째 실행이 "앞으로 나올 권리"를 첫 실행에 넘긴다(`AllowSetForegroundWindow`). 그래야 기존 창이 맨 앞에 온다.
//!
//! 이름은 저장 파일 경로에서 만든다([`instance_name`]). 같은 저장 파일을 두 프로세스가 동시에 쓰지 않게 하는 것이
//! 목적이므로, 시험용으로 다른 파일을 쓰는 실행은 실제 앱과 서로 막지 않는다.

use std::path::Path;

/// 저장 파일 경로 → 단일 실행 이름. 대소문자·구분자 차이는 같은 파일로 본다.
pub fn instance_name(db_path: &Path) -> String {
    let norm = db_path.to_string_lossy().replace('/', "\\").to_lowercase();
    // FNV-1a 64비트(실행할 때마다 같은 값이어야 하므로 표준 라이브러리의 무작위 해시를 쓰지 않는다)
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in norm.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // 앞 글자는 앱 이름이 바뀌어도 그대로 둔다. 옛 이름의 앱을 이 이름으로 찾아 끝내고 막는다(docs/14-rename.md).
    format!("Takt.{:016x}", h)
}

/// 첫 실행이 쥐고 있는 표식. 떨어뜨리면(프로세스가 끝나면) 다음 실행이 첫 실행이 된다.
pub struct InstanceGuard {
    #[allow(dead_code)]
    handle: isize,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        imp::close(self.handle);
    }
}

/// 첫 실행이면 `Some`. 이미 같은 이름이 떠 있으면 `None`.
pub fn acquire_single_instance(name: &str) -> Option<InstanceGuard> {
    imp::acquire(name).map(|handle| InstanceGuard { handle })
}

/// 두 번째 실행이 첫 실행에 명령 한 줄을 넘긴다(최대 약 2초 기다림). 전달했으면 true.
pub fn send_to_first(name: &str, cmd: &str) -> bool {
    imp::send(name, cmd)
}

/// 떠 있는 앱에 "quit"을 보내고(진행 중이면 일시정지로 저장, AC-10) 끝날 때까지 기다린다. 끝났거나 처음부터 없으면 true.
pub fn quit_and_wait(name: &str, limit: std::time::Duration) -> bool {
    if acquire_single_instance(name).is_some() {
        return true;
    }
    let end = std::time::Instant::now() + limit;
    send_to_first(name, "quit");
    while std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if acquire_single_instance(name).is_some() {
            // 표식은 프로세스가 끝나기 직전에 풀린다. 실행 파일 잠금까지 풀리게 조금 더 기다린다.
            std::thread::sleep(std::time::Duration::from_millis(500));
            return true;
        }
    }
    false
}

/// 첫 실행이 명령을 기다린다. 받은 명령마다 `on_cmd`를 부른다(별도 스레드에서).
pub fn serve_commands(name: &str, on_cmd: Box<dyn Fn(String) + Send>) -> Result<(), String> {
    imp::serve(name, on_cmd)
}

#[cfg(windows)]
#[allow(non_snake_case)]
mod imp {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attr: *mut c_void, initial_owner: i32, name: *const u16) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h: isize) -> i32;
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_size: u32,
            in_size: u32,
            timeout: u32,
            attr: *mut c_void,
        ) -> isize;
        fn ConnectNamedPipe(h: isize, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(h: isize) -> i32;
        fn ReadFile(h: isize, buf: *mut u8, len: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_NO_DATA: u32 = 232;
    const INVALID_HANDLE: isize = -1;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn pipe_path(name: &str) -> String {
        let mut session = 0u32;
        unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
        format!(r"\\.\pipe\{}.s{}", name, session)
    }

    pub fn acquire(name: &str) -> Option<isize> {
        let h = unsafe { CreateMutexW(std::ptr::null_mut(), 0, wide(&format!("Local\\{}", name)).as_ptr()) };
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if h == 0 {
            return None;
        }
        if already {
            unsafe { CloseHandle(h) };
            return None;
        }
        Some(h)
    }

    pub fn close(h: isize) {
        unsafe { CloseHandle(h) };
    }

    pub fn send(name: &str, cmd: &str) -> bool {
        use std::io::Write;
        unsafe { AllowSetForegroundWindow(u32::MAX /* ASFW_ANY */) };
        let path = pipe_path(name);
        for _ in 0..40 {
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&path) {
                return f.write_all(cmd.as_bytes()).is_ok();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    pub fn serve(name: &str, on_cmd: Box<dyn Fn(String) + Send>) -> Result<(), String> {
        let path = wide(&pipe_path(name));
        std::thread::Builder::new()
            .name("takt-instance".into())
            .spawn(move || loop {
                let h = unsafe {
                    CreateNamedPipeW(
                        path.as_ptr(),
                        0x0000_0001, // PIPE_ACCESS_INBOUND
                        0x0000_0008, // PIPE_REJECT_REMOTE_CLIENTS (바이트 모드, 기다림)
                        1,
                        0,
                        4096,
                        0,
                        std::ptr::null_mut(),
                    )
                };
                if h == 0 || h == INVALID_HANDLE {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
                // 기다리기 전에 이미 붙었거나(PIPE_CONNECTED), 명령을 쓰고 끊기까지 했을 수 있다(NO_DATA). 쓴 것은 남아 있으니 읽는다.
                let connected = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0
                    || matches!(unsafe { GetLastError() }, ERROR_PIPE_CONNECTED | ERROR_NO_DATA);
                if connected {
                    let mut data = Vec::new();
                    let mut buf = [0u8; 1024];
                    loop {
                        let mut n = 0u32;
                        let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) };
                        if ok == 0 || n == 0 || data.len() > 4096 {
                            break;
                        }
                        data.extend_from_slice(&buf[..n as usize]);
                    }
                    let cmd = String::from_utf8_lossy(&data).trim().to_string();
                    if !cmd.is_empty() {
                        on_cmd(cmd);
                    }
                }
                unsafe {
                    DisconnectNamedPipe(h);
                    CloseHandle(h);
                }
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn acquire(_: &str) -> Option<isize> {
        Some(0)
    }
    pub fn close(_: isize) {}
    pub fn send(_: &str, _: &str) -> bool {
        false
    }
    pub fn serve(_: &str, _: Box<dyn Fn(String) + Send>) -> Result<(), String> {
        Err(takt_core::lang::pick("Windows 전용", "Windows only").into())
    }
}
