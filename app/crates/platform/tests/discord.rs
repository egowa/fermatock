//! Discord 활동 상태: 가짜 Discord(이름 붙은 파이프)로 시험한다. 진짜 Discord의 파이프 이름은 쓰지 않는다.
#![cfg(windows)]
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use takt_platform::discord::*;

#[link(name = "kernel32")]
extern "system" {
    fn CreateNamedPipeW(n: *const u16, open: u32, mode: u32, max: u32, out: u32, inp: u32, t: u32, sec: *mut u8) -> isize;
    fn PeekNamedPipe(h: isize, buf: *mut u8, len: u32, read: *mut u32, avail: *mut u32, left: *mut u32) -> i32;
    fn ConnectNamedPipe(h: isize, ov: *mut u8) -> i32;
    fn CloseHandle(h: isize) -> i32;
}
#[link(name = "kernel32")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn ReadFile(h: isize, buf: *mut u8, len: u32, read: *mut u32, ov: *mut u8) -> i32;
    fn WriteFile(h: isize, buf: *const u8, len: u32, written: *mut u32, ov: *mut u8) -> i32;
}

const MS: fn(u64) -> Duration = Duration::from_millis;
const APP: &str = "123456789012345678";
const READY: &str = r#"{"cmd":"DISPATCH","data":{"v":1,"user":{"username":"누군가"}},"evt":"READY","nonce":null}"#;

/// 시험마다 다른 파이프 이름.
fn prefix() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!("takt-fake-discord-{}-{}-", std::process::id(), N.fetch_add(1, Ordering::SeqCst))
}

fn cfg(pipe: &str) -> Config {
    Config { retry: MS(100), retry_refused: MS(60_000), window: MS(1_000), io_timeout: MS(400), ..Config::new(APP, pipe) }
}

fn act(details: &str, end: Option<i64>) -> Activity {
    Activity { details: details.into(), state: "4회 중 2회차".into(), end_unix_s: end }
}

#[derive(Clone, Copy, PartialEq)]
enum Manner {
    Normal,
    /// 연결은 받지만 아무 말도 하지 않는다.
    Silent,
    /// 인사 뒤로는 읽지 않는다(파이프 버퍼가 찬다).
    Deaf,
    /// ID를 거절하고 닫는다.
    Refuse,
    /// 답을 한 바이트씩 끊어 보내고, 준비됐다고 한 뒤 PING을 보낸다.
    Crumbs,
}

#[derive(Default)]
struct Log {
    conns: usize,
    /// (받은 때, 몇 번째 연결, 종류, 내용)
    got: Vec<(Instant, usize, u32, String)>,
    /// 상대가 연결을 닫은 횟수.
    hangups: usize,
    kill: bool,
}

/// 가짜 Discord. 떨어뜨리면 꺼진다(연결도 끊긴다).
struct Fake {
    log: Arc<Mutex<Log>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fake {
    fn start(pipe: &str, index: u32, manner: Manner) -> Fake {
        let log = Arc::new(Mutex::new(Log::default()));
        let (l, name) = (log.clone(), format!(r"\\.\pipe\{}{}", pipe, index));
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let small = if manner == Manner::Deaf { 64 } else { 4096 };
            loop {
                // 바이트 모드, 기다리지 않는 연결 받기(PIPE_NOWAIT)로 끄는 신호를 볼 수 있게 한다.
                let h = unsafe { CreateNamedPipeW(wide.as_ptr(), 3, 1, 1, small, small, 0, std::ptr::null_mut()) };
                assert!(h != -1, "가짜 파이프를 만들지 못함");
                let _ = tx.send(());
                serve(h, manner, &l);
                unsafe { CloseHandle(h) };
                if l.lock().unwrap().kill {
                    return;
                }
            }
        });
        rx.recv().unwrap();
        Fake { log, thread: Some(thread) }
    }

    fn bodies(&self) -> Vec<String> {
        self.log.lock().unwrap().got.iter().filter(|g| g.2 == OP_FRAME).map(|g| g.3.clone()).collect()
    }

    /// `SET_ACTIVITY`가 `n`개 올 때까지 기다린다.
    fn wait(&self, n: usize) -> Vec<String> {
        wait_for(&format!("{}개 받기", n), || self.bodies().len() >= n);
        self.bodies()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.log.lock().unwrap().kill = true;
        let _ = self.thread.take().unwrap().join();
    }
}

