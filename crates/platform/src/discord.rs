//! Discord status (Rich Presence): hands the status to the Discord app running on this PC over a named pipe
//! (see docs/discord-presence.md).
//!
//! - "RPC over IPC" in Discord's official documentation: open one of `\\.\pipe\discord-ipc-0` to `9` and exchange an 8-byte
//!   header (kind, length: 32-bit little endian) followed by JSON. Once the handshake (HANDSHAKE) is answered, send
//!   `SET_ACTIVITY`. The app opens no socket.
//! - There is one thread, only while the feature is in use, and it sleeps until what to send changes or Discord speaks. The
//!   function on the app side ([`Presence::set`]) only stores the value and returns at once, so the timer and the interface do
//!   not wait even when Discord is absent or hung.
//! - If Discord is not there, it is looked for again every [`Config::retry`] (only while there is something to show). If Discord
//!   exits in the middle, the broken connection is noticed at once and the search starts again.
//! - What Discord sends back (the account name and so on) is discarded unread.

use std::time::Duration;

/// The beginning of the name of the pipe that Discord opens. A digit 0 to 9 follows.
pub const PIPE_PREFIX: &str = "discord-ipc-";
/// Send again only when the end time differs by more than this (the 1-second difference that rounding to seconds causes is ignored).
const END_SLACK_S: i64 = 2;

/// Everything that is shown in Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    /// First line. Discord accepts a length of 2 to 128 characters.
    pub details: String,
    /// Second line. Not sent when empty.
    pub state: String,
    /// End time (Unix seconds). Discord uses it to show the remaining time counting down.
    pub end_unix_s: Option<i64>,
}

impl Activity {
    /// Whether what is shown is the same (so nothing has to be sent again).
    pub fn same_as(&self, o: &Activity) -> bool {
        self.details == o.details
            && self.state == o.state
            && match (self.end_unix_s, o.end_unix_s) {
                (Some(a), Some(b)) => (a - b).abs() <= END_SLACK_S,
                (a, b) => a == b,
            }
    }
}

fn same(a: &Option<Activity>, b: &Option<Activity>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same_as(b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The application ID (a number) from the Discord developer portal. It is not a secret.
    pub app_id: String,
    /// The beginning of the pipe name ([`PIPE_PREFIX`]). Tests pass a different name.
    pub pipe: String,
    /// The interval for looking again when Discord was not found.
    pub retry: Duration,
    /// The interval for trying again when Discord refused (a wrong ID, for example).
    pub retry_refused: Duration,
    /// At most [`BURST`] sends within this time (the limit in Discord's documentation: 5 in 20 seconds).
    pub window: Duration,
    /// The limit for waiting for the handshake reply or for a write.
    pub io_timeout: Duration,
}

pub const BURST: usize = 5;

impl Config {
    pub fn new(app_id: &str, pipe: &str) -> Config {
        Config {
            app_id: app_id.into(),
            pipe: pipe.into(),
            retry: Duration::from_secs(15),
            retry_refused: Duration::from_secs(300),
            window: Duration::from_millis(20_500),
            io_timeout: Duration::from_secs(3),
        }
    }
}

/// The current connection state (for tests and for the status record).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Link {
    /// Turned off, or there has been nothing to send yet. There is no thread.
    #[default]
    Off,
    /// Looking for Discord.
    Searching,
    Connected,
}

impl Link {
    pub fn as_str(self) -> &'static str {
        match self {
            Link::Off => "off",
            Link::Searching => "searching",
            Link::Connected => "connected",
        }
    }
}

// ---- The text that is exchanged (pure functions) ----

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
/// A reply longer than this is taken as not coming from Discord, and the connection is dropped.
const MAX_FRAME: usize = 1 << 20;

pub fn frame(op: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + body.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// Something that is not Discord speaking (an unknown kind, a length that makes no sense).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Garbage;

/// Takes one complete frame out of the accumulated bytes. `Ok(None)` if it has not fully arrived yet.
pub fn take_frame(buf: &mut Vec<u8>) -> Result<Option<(u32, Vec<u8>)>, Garbage> {
    let Some(head) = buf.first_chunk::<8>() else { return Ok(None) };
    let [a, b, c, d, e, f, g, h] = *head;
    let (op, len) = (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h]) as usize);
    if op > OP_PONG || len > MAX_FRAME {
        return Err(Garbage);
    }
    if buf.len() < 8 + len {
        return Ok(None);
    }
    let body = buf[8..8 + len].to_vec();
    buf.drain(..8 + len);
    Ok(Some((op, body)))
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn handshake_json(app_id: &str) -> String {
    format!("{{\"v\":1,\"client_id\":{}}}", json_str(app_id))
}

