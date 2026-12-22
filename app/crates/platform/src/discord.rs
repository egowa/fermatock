//! Discord 활동 상태(Rich Presence): 이 PC에 켜져 있는 Discord 앱에 이름 붙은 파이프로 상태를 건넨다(docs/12).
//!
//! - Discord 공식 문서의 "RPC over IPC": `\\.\pipe\discord-ipc-0`~`9` 중 하나를 열고, 머리말 8바이트(종류, 길이: 32비트
//!   little endian)와 JSON을 주고받는다. 인사(HANDSHAKE)에 답이 오면 `SET_ACTIVITY`를 보낸다. Takt는 소켓을 열지 않는다.
//! - 쓰는 동안에만 스레드 하나가 있고, 보낼 것이 바뀌거나 Discord가 말을 걸 때까지 잠들어 있다. 앱 쪽 함수([`Presence::set`])는
//!   값만 바꿔 놓고 바로 돌아오므로 Discord가 없거나 멈춰 있어도 타이머와 화면이 기다리지 않는다.
//! - Discord가 없으면 [`Config::retry`]마다 다시 찾는다(보일 것이 있을 때만). 도중에 꺼지면 연결이 끊긴 것을 바로 알고 다시 찾는다.
//! - Discord가 돌려주는 내용(계정 이름 등)은 읽지 않고 버린다.

use std::time::Duration;

/// Discord가 여는 파이프 이름의 앞부분. 뒤에 0~9가 붙는다.
pub const PIPE_PREFIX: &str = "discord-ipc-";
/// 끝나는 시각이 이만큼 넘게 달라졌을 때만 다시 보낸다(초로 반올림하면서 생기는 1초 차이는 무시).
const END_SLACK_S: i64 = 2;

/// Discord에 보이는 것 전부.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    /// 첫 줄. Discord가 받는 길이는 2~128자.
    pub details: String,
    /// 둘째 줄. 비어 있으면 보내지 않는다.
    pub state: String,
    /// 끝나는 시각(유닉스 초). Discord가 이것으로 남은 시간을 줄여 가며 보인다.
    pub end_unix_s: Option<i64>,
}

impl Activity {
    /// 보이는 것이 같은지(다시 보낼 필요가 없는지).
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
    /// Discord 개발자 페이지에서 받은 애플리케이션 ID(숫자). 비밀값이 아니다.
    pub app_id: String,
    /// 파이프 이름의 앞부분([`PIPE_PREFIX`]). 시험은 다른 이름을 준다.
    pub pipe: String,
    /// Discord를 찾지 못했을 때 다시 찾는 간격.
    pub retry: Duration,
    /// Discord가 거절했을 때(잘못된 ID 등) 다시 시도하는 간격.
    pub retry_refused: Duration,
    /// 이 시간 안에 [`BURST`]번까지만 보낸다(Discord 문서의 제한: 20초에 5번).
    pub window: Duration,
    /// 인사의 답이나 쓰기를 기다리는 한도.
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

/// 지금 연결 상태(시험과 상태 기록용).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Link {
    /// 꺼져 있거나 아직 보낼 것이 없었다. 스레드가 없다.
    #[default]
    Off,
    /// Discord를 찾는 중.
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

// ---- 주고받는 글자(순수 함수) ----

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
/// 이보다 긴 답은 Discord가 아닌 것으로 보고 끊는다.
const MAX_FRAME: usize = 1 << 20;

pub fn frame(op: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + body.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// Discord의 말이 아닌 것(모르는 종류, 말이 안 되는 길이).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Garbage;

/// 쌓인 바이트에서 온전한 틀 하나를 꺼낸다. 아직 덜 왔으면 `Ok(None)`.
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

/// `SET_ACTIVITY` 명령. `activity`가 없으면 그 항목을 빼고 보내 표시를 지운다(Discord의 옛 공식 라이브러리와 같은 방식).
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
    /// 파이프를 연 상대가 이 사용자 행세를 하지 못하게 한다(누구인지 확인만 됨).
    const SECURITY_IDENTIFICATION: u32 = 0x0010_0000 | 0x0001_0000;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = u32::MAX;

    /// 핸들 하나. 떨어뜨리면 닫는다.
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

    /// 0.x ms가 남았는데 0으로 잘려 헛도는 일이 없게 올림한다.
    fn wait_ms(d: Option<Duration>) -> u32 {
        d.map_or(INFINITE, |d| (d.as_micros().div_ceil(1000)).min(INFINITE as u128 - 1) as u32)
    }

    /// 걸어 둔 읽기 하나. 커널이 이 자리에 쓰므로 연결이 살아 있는 동안 옮기지 않는다(`Box`).
    struct Read {
        ov: OVERLAPPED,
        buf: [u8; 2048],
    }

    /// Discord와 이어진 파이프. 읽기를 늘 하나 걸어 두어, 답이 오거나 끊기면 `readable`이 켜진다.
    struct Conn {
        pipe: Owned,
        readable: Owned,
        written: Owned,
        read: Box<Read>,
        /// 읽기가 정말 걸려 있는지. 걸리지 않은 읽기가 끝나기를 기다리면 영원히 멈춘다.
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

        /// `readable`이 켜진 뒤: 받은 것을 쌓고 다시 읽기를 건다. 끊겼으면 거짓.
        fn absorb(&mut self) -> bool {
            let mut n = 0u32;
            self.reading = false;
            if unsafe { GetOverlappedResult(self.pipe.0, &mut self.read.ov, &mut n, 0) } == 0 || n == 0 {
                return false;
            }
            self.inbox.extend_from_slice(&self.read.buf[..n as usize]);
            self.start_read()
        }

        /// 한 번에 다 쓴다. 상대가 받지 않으면 한도까지만 기다리고 포기한다(연결을 버려야 한다).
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
                // 취소했더라도 커널이 버퍼에서 손을 뗄 때까지 기다린다.
                GetOverlappedResult(self.pipe.0, &mut ov, &mut n, 1) != 0 && n as usize == bytes.len()
            }
        }