fn serve(h: isize, manner: Manner, log: &Mutex<Log>) {
    let write = |b: &[u8]| {
        let mut n = 0;
        unsafe { WriteFile(h, b.as_ptr(), b.len() as u32, &mut n, std::ptr::null_mut()) };
    };
    let mut buf = Vec::new();
    let mut conn = 0;
    let mut greeted = false;
    loop {
        if log.lock().unwrap().kill {
            return;
        }
        if conn == 0 {
            // 535: 이미 연결됨, 232: 연결됐다가 벌써 닫힘
            let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0;
            let e = std::io::Error::last_os_error().raw_os_error();
            if ok || !matches!(e, Some(535) | Some(232)) {
                std::thread::sleep(MS(2));
                continue;
            }
            let mut l = log.lock().unwrap();
            l.conns += 1;
            conn = l.conns;
        }
        let mut avail = 0;
        if unsafe { PeekNamedPipe(h, std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut avail, std::ptr::null_mut()) } == 0 {
            log.lock().unwrap().hangups += 1;
            return;
        }
        if avail == 0 || (manner == Manner::Deaf && greeted) {
            std::thread::sleep(MS(2));
            continue;
        }
        let mut part = vec![0u8; avail as usize];
        let mut n = 0;
        unsafe { ReadFile(h, part.as_mut_ptr(), avail, &mut n, std::ptr::null_mut()) };
        if manner == Manner::Silent {
            continue; // 읽기만 한다(남겨 두면 상대가 끊은 것을 알 수 없다)
        }
        buf.extend_from_slice(&part[..n as usize]);
        while let Some((op, body)) = take_frame(&mut buf).unwrap() {
            log.lock().unwrap().got.push((Instant::now(), conn, op, String::from_utf8(body.clone()).unwrap()));
            match (op, manner) {
                (OP_HANDSHAKE, Manner::Refuse) => {
                    write(&frame(OP_CLOSE, br#"{"code":4000,"message":"Invalid Client ID"}"#));
                    std::thread::sleep(MS(20));
                    return;
                }
                (OP_HANDSHAKE, Manner::Crumbs) => {
                    for b in [frame(OP_FRAME, READY.as_bytes()), frame(OP_PING, b"\"hi\"")].concat() {
                        write(&[b]);
                    }
                }
                (OP_HANDSHAKE, _) => write(&frame(OP_FRAME, READY.as_bytes())),
                (OP_FRAME, _) => write(&frame(OP_FRAME, &body)), // Discord는 받은 명령을 되돌려 준다
                _ => {}
            }
            greeted = true;
        }
    }
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "기다려도 안 됨: {}", what);
        std::thread::sleep(MS(3));
    }
}

/// 앱 쪽 함수는 언제나 바로 돌아와야 한다(화면 스레드가 부른다).
fn set_fast(p: &mut Presence, on: bool, a: Option<Activity>) {
    let t = Instant::now();
    p.set(on, a);
    assert!(t.elapsed() < MS(50), "set이 {:?} 걸림", t.elapsed());
}

