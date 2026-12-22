//! 3-5. 절전·종료 통지 → Action. 실제 절전은 하지 않고, 가상 통지를 실제와 같은 창 메시지 경로로 보낸다.

use std::sync::{Arc, Mutex};
use takt_core::{Action, Clock};
use takt_platform::{msg, to_action, PlatformEvent, SystemClock};

#[test]
fn notice_to_action_mapping() {
    assert_eq!(to_action(PlatformEvent::Suspend), Some(Action::SystemSuspend));
    assert_eq!(to_action(PlatformEvent::Resume), Some(Action::SystemResume));
    assert_eq!(to_action(PlatformEvent::QueryEndSession), None, "종료 질문은 취소될 수 있어 일시정지하지 않음");
    assert_eq!(to_action(PlatformEvent::EndSession { ending: true }), Some(Action::Shutdown));
    assert_eq!(to_action(PlatformEvent::EndSession { ending: false }), None, "종료 취소");
    assert_eq!(to_action(PlatformEvent::ConsoleCtrl(0)), Some(Action::Shutdown));
}

#[test]
fn window_message_to_event_mapping() {
    use takt_platform::event_from_message as ev;
    assert_eq!(ev(msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND), Some(PlatformEvent::Suspend));
    assert_eq!(ev(msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC), Some(PlatformEvent::Resume));
    assert_eq!(ev(msg::WM_POWERBROADCAST, msg::PBT_APMRESUMESUSPEND), Some(PlatformEvent::Resume));
    assert_eq!(ev(msg::WM_POWERBROADCAST, 0x000A /* PBT_APMPOWERSTATUSCHANGE */), None);
    assert_eq!(ev(msg::WM_QUERYENDSESSION, 0), Some(PlatformEvent::QueryEndSession));
    assert_eq!(ev(msg::WM_ENDSESSION, 1), Some(PlatformEvent::EndSession { ending: true }));
    assert_eq!(ev(msg::WM_ENDSESSION, 0), Some(PlatformEvent::EndSession { ending: false }));
    assert_eq!(ev(msg::WM_DISPLAYCHANGE, 32), Some(PlatformEvent::DisplayChange));
    assert_eq!(to_action(PlatformEvent::DisplayChange), None, "화면이 바뀐 것은 타이머와 무관");
    assert_eq!(ev(0x000F /* WM_PAINT */, 0), None);
}

#[test]
fn system_clock_is_monotonic_and_mono_tracks_boot_while_awake() {
    let c = SystemClock;
    let a = c.now();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let b = c.now();
    assert!(b.mono_ms >= a.mono_ms && b.boot_ms >= a.boot_ms);
    let dm = b.mono_ms - a.mono_ms;
    let db = b.boot_ms - a.boot_ms;
    assert!((250..=1_000).contains(&dm), "mono 경과 {}", dm);
    assert!((dm - db).abs() <= 40, "깨어 있는 동안 두 시계 차이는 tick 오차 이내: {} vs {}", dm, db);
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert!((wall - b.wall_ms).abs() < 1_000);
}

#[test]
fn local_date_format() {
    let d = takt_platform::local_date();
    assert_eq!(d.len(), 10, "{}", d);
    assert_eq!(&d[4..5], "-");
    assert_eq!(&d[7..8], "-");
    assert!(d[..4].parse::<u32>().unwrap() >= 2024);
}

#[test]
fn data_dir_is_under_appdata() {
    let d = takt_platform::data_dir().expect("APPDATA");
    assert!(d.ends_with(takt_core::APP_ID));
}

#[test]
fn hidden_window_receives_virtual_power_and_session_notices() {
    let got: Arc<Mutex<Vec<PlatformEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = got.clone();
    takt_platform::start_watcher(Arc::new(move |e| sink.lock().unwrap().push(e))).unwrap();
    assert!(takt_platform::start_watcher(Arc::new(|_| {})).is_err(), "두 번 시작하지 않음");
    let pid = std::process::id();
    let send = |m: u32, w: usize| takt_platform::send_to_watcher(pid, m, w).unwrap();
    assert_eq!(send(msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND), 1);
    assert_eq!(send(msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC), 1);
    assert_eq!(send(msg::WM_QUERYENDSESSION, 0), 1, "종료를 막지 않는다");
    assert_eq!(send(msg::WM_ENDSESSION, 1), 0);
    let events = got.lock().unwrap().clone();
    assert_eq!(
        events,
        vec![PlatformEvent::Suspend, PlatformEvent::Resume, PlatformEvent::QueryEndSession, PlatformEvent::EndSession { ending: true }]
    );
    let actions: Vec<_> = events.into_iter().filter_map(to_action).collect();
    assert_eq!(actions, vec![Action::SystemSuspend, Action::SystemResume, Action::Shutdown]);
    assert!(takt_platform::send_to_watcher(4_000_000_000, msg::WM_QUERYENDSESSION, 0).is_err(), "없는 프로세스");
}