        /// 온전히 도착한 틀을 처리한다. PING에는 답하고 나머지 내용은 보지 않고 버린다.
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

        /// 인사하고 답을 기다린다.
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
                // 도중에 끄면 바로 그만두게 깨우는 신호도 함께 기다린다(신호는 되돌려 놓을 필요가 없다: 뒤에서 상태를 다시 읽는다).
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
                // 걸어 둔 읽기가 끝난 뒤에 버퍼를 놓는다.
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

    /// 최근에 보낸 시각들. 정해진 시간에 [`BURST`]번을 넘기지 않게 한다. 껐다 켜도 이어진다.
    #[derive(Default)]
    struct Limiter(VecDeque<Instant>);
    impl Limiter {
        /// 지금 보내도 되면 `None`, 아니면 기다릴 시간.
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
        /// `want`를 바꿀 때마다 오른다. `done`이 따라오면 할 수 있는 일은 다 한 것이다.
        seq: u64,
        done: u64,
        stop: bool,
        finished: bool,
        link: Link,
    }

    struct Shared {
        state: Mutex<State>,
        settled: Condvar,
        /// 앱이 스레드를 깨우는 신호(자동으로 꺼짐).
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

    /// 절전 직전처럼 보낸 것이 Discord에 닿을 때까지 잠깐 기다릴 때 쓴다. 화면 스레드가 아닌 곳에서 부른다.
    pub struct Flush(Arc<Shared>, u64);
    impl Flush {
        /// 닿았거나 Discord가 없으면 참. `limit`을 넘기면 거짓.
        pub fn wait(&self, limit: Duration) -> bool {
            self.0.wait_until(limit, |s| s.done >= self.1 || s.finished)
        }
    }

    /// 앱이 쥐고 있는 쪽. 모든 함수가 바로 돌아온다([`Presence::close`]만 정한 시간까지 기다린다).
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

        /// 보일 것을 정한다. 같은 것이면 아무 일도 하지 않는다. `on`이 거짓이면 지우고 연결과 스레드를 없앤다.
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
                // 보일 것이 처음 생길 때 스레드를 만든다. 켜 두기만 하고 타이머를 쓰지 않으면 아무것도 없다.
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
                // 껐다가 바로 켠 경우: 앞의 연결이 정리된 뒤에 새로 잇는다(보낸 횟수도 이어받는다).
                let mut limiter = before.and_then(|t| t.join().ok()).unwrap_or_default();
                run(&cfg, &mine, &mut limiter);
                let mut s = mine.lock();
                s.finished = true;
                s.link = Link::Off;
                drop(s);
                mine.settled.notify_all();
                limiter
            });
            // 스레드를 만들지 못하면 다음에 상태가 바뀔 때 다시 해 본다.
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

        /// 끝낼 때: 지우고 연결을 닫는다. `limit`까지만 기다린다. 뒤의 [`Presence::set`]은 듣지 않는다.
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
        // 이 연결로 Discord에 지금 보이고 있는 것.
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
                    // 끊기만 해도 Discord가 지우지만, 먼저 지우라고 말한다.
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
            // 잇는 사이에 바뀌었을 수 있으니 보낼 것은 지금 읽는다.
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
    //! Windows 밖에서는 컴파일만 되게 한다(NFR-04).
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
