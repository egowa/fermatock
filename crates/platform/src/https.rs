//! Fetches one small piece of text from a fixed HTTPS address (for the update check, see docs/update-notice.md). Uses the
//! WinHTTP that comes with Windows.
//!
//! - `winhttp.dll` is loaded when a request is actually made. With the update check turned off, no network DLL is loaded.
//! - Cookies, automatic sign-in, automatic redirects and keep-alive are all turned off. A redirect reply ([`Reply::location`])
//!   is judged by the caller.
//! - Certificate checking is left at the Windows default (a bad certificate fails). The proxy follows the Windows settings.
//! - It blocks the calling thread while it waits, so do not call it from the UI thread.

use std::time::Duration;

/// The server to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub host: String,
    pub port: u16,
    /// A local server for tests (no encryption). Release builds do not have this field.
    #[cfg(any(test, feature = "plain-http"))]
    pub plain: bool,
}

impl Site {
    pub fn https(host: &str) -> Site {
        Site {
            host: host.into(),
            port: 443,
            #[cfg(any(test, feature = "plain-http"))]
            plain: false,
        }
    }

    /// For tests: `http://127.0.0.1:1234` or `https://localhost:1234`.
    #[cfg(any(test, feature = "plain-http"))]
    pub fn parse(url: &str) -> Option<Site> {
        let (scheme, rest) = url.trim_end_matches('/').split_once("://")?;
        let (host, port) = rest.split_once(':')?;
        Some(Site { host: host.into(), port: port.parse().ok()?, plain: scheme == "http" })
    }

    fn secure(&self) -> bool {
        #[cfg(any(test, feature = "plain-http"))]
        return !self.plain;
        #[cfg(not(any(test, feature = "plain-http")))]
        true
    }

    /// The text that this server's addresses start with. A path beginning with `/` follows it.
    pub fn origin(&self) -> String {
        match (self.secure(), self.port) {
            (true, 443) => format!("https://{}", self.host),
            (true, p) => format!("https://{}:{}", self.host, p),
            (false, p) => format!("http://{}:{}", self.host, p),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The limit for each of name lookup, connecting, sending and receiving.
    pub step: Duration,
    /// Once this time has passed, the next step is not taken.
    pub total: Duration,
    /// A body longer than this is discarded.
    pub body: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    /// The address, if the reply says to go to another address. It is not followed.
    pub location: Option<String>,
    /// Read only when the status is 200.
    pub body: Vec<u8>,
}

/// `GET <site><path>`. `None` if it could not connect, a limit was exceeded, or `go` became false.
/// The only things sent are the app name (User-Agent) and the accepted format (Accept).
pub fn get(site: &Site, path: &str, agent: &str, accept: &str, limits: Limits, go: &dyn Fn() -> bool) -> Option<Reply> {
    imp::get(site, path, agent, accept, limits, go)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::time::Instant;

    type H = *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: isize, flags: u32) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
    }