/// 4-5 단일 실행: 같은 이름은 하나만 잡히고, 두 번째가 보낸 명령이 첫째에게 간다. 놓으면 다시 잡을 수 있다.
#[test]
fn single_instance_and_command_pipe() {
    use std::path::Path;
    use takt_platform::{acquire_single_instance, instance_name, send_to_first, serve_commands};
    let name = instance_name(Path::new(&format!("C:/takt-test/{}/takt.db", std::process::id())));
    assert_eq!(name, instance_name(Path::new(&format!("c:\\TAKT-TEST\\{}\\takt.db", std::process::id()))), "경로 표기 차이는 같은 이름");
    assert_ne!(name, instance_name(Path::new("C:/other/takt.db")));

    let first = acquire_single_instance(&name).expect("첫 실행");
    assert!(acquire_single_instance(&name).is_none(), "두 번째는 잡지 못함");
    let got = Arc::new(Mutex::new(Vec::<String>::new()));
    let g = got.clone();
    serve_commands(&name, Box::new(move |c| g.lock().unwrap().push(c))).unwrap();
    assert!(send_to_first(&name, "show"));
    let t0 = std::time::Instant::now();
    while got.lock().unwrap().is_empty() && t0.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(*got.lock().unwrap(), vec!["show".to_string()]);
    drop(first);
    assert!(acquire_single_instance(&name).is_some(), "첫 실행이 끝나면 다시 잡힘");
}

/// 기록 화면의 현지 시각 변환: 지금 시각을 바꾸면 GetLocalTime과 같은 날짜가 나온다.
#[test]
fn utc_to_local_matches_local_date() {
    let now = SystemClock.now().wall_ms;
    let t = takt_platform::to_local(now);
    assert_eq!(format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), takt_platform::local_date());
    assert!(t.hour < 24 && t.minute < 60);
}

/// 7단계: 설치·제거 전에 떠 있는 Takt를 정상 종료시키고 기다린다. 없으면 바로 true, 끝나지 않으면 false.
#[test]
fn quit_and_wait_waits_for_the_first_instance() {
    use std::time::{Duration, Instant};
    use takt_platform::{acquire_single_instance, instance_name, quit_and_wait, serve_commands};
    let name = instance_name(std::path::Path::new(&format!("C:/takt-test-quit/{}/takt.db", std::process::id())));
    assert!(quit_and_wait(&name, Duration::from_secs(1)), "떠 있지 않음");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let n = name.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let app = std::thread::spawn(move || {
        let guard = acquire_single_instance(&n).unwrap();
        serve_commands(&n, Box::new(move |c| drop(tx.send(c)))).unwrap();
        ready_tx.send(()).unwrap();
        assert_eq!(rx.recv().unwrap(), "quit"); // 첫 요청은 무시(끝나지 않는 앱)
        assert_eq!(rx.recv().unwrap(), "quit");
        std::thread::sleep(Duration::from_millis(300)); // 저장하는 데 걸린 시간
        drop(guard);
    });
    ready_rx.recv().unwrap();
    assert!(!quit_and_wait(&name, Duration::from_millis(400)), "끝나지 않으면 false");
    let t0 = Instant::now();
    assert!(quit_and_wait(&name, Duration::from_secs(5)));
    assert!(t0.elapsed() >= Duration::from_millis(300), "끝날 때까지 기다림");
    app.join().unwrap();
}

/// 보낸 명령은 빠짐없이 닿는다. 여럿이 잇달아 보내면, 첫 실행이 기다리기 시작하기도 전에 보내고 끊은 것이 섞인다.
#[test]
fn commands_sent_in_a_burst_all_arrive() {
    use takt_platform::{instance_name, send_to_first, serve_commands};
    let name = instance_name(std::path::Path::new(&format!("C:/takt-test-burst/{}/takt.db", std::process::id())));
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    serve_commands(&name, Box::new(move |c| drop(tx.send(c)))).unwrap();
    let senders: Vec<_> = (0..8)
        .map(|t| {
            let n = name.clone();
            std::thread::spawn(move || (0..40).map(|i| format!("{}-{}", t, i)).filter(|c| send_to_first(&n, c)).collect::<Vec<_>>())
        })
        .collect();
    let mut sent: Vec<String> = senders.into_iter().flat_map(|s| s.join().unwrap()).collect();
    let mut got = Vec::new();
    while let Ok(c) = rx.recv_timeout(std::time::Duration::from_millis(500)) {
        got.push(c);
    }
    sent.sort();
    got.sort();
    assert!(sent.len() > 200, "보낸 것이 너무 적음: {}", sent.len());
    assert_eq!(got, sent, "보냈다고 한 명령이 사라짐");
}