#[test]
fn json_is_exactly_what_the_docs_describe() {
    assert_eq!(handshake_json(APP), r#"{"v":1,"client_id":"123456789012345678"}"#);
    assert_eq!(
        activity_json(77, Some(&act("집중 중", Some(1_797_910_000))), 3),
        r#"{"cmd":"SET_ACTIVITY","nonce":"3","args":{"pid":77,"activity":{"details":"집중 중","state":"4회 중 2회차","timestamps":{"end":1797910000}}}}"#
    );
    let paused = Activity { details: "a\"b\\c\n".into(), state: String::new(), end_unix_s: None };
    assert_eq!(activity_json(77, Some(&paused), 4), r#"{"cmd":"SET_ACTIVITY","nonce":"4","args":{"pid":77,"activity":{"details":"a\"b\\c\u000a"}}}"#);
    assert_eq!(activity_json(77, None, 5), r#"{"cmd":"SET_ACTIVITY","nonce":"5","args":{"pid":77}}"#);
}

#[test]
fn frames_survive_splitting_and_reject_garbage() {
    let whole = [frame(1, "가나".as_bytes()), frame(3, b"")].concat();
    assert_eq!(whole[..8], [1, 0, 0, 0, 6, 0, 0, 0]);
    let (mut buf, mut out) = (Vec::new(), Vec::new());
    for b in whole {
        buf.push(b);
        while let Some(f) = take_frame(&mut buf).unwrap() {
            out.push(f);
        }
    }
    assert_eq!(out, [(1, "가나".as_bytes().to_vec()), (3, Vec::new())]);
    assert!(take_frame(&mut b"HTTP/1.1 400 Bad".to_vec()).is_err());
    assert!(take_frame(&mut frame(1, b"")[..4].iter().chain(&[255; 4]).copied().collect()).is_err(), "말이 안 되는 길이");
}

#[test]
fn greets_then_sends_and_clears_on_off() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    set_fast(&mut p, true, Some(act("집중 중", Some(5000))));
    let got = fake.wait(1);
    let pid = std::process::id();
    assert_eq!(got[0], activity_json(pid, Some(&act("집중 중", Some(5000))), 1));
    assert_eq!(fake.log.lock().unwrap().got[0].3, handshake_json(APP), "맨 먼저 인사");
    assert_eq!(p.link(), Link::Connected);
    // 준비 상태로: 지우고 연결은 둔다
    set_fast(&mut p, true, None);
    assert_eq!(fake.wait(2)[1], activity_json(pid, None, 2));
    set_fast(&mut p, true, Some(act("휴식 중", Some(6000))));
    fake.wait(3);
    // 끄면: 지우고 연결도 닫는다
    set_fast(&mut p, false, None);
    assert_eq!(fake.wait(4)[3], activity_json(pid, None, 4));
    wait_for("연결 닫기", || fake.log.lock().unwrap().hangups == 1);
    assert_eq!(p.link(), Link::Off);
}

#[test]
fn off_or_ready_makes_no_connection() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    p.set(false, Some(act("집중 중", Some(5000))));
    p.set(true, None);
    std::thread::sleep(MS(300));
    assert_eq!((fake.log.lock().unwrap().conns, p.link()), (0, Link::Off));
}

#[test]
fn sends_only_when_something_changed() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    p.set(true, Some(act("집중 중", Some(5000))));
    fake.wait(1);
    // 매초 다시 계산하면서 생기는 1초 안팎의 흔들림은 보내지 않는다
    for i in 0..200 {
        p.set(true, Some(act("집중 중", Some(4999 + i % 3))));
    }
    std::thread::sleep(MS(200));
    assert_eq!(fake.bodies().len(), 1);
    // 조금씩 밀려도 처음 보낸 것과 견주므로 놓치지 않는다
    for e in 5001..=5003 {
        p.set(true, Some(act("집중 중", Some(e))));
    }
    assert!(fake.wait(2)[1].contains("\"end\":5003"));
    p.set(true, Some(act("집중 일시정지", None)));
    assert!(!fake.wait(3)[2].contains("timestamps"));
}

#[test]
fn burst_is_limited_and_ends_with_the_latest() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    for i in 0..60 {
        set_fast(&mut p, true, Some(act(&format!("상태 {}", i), None)));
        std::thread::sleep(MS(10));
    }
    wait_for("마지막 상태", || fake.bodies().last().is_some_and(|b| b.contains("상태 59")));
    // 껐다 켜도 제한은 이어진다
    p.set(false, None);
    p.set(true, Some(act("다시 켬", None)));
    wait_for("다시 켠 상태", || fake.bodies().last().is_some_and(|b| b.contains("다시 켬")));
    let l = fake.log.lock().unwrap();
    let t: Vec<Instant> = l.got.iter().filter(|g| g.2 == OP_FRAME && g.3.contains("activity")).map(|g| g.0).collect();
    for w in t.windows(BURST + 1) {
        assert!(w[BURST] - w[0] >= MS(900), "1초에 {}번을 넘김", BURST);
    }
}