/// The `SET_ACTIVITY` command. Without `activity` the field is left out, which clears the status (the same way Discord's old
/// official library does it).
pub fn activity_json(pid: u32, activity: Option<&Activity>, nonce: u64) -> String {
    let body = activity.map_or(String::new(), |a| {
        let state = if a.state.is_empty() { String::new() } else { format!(",\"state\":{}", json_str(&a.state)) };
        let end = a.end_unix_s.map_or(String::new(), |e| format!(",\"timestamps\":{{\"end\":{}}}", e));
        format!(",\"activity\":{{\"details\":{}{}{}}}", json_str(&a.details), state, end)
    });
    format!("{{\"cmd\":\"SET_ACTIVITY\",\"nonce\":\"{}\",\"args\":{{\"pid\":{}{}}}}}", nonce, pid, body)
}

pub use imp::{Flush, Presence};

#[cfg(windows)]
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod imp {
    use super::*;
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};
    use std::thread::JoinHandle;
    use std::time::Instant;

    type HANDLE = isize;

    #[repr(C)]
    #[derive(Default)]
    struct OVERLAPPED {
        Internal: usize,
        InternalHigh: usize,
        Offset: u32,
        OffsetHigh: u32,
        hEvent: HANDLE,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, sec: *mut c_void, create: u32, flags: u32, template: HANDLE) -> HANDLE;
        fn ReadFile(h: HANDLE, buf: *mut u8, len: u32, read: *mut u32, ov: *mut c_void) -> i32;
        fn WriteFile(h: HANDLE, buf: *const u8, len: u32, written: *mut u32, ov: *mut OVERLAPPED) -> i32;
        fn GetOverlappedResult(h: HANDLE, ov: *mut OVERLAPPED, n: *mut u32, wait: i32) -> i32;
        fn CancelIoEx(h: HANDLE, ov: *mut OVERLAPPED) -> i32;
        fn CreateEventW(sec: *mut c_void, manual: i32, initial: i32, name: *const u16) -> HANDLE;
        fn SetEvent(h: HANDLE) -> i32;
        fn WaitForMultipleObjects(n: u32, h: *const HANDLE, all: i32, ms: u32) -> u32;
        fn WaitForSingleObject(h: HANDLE, ms: u32) -> u32;
        fn CloseHandle(h: HANDLE) -> i32;
        fn GetLastError() -> u32;
    }

    const INVALID_HANDLE: HANDLE = -1;
    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    /// Keeps the other end of the pipe from impersonating this user (it can only identify the user).
    const SECURITY_IDENTIFICATION: u32 = 0x0010_0000 | 0x0001_0000;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = u32::MAX;

    /// One handle. Closed when dropped.
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn event(manual: bool) -> Option<Owned> {
        let h = unsafe { CreateEventW(std::ptr::null_mut(), manual as i32, 0, std::ptr::null()) };
        (h != 0).then_some(Owned(h))
    }

    /// Rounds up, so that a remaining 0.x ms is not cut to 0 and the loop does not spin.
    fn wait_ms(d: Option<Duration>) -> u32 {
        d.map_or(INFINITE, |d| (d.as_micros().div_ceil(1000)).min(INFINITE as u128 - 1) as u32)
    }

    /// One pending read. The kernel writes into this memory, so it does not move while the connection is alive (`Box`).
    struct Read {
        ov: OVERLAPPED,
        buf: [u8; 2048],
    }

    /// The pipe connected to Discord. One read is always pending, so `readable` is signaled when a reply arrives or the
    /// connection breaks.
    struct Conn {
        pipe: Owned,
        readable: Owned,
        written: Owned,
        read: Box<Read>,
        /// Whether a read is really pending. Waiting for a read that is not pending to finish would block forever.
        reading: bool,
        inbox: Vec<u8>,
        timeout: Duration,
    }

    impl Conn {
        fn open(name: &str, timeout: Duration) -> Option<Conn> {
            let path: Vec<u16> = format!(r"\\.\pipe\{}", name).encode_utf16().chain([0]).collect();
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_IDENTIFICATION;
            let h = unsafe { CreateFileW(path.as_ptr(), GENERIC_READ_WRITE, 0, std::ptr::null_mut(), OPEN_EXISTING, flags, 0) };
            if h == INVALID_HANDLE {
                return None;
            }
            let pipe = Owned(h);
            let (readable, written) = (event(true)?, event(true)?);
            let ov = OVERLAPPED { hEvent: readable.0, ..Default::default() };
            let mut c = Conn { pipe, readable, written, read: Box::new(Read { ov, buf: [0; 2048] }), reading: false, inbox: Vec::new(), timeout };
            c.start_read().then_some(c)
        }

        fn start_read(&mut self) -> bool {
            let r = &mut *self.read;
            let ok = unsafe { ReadFile(self.pipe.0, r.buf.as_mut_ptr(), r.buf.len() as u32, std::ptr::null_mut(), &mut r.ov as *mut OVERLAPPED as *mut c_void) };
            self.reading = ok != 0 || unsafe { GetLastError() } == ERROR_IO_PENDING;
            self.reading
        }

        /// After `readable` is signaled: stores what arrived and starts the next read. False if the connection is broken.
        fn absorb(&mut self) -> bool {
            let mut n = 0u32;
            self.reading = false;
            if unsafe { GetOverlappedResult(self.pipe.0, &mut self.read.ov, &mut n, 0) } == 0 || n == 0 {
                return false;
            }
            self.inbox.extend_from_slice(&self.read.buf[..n as usize]);
            self.start_read()
        }

        /// Writes everything in one go. If the other end does not take it, waits only up to the limit and gives up (the
        /// connection then has to be dropped).
        fn write(&mut self, bytes: &[u8]) -> bool {
            let mut ov = OVERLAPPED { hEvent: self.written.0, ..Default::default() };
            let mut n = 0u32;
            unsafe {
                if WriteFile(self.pipe.0, bytes.as_ptr(), bytes.len() as u32, std::ptr::null_mut(), &mut ov) == 0
                    && GetLastError() != ERROR_IO_PENDING
                {
                    return false;
                }
                if WaitForSingleObject(self.written.0, wait_ms(Some(self.timeout))) != WAIT_OBJECT_0 {
                    CancelIoEx(self.pipe.0, &mut ov);
                }
                // Even after canceling, wait until the kernel has let go of the buffer.
                GetOverlappedResult(self.pipe.0, &mut ov, &mut n, 1) != 0 && n as usize == bytes.len()
            }
        }

        /// Handles the frames that have fully arrived. Answers PING and discards the rest without looking at the contents.
        fn drain(&mut self) -> Heard {
            let mut heard = Heard::Nothing;
            loop {
                match take_frame(&mut self.inbox) {
                    Ok(None) => return heard,
                    Ok(Some((OP_CLOSE, _))) => return Heard::Refused,
                    Ok(Some((OP_PING, body))) => {
                        if !self.write(&frame(OP_PONG, &body)) {
                            return Heard::Broken;
                        }
                    }
                    Ok(Some((OP_FRAME, _))) => heard = Heard::Answer,
                    Ok(Some(_)) => {}
                    Err(Garbage) => return Heard::Broken,
                }
            }
        }

        /// Sends the handshake and waits for the reply.
        fn greet(&mut self, app_id: &str, sh: &Shared) -> Heard {
            if !self.write(&frame(OP_HANDSHAKE, handshake_json(app_id).as_bytes())) {
                return Heard::Broken;
            }
            let end = Instant::now() + self.timeout;
            loop {
                match self.drain() {
                    Heard::Nothing => {}
                    h => return h,
                }
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() || sh.lock().stop {
                    return Heard::Broken;
                }
                // Also wait on the wake signal, so that turning the feature off in the middle stops this at once (the signal
                // does not have to be set again: the state is read again later).
                let hs = [self.readable.0, sh.wake.0];
                if unsafe { WaitForMultipleObjects(2, hs.as_ptr(), 0, wait_ms(Some(left))) } == WAIT_OBJECT_0 && !self.absorb() {
                    return Heard::Broken;
                }
            }
        }
    }

    impl Drop for Conn {
        fn drop(&mut self) {
            if !self.reading {
                return;
            }
            let mut n = 0u32;
            unsafe {
                CancelIoEx(self.pipe.0, &mut self.read.ov);
                // Let go of the buffer only after the pending read has finished.
                GetOverlappedResult(self.pipe.0, &mut self.read.ov, &mut n, 1);
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Heard {
        Nothing,
        Answer,
        Refused,
        Broken,
    }

    /// The times of the recent sends. Keeps them within [`BURST`] per period. It carries over when the feature is turned off and on.
    #[derive(Default)]
    struct Limiter(VecDeque<Instant>);
    impl Limiter {
        /// `None` if sending is allowed now, otherwise the time to wait.
        fn wait(&mut self, window: Duration) -> Option<Duration> {
            let now = Instant::now();
            while self.0.front().is_some_and(|t| now.duration_since(*t) >= window) {
                self.0.pop_front();
            }
            if self.0.len() < BURST {
                return None;
            }
            self.0.front().map(|t| window.saturating_sub(now.duration_since(*t)))
        }
        fn note(&mut self) {
            self.0.push_back(Instant::now());
        }
    }

    #[derive(Default)]
    struct State {
        want: Option<Activity>,
        /// Goes up every time `want` changes. When `done` has caught up, everything that can be done has been done.
        seq: u64,
        done: u64,
        stop: bool,
        finished: bool,
        link: Link,
    }

    struct Shared {
        state: Mutex<State>,
        settled: Condvar,
        /// The signal with which the app wakes the thread (auto-reset).
        wake: Owned,
    }

    impl Shared {
        fn lock(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }
        fn wait_until(&self, limit: Duration, done: impl Fn(&State) -> bool) -> bool {
            let r = self.settled.wait_timeout_while(self.lock(), limit, |s| !done(s));
            r.map(|(_, t)| !t.timed_out()).unwrap_or(false)
        }
    }

    /// Used to wait briefly until what was sent has reached Discord, for example just before sleep. Call it from a thread other
    /// than the UI thread.
    pub struct Flush(Arc<Shared>, u64);
    impl Flush {
        /// True if it arrived or there is no Discord. False if `limit` is exceeded.
        pub fn wait(&self, limit: Duration) -> bool {
            self.0.wait_until(limit, |s| s.done >= self.1 || s.finished)
        }
    }

    /// The side the app holds. Every function returns at once (only [`Presence::close`] waits, up to the given time).
    pub struct Presence {
        cfg: Config,
        shared: Option<Arc<Shared>>,
        thread: Option<JoinHandle<Limiter>>,
        closed: bool,
    }

    impl Presence {
        pub fn new(cfg: Config) -> Presence {
            Presence { cfg, shared: None, thread: None, closed: false }
        }

        /// Sets what to show. Does nothing if it is the same. If `on` is false, clears the status and removes the connection
        /// and the thread.
        pub fn set(&mut self, on: bool, want: Option<Activity>) {
            if !on || self.closed {
                return self.stop();
            }
            match &self.shared {
                Some(sh) => {
                    let mut s = sh.lock();
                    if same(&s.want, &want) {
                        return;
                    }
                    s.want = want;
                    s.seq += 1;
                    drop(s);
                    unsafe { SetEvent(sh.wake.0) };
                }
                // The thread is created when there is first something to show. If the feature is only turned on and the timer
                // is not used, nothing exists.
                None if want.is_some() => self.start(want),
                None => {}
            }
        }

        fn start(&mut self, want: Option<Activity>) {
            let Some(wake) = event(false) else { return };
            let state = State { want, seq: 1, link: Link::Searching, ..Default::default() };
            let sh = Arc::new(Shared { state: Mutex::new(state), settled: Condvar::new(), wake });
            let (cfg, mine, before) = (self.cfg.clone(), sh.clone(), self.thread.take());
            let t = std::thread::Builder::new().name("takt-discord".into()).stack_size(128 * 1024).spawn(move || {
                // Turned off and on again right away: connect anew after the previous connection has been cleaned up (the send
                // count carries over too).
                let mut limiter = before.and_then(|t| t.join().ok()).unwrap_or_default();
                run(&cfg, &mine, &mut limiter);
                let mut s = mine.lock();
                s.finished = true;
                s.link = Link::Off;
                drop(s);
                mine.settled.notify_all();
                limiter
            });
            // If the thread could not be created, try again the next time the state changes.
            if let Ok(t) = t {
                self.thread = Some(t);
                self.shared = Some(sh);
            }
        }

        fn stop(&mut self) {
            if let Some(sh) = self.shared.take() {
                sh.lock().stop = true;
                unsafe { SetEvent(sh.wake.0) };
            }
        }

        /// On exit: clears the status and closes the connection. Waits only up to `limit`. Later [`Presence::set`] calls are ignored.
        pub fn close(&mut self, limit: Duration) {
            self.closed = true;
            let sh = self.shared.clone();
            self.stop();
            if let Some(sh) = sh {
                sh.wait_until(limit, |s| s.finished);
            }
        }

        pub fn flush(&self) -> Option<Flush> {
            self.shared.as_ref().map(|sh| Flush(sh.clone(), sh.lock().seq))
        }

        pub fn link(&self) -> Link {
            self.shared.as_ref().map_or(Link::Off, |sh| sh.lock().link)
        }
    }

    impl Drop for Presence {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn connect(cfg: &Config, sh: &Shared) -> Result<Conn, Heard> {
        let mut worst = Heard::Broken;
        for i in 0..10 {
            if let Some(mut c) = Conn::open(&format!("{}{}", cfg.pipe, i), cfg.io_timeout) {
                match c.greet(&cfg.app_id, sh) {
                    Heard::Answer => return Ok(c),
                    Heard::Refused => worst = Heard::Refused,
                    _ => {}
                }
            }
            if sh.lock().stop {
                break;
            }
        }
        Err(worst)
    }

    fn run(cfg: &Config, sh: &Shared, limiter: &mut Limiter) {
        let pid = std::process::id();
        let mut conn: Option<Conn> = None;
        // What Discord is showing right now through this connection.
        let mut shown: Option<Activity> = None;
        let mut next_try = Instant::now();
        let mut nonce = 0u64;
        loop {
            let (stop, busy) = {
                let s = sh.lock();
                (s.stop, s.want.is_some())
            };
            if stop {
                if let (Some(c), Some(_)) = (&mut conn, &shown) {
                    // Disconnecting alone makes Discord clear it, but tell it to clear first.
                    c.write(&frame(OP_FRAME, activity_json(pid, None, nonce + 1).as_bytes()));
                    limiter.note();
                }
                return;
            }
            if conn.is_none() && busy && Instant::now() >= next_try {
                match connect(cfg, sh) {
                    Ok(c) => conn = Some(c),
                    Err(h) => next_try = Instant::now() + if h == Heard::Refused { cfg.retry_refused } else { cfg.retry },
                }
                shown = None;
            }
            // It may have changed while connecting, so read what to send now.
            let (want, seq) = {
                let mut s = sh.lock();
                s.link = if conn.is_some() { Link::Connected } else { Link::Searching };
                (s.want.clone(), s.seq)
            };
            let mut wait = None;
            if let Some(c) = &mut conn {
                if !same(&shown, &want) {
                    wait = limiter.wait(cfg.window);
                    if wait.is_none() {
                        nonce += 1;
                        limiter.note();
                        if c.write(&frame(OP_FRAME, activity_json(pid, want.as_ref(), nonce).as_bytes())) {
                            shown = want;
                        } else {
                            conn = None;
                            next_try = Instant::now() + cfg.retry;
                        }
                    }
                }
            }
            if conn.is_none() {
                sh.lock().link = Link::Searching;
                if busy {
                    wait = Some(next_try.saturating_duration_since(Instant::now()));
                }
            }
            if conn.is_none() || wait.is_none() {
                sh.lock().done = seq;
                sh.settled.notify_all();
            }

            let hs = [sh.wake.0, conn.as_ref().map_or(0, |c| c.readable.0)];
            let n = 1 + conn.is_some() as u32;
            let r = unsafe { WaitForMultipleObjects(n, hs.as_ptr(), 0, wait_ms(wait)) };
            if r != WAIT_OBJECT_0 + 1 {
                continue;
            }
            if let Some(c) = &mut conn {
                let heard = if c.absorb() { c.drain() } else { Heard::Broken };
                if matches!(heard, Heard::Refused | Heard::Broken) {
                    conn = None;
                    shown = None;
                    next_try = Instant::now() + if heard == Heard::Refused { cfg.retry_refused } else { cfg.retry };
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    //! Outside Windows this only has to compile.
    use super::*;
    pub struct Flush;
    impl Flush {
        pub fn wait(&self, _: Duration) -> bool {
            true
        }
    }
    pub struct Presence;
    impl Presence {
        pub fn new(_: Config) -> Presence {
            Presence
        }
        pub fn set(&mut self, _: bool, _: Option<Activity>) {}
        pub fn close(&mut self, _: Duration) {}
        pub fn flush(&self) -> Option<Flush> {
            None
        }
        pub fn link(&self) -> Link {
            Link::Off
        }
    }
}