    /// The functions used from `winhttp.dll`. Names and signatures are exactly as in winhttp.h.
    macro_rules! winhttp {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            #[allow(non_snake_case)]
            struct WinHttp { $($name: unsafe extern "system" fn($($arg),*) -> $ret,)* }
            impl WinHttp {
                /// Loads only the one in the system folder. Once loaded, it stays until the process ends.
                fn load() -> Option<WinHttp> {
                    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
                    let dll = wide("winhttp.dll");
                    unsafe {
                        let m = LoadLibraryExW(dll.as_ptr(), 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
                        if m == 0 {
                            return None;
                        }
                        Some(WinHttp { $($name: {
                            let p = GetProcAddress(m, concat!(stringify!($name), "\0").as_ptr());
                            if p.is_null() {
                                return None;
                            }
                            std::mem::transmute::<*const c_void, unsafe extern "system" fn($($arg),*) -> $ret>(p)
                        },)* })
                    }
                }
            }
        };
    }
    winhttp! {
        WinHttpOpen(*const u16, u32, *const u16, *const u16, u32) -> H;
        WinHttpSetTimeouts(H, i32, i32, i32, i32) -> i32;
        WinHttpSetOption(H, u32, *const c_void, u32) -> i32;
        WinHttpConnect(H, *const u16, u16, u32) -> H;
        WinHttpOpenRequest(H, *const u16, *const u16, *const u16, *const u16, *const *const u16, u32) -> H;
        WinHttpSendRequest(H, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
        WinHttpReceiveResponse(H, *mut c_void) -> i32;
        WinHttpQueryHeaders(H, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
        WinHttpQueryDataAvailable(H, *mut u32) -> i32;
        WinHttpReadData(H, *mut c_void, u32, *mut u32) -> i32;
        WinHttpCloseHandle(H) -> i32;
    }

    const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const OPTION_RECEIVE_RESPONSE_TIMEOUT: u32 = 7;
    const OPTION_DISABLE_FEATURE: u32 = 63;
    const OPTION_SECURE_PROTOCOLS: u32 = 84;
    /// cookies, redirects, authentication, keep-alive
    const DISABLE_ALL: u32 = 0x1 | 0x2 | 0x4 | 0x8;
    const TLS_1_2_AND_1_3: u32 = 0x0800 | 0x2000;
    const QUERY_STATUS_NUMBER: u32 = 19 | 0x2000_0000;
    const QUERY_LOCATION: u32 = 33;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// One handle. Closed when dropped.
    struct Handle<'a>(&'a WinHttp, H);
    impl Handle<'_> {
        fn new(w: &WinHttp, h: H) -> Option<Handle<'_>> {
            (!h.is_null()).then_some(Handle(w, h))
        }
        fn set(&self, option: u32, v: u32) -> bool {
            unsafe { (self.0.WinHttpSetOption)(self.1, option, (&v as *const u32).cast(), 4) != 0 }
        }
    }
    impl Drop for Handle<'_> {
        fn drop(&mut self) {
            unsafe { (self.0.WinHttpCloseHandle)(self.1) };
        }
    }

    pub fn get(site: &Site, path: &str, agent: &str, accept: &str, limits: Limits, go: &dyn Fn() -> bool) -> Option<Reply> {
        let end = Instant::now() + limits.total;
        let go = || go() && Instant::now() < end;
        if !go() {
            return None;
        }
        let w = WinHttp::load()?;
        let step = limits.step.as_millis() as i32;
        let (agent, host, path, verb, accept) = (wide(agent), wide(&site.host), wide(path), wide("GET"), wide(accept));
        unsafe {
            let session = Handle::new(&w, (w.WinHttpOpen)(agent.as_ptr(), ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
            if (w.WinHttpSetTimeouts)(session.1, step, step, step, step) == 0 || !session.set(OPTION_RECEIVE_RESPONSE_TIMEOUT, step as u32) {
                return None;
            }
            // Nothing but these two is used. If Windows does not know this option, it uses its default (1.2 or later).
            session.set(OPTION_SECURE_PROTOCOLS, TLS_1_2_AND_1_3);
            let conn = Handle::new(&w, (w.WinHttpConnect)(session.1, host.as_ptr(), site.port, 0))?;
            let types = [accept.as_ptr(), null()];
            let flags = if site.secure() { FLAG_SECURE } else { 0 };
            let req = Handle::new(&w, (w.WinHttpOpenRequest)(conn.1, verb.as_ptr(), path.as_ptr(), null(), null(), types.as_ptr(), flags))?;
            if !req.set(OPTION_DISABLE_FEATURE, DISABLE_ALL) || !go() {
                return None;
            }
            if (w.WinHttpSendRequest)(req.1, null(), 0, null(), 0, 0, 0) == 0 || !go() || (w.WinHttpReceiveResponse)(req.1, null_mut()) == 0 {
                return None;
            }
            let (mut status, mut len) = (0u32, 4u32);
            if (w.WinHttpQueryHeaders)(req.1, QUERY_STATUS_NUMBER, null(), (&mut status as *mut u32).cast(), &mut len, null_mut()) == 0 {
                return None;
            }
            // An address longer than 2048 characters is not read (the same as having none).
            let mut loc = [0u16; 2048];
            let mut len = std::mem::size_of_val(&loc) as u32;
            let has = (w.WinHttpQueryHeaders)(req.1, QUERY_LOCATION, null(), loc.as_mut_ptr().cast(), &mut len, null_mut()) != 0;
            let location = has.then(|| String::from_utf16_lossy(&loc[..(len as usize / 2).min(loc.len())]));
            let mut reply = Reply { status: status as u16, location, body: Vec::new() };
            if status != 200 {
                return Some(reply);
            }
            loop {
                let mut n = 0u32;
                if !go() || (w.WinHttpQueryDataAvailable)(req.1, &mut n) == 0 {
                    return None;
                }
                if n == 0 {
                    break;
                }
                let at = reply.body.len();
                if at + n as usize > limits.body {
                    return None;
                }
                reply.body.resize(at + n as usize, 0);
                let mut got = 0u32;
                if (w.WinHttpReadData)(req.1, reply.body[at..].as_mut_ptr().cast(), n, &mut got) == 0 {
                    return None;
                }
                reply.body.truncate(at + got as usize);
                if got == 0 {
                    break;
                }
            }
            Some(reply)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn get(_: &Site, _: &str, _: &str, _: &str, _: Limits, _: &dyn Fn() -> bool) -> Option<Reply> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    //! Tested only against a fake server on this PC.
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Instant;

    const LIMITS: Limits = Limits { step: Duration::from_millis(700), total: Duration::from_millis(1500), body: 1000 };

    /// A server that reads the request head of every connection and calls `answer`. Returns the requests it received.
    fn server(answer: impl Fn(&mut TcpStream) + Send + 'static) -> (Site, Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Site::parse(&format!("http://{}", l.local_addr().unwrap())).unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let (mut head, mut b) = (Vec::new(), [0u8; 1]);
                while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                    head.push(b[0]);
                }
                if tx.send(String::from_utf8(head).unwrap()).is_err() {
                    return;
                }
                answer(&mut s);
            }
        });
        (site, rx)
    }

    fn ask(site: &Site) -> Option<Reply> {
        get(site, "/a/b", "Agent", "text/x", LIMITS, &|| true)
    }

    fn fixed(s: String) -> impl Fn(&mut TcpStream) {
        move |c| {
            let _ = c.write_all(s.as_bytes());
        }
    }

    #[test]
    fn sends_only_the_name_and_reads_the_body() {
        let (site, got) = server(fixed("HTTP/1.1 200 OK\r\nSet-Cookie: a=b\r\nContent-Length: 5\r\n\r\nhello".into()));
        for _ in 0..2 {
            assert_eq!(ask(&site), Some(Reply { status: 200, location: None, body: b"hello".to_vec() }));
            let req = got.recv().unwrap();
            let mut lines: Vec<&str> = req.trim_end().split("\r\n").collect();
            assert_eq!(lines.remove(0), "GET /a/b HTTP/1.1");
            let host = format!("Host: {}:{}", site.host, site.port);
            lines.retain(|l| !["Accept: text/x", "User-Agent: Agent", host.as_str(), "Connection: Close"].contains(l));
            assert!(lines.is_empty(), "something that must not be sent (cookies and so on): {:?}", lines);
        }
    }

    #[test]
    fn does_not_follow_redirects_or_log_in() {
        let (site, got) = server(fixed("HTTP/1.1 301 Moved\r\nLocation: http://127.0.0.1:9/x\r\nContent-Length: 0\r\n\r\n".into()));
        let r = ask(&site).unwrap();
        assert_eq!((r.status, r.location.as_deref()), (301, Some("http://127.0.0.1:9/x")));
        assert_eq!(got.try_iter().count(), 1);
        for head in ["401 No\r\nWWW-Authenticate: Negotiate\r\nWWW-Authenticate: NTLM", "407 No\r\nProxy-Authenticate: NTLM", "404 Not Found", "429 Slow"] {
            let (site, got) = server(fixed(format!("HTTP/1.1 {}\r\nContent-Length: 2\r\n\r\nno", head)));
            let r = ask(&site);
            assert!(r.is_none_or(|r| r.status != 200 && r.body.is_empty()));
            let reqs: Vec<String> = got.try_iter().collect();
            assert!(reqs.len() == 1 && !reqs[0].contains("uthorization"), "{:?}", reqs);
        }
    }

    #[test]
    fn long_slow_and_missing_answers_end_in_time() {
        let within = |what: &str, site: &Site| {
            let t = Instant::now();
            assert_eq!(ask(site), None, "{}", what);
            println!("{}: {:?}", what, t.elapsed());
            assert!(t.elapsed() < Duration::from_millis(9500), "{}: {:?}", what, t.elapsed());
        };
        let big = "x".repeat(1001);
        within("long body", &server(fixed(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}", big.len(), big))).0);
        // sending without end and without stating a length
        let endless = |c: &mut TcpStream| {
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            while c.write_all(&[b'x'; 200]).is_ok() {}
        };
        within("endless body", &server(endless).0);
        within("no answer", &server(|_| std::thread::sleep(Duration::from_secs(6))).0);
        // one character at a time, slowly: it stays within the limit of each step but runs into the total limit
        let drip = |c: &mut TcpStream| {
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n");
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(200));
                let _ = c.write_all(b"x");
            }
        };
        within("a trickle", &server(drip).0);
        within("not HTTP", &server(fixed("\0\0nonsense\r\n\r\n".into())).0);
        let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        within("nobody there", &Site::parse(&format!("http://{}", gone)).unwrap());
    }

    #[test]
    fn stopping_sends_nothing() {
        let (site, got) = server(fixed("HTTP/1.1 200 OK\r\n\r\n".into()));
        assert_eq!(get(&site, "/", "A", "*/*", LIMITS, &|| false), None);
        assert_eq!(got.try_iter().count(), 0);
    }

    #[test]
    fn origin_is_written_like_a_url() {
        assert_eq!(Site::https("api.github.com").origin(), "https://api.github.com");
        assert_eq!(Site::parse("http://127.0.0.1:80/").unwrap().origin(), "http://127.0.0.1:80");
    }
}