#[test]
fn late_start_and_restart_are_found_again() {
    let pipe = prefix();
    let mut p = Presence::new(cfg(&pipe));
    set_fast(&mut p, true, Some(act("집중 중", Some(5000))));
    std::thread::sleep(MS(250));
    assert_eq!(p.link(), Link::Searching);
    // 없는 동안 바뀐 것은 마지막 것만
    p.set(true, Some(act("집중 일시정지", None)));
    p.set(true, Some(act("집중 중", Some(7000))));
    let fake = Fake::start(&pipe, 3, Manner::Normal);
    assert!(fake.wait(1)[0].contains("\"end\":7000"), "0번이 아닌 파이프도 찾는다");
    drop(fake);
    wait_for("끊긴 것을 앎", || p.link() == Link::Searching);
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    assert!(fake.wait(1)[0].contains("\"end\":7000"), "다시 이으면 지금 상태를 다시 보낸다");
    // 보일 것이 없을 때 끊기면 찾지 않는다
    p.set(true, None);
    fake.wait(2);
    drop(fake);
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    std::thread::sleep(MS(350));
    assert_eq!(fake.log.lock().unwrap().conns, 0);
}

#[test]
fn silent_or_stuck_discord_never_blocks() {
    for manner in [Manner::Silent, Manner::Deaf] {
        let pipe = prefix();
        let fake = Fake::start(&pipe, 0, manner);
        let mut p = Presence::new(cfg(&pipe));
        for i in 0..20 {
            set_fast(&mut p, true, Some(act(&"가".repeat(1500 + i), Some(5000 + 10 * i as i64))));
            std::thread::sleep(MS(20));
        }
        wait_for("포기하고 다시 시도", || fake.log.lock().unwrap().conns >= 2);
        let t = Instant::now();
        p.close(MS(300));
        assert!(t.elapsed() < MS(400), "끝낼 때 {:?} 기다림", t.elapsed());
        set_fast(&mut p, true, Some(act("닫은 뒤", None)));
        assert_eq!(p.link(), Link::Off);
    }
}

#[test]
fn skips_a_silent_pipe_and_uses_the_next() {
    let pipe = prefix();
    let _silent = Fake::start(&pipe, 0, Manner::Silent);
    let good = Fake::start(&pipe, 1, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    p.set(true, Some(act("집중 중", Some(5000))));
    good.wait(1);
}

#[test]
fn refused_id_is_not_hammered() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Refuse);
    let mut p = Presence::new(cfg(&pipe));
    p.set(true, Some(act("집중 중", Some(5000))));
    std::thread::sleep(MS(500));
    let conns = fake.log.lock().unwrap().conns;
    assert_eq!((conns, fake.bodies().len(), p.link()), (1, 0, Link::Searching));
}

#[test]
fn answers_ping_and_reads_crumbs() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Crumbs);
    let mut p = Presence::new(cfg(&pipe));
    p.set(true, Some(act("집중 중", Some(5000))));
    fake.wait(1);
    wait_for("PONG", || fake.log.lock().unwrap().got.iter().any(|g| g.2 == OP_PONG && g.3 == "\"hi\""));
}

#[test]
fn flush_and_close_wait_for_delivery() {
    let pipe = prefix();
    let fake = Fake::start(&pipe, 0, Manner::Normal);
    let mut p = Presence::new(cfg(&pipe));
    assert!(p.flush().is_none(), "쓰지 않으면 기다릴 것도 없다");
    p.set(true, Some(act("집중 중", Some(5000))));
    assert!(p.flush().unwrap().wait(MS(2000)));
    p.set(true, Some(act("집중 일시정지", None)));
    assert!(p.flush().unwrap().wait(MS(2000)));
    fake.wait(2);
    p.close(MS(2000));
    assert_eq!(fake.wait(3).len(), 3);
    // Discord가 없으면 기다리지 않는다
    let mut q = Presence::new(cfg(&prefix()));
    q.set(true, Some(act("집중 중", Some(5000))));
    std::thread::sleep(MS(50));
    let t = Instant::now();
    assert!(q.flush().unwrap().wait(MS(2000)) && t.elapsed() < MS(100));
}
