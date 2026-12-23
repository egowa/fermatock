//! Single instance (P-13): a second launch passes a one-line command ("show") to the first instance and exits.
//!
//! - Whether this is the first instance: a named mutex (`Local\...`, visible only inside the sign-in session).
//! - Passing the command: a named pipe (remote connections are rejected). The session number is part of the name, so it does
//!   not get mixed up with another signed-in user.
//! - The second instance hands the "right to come to the foreground" to the first (`AllowSetForegroundWindow`). Only then
//!   does the existing window come to the front.
//!
//! The name is made from the path of the database file ([`instance_name`]). The purpose is to keep two processes from using
//! the same database file at the same time, so a run that uses a different file for a test and the real app do not block each other.

use std::path::Path;

/// Database file path → single-instance name. Differences in case and in separators count as the same file.
pub fn instance_name(db_path: &Path) -> String {
    let norm = db_path.to_string_lossy().replace('/', "\\").to_lowercase();
    // FNV-1a 64-bit (the value has to be the same on every run, so the standard library's randomized hash is not used)
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in norm.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // The leading text stays the same even though the app was renamed. The app under its old name is found by this name, closed
    // and blocked (docs/rename.md).
    format!("Takt.{:016x}", h)
}

/// The marker that the first instance holds. When it is dropped (the process ends), the next launch becomes the first instance.
pub struct InstanceGuard {
    #[allow(dead_code)]
    handle: isize,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        imp::close(self.handle);
    }
}

/// `Some` if this is the first instance. `None` if the same name is already running.
pub fn acquire_single_instance(name: &str) -> Option<InstanceGuard> {
    imp::acquire(name).map(|handle| InstanceGuard { handle })
}

/// The second instance passes a one-line command to the first (waits up to about 2 seconds). True if it was delivered.
pub fn send_to_first(name: &str, cmd: &str) -> bool {
    imp::send(name, cmd)
}

/// Sends "quit" to the running app (a running session is saved as paused) and waits until it exits. True if it exited or was
/// not running in the first place.
pub fn quit_and_wait(name: &str, limit: std::time::Duration) -> bool {
    if acquire_single_instance(name).is_some() {
        return true;
    }
    let end = std::time::Instant::now() + limit;
    send_to_first(name, "quit");
    while std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if acquire_single_instance(name).is_some() {
            // The marker is released just before the process ends. Wait a little longer so that the lock on the executable is
            // released too.
            std::thread::sleep(std::time::Duration::from_millis(500));
            return true;
        }
    }
    false
}

/// The first instance waits for commands. Calls `on_cmd` for every command received (on a separate thread).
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
                        0x0000_0008, // PIPE_REJECT_REMOTE_CLIENTS (byte mode, blocking)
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
                // The client may already have connected before the wait (PIPE_CONNECTED), or may even have written its command
                // and disconnected (NO_DATA). What it wrote is still there, so read it.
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
