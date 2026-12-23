//! Sleep and shutdown notifications → Action. The PC is not really put to sleep; simulated notifications are sent along the
//! same window message path as the real ones.

use std::sync::{Arc, Mutex};
use takt_core::{Action, Clock};
use takt_platform::{msg, to_action, PlatformEvent, SystemClock};

#[test]
fn notice_to_action_mapping() {
    assert_eq!(to_action(PlatformEvent::Suspend), Some(Action::SystemSuspend));
    assert_eq!(to_action(PlatformEvent::Resume), Some(Action::SystemResume));
    assert_eq!(to_action(PlatformEvent::QueryEndSession), None, "the shutdown question can be canceled, so it does not pause");
    assert_eq!(to_action(PlatformEvent::EndSession { ending: true }), Some(Action::Shutdown));
    assert_eq!(to_action(PlatformEvent::EndSession { ending: false }), None, "shutdown canceled");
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
    assert_eq!(to_action(PlatformEvent::DisplayChange), None, "a display change has nothing to do with the timer");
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
    assert!((250..=1_000).contains(&dm), "mono elapsed {}", dm);
    assert!((dm - db).abs() <= 40, "while awake the two clocks differ by no more than the tick error: {} vs {}", dm, db);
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
    assert!(takt_platform::start_watcher(Arc::new(|_| {})).is_err(), "does not start twice");
    let pid = std::process::id();
    let send = |m: u32, w: usize| takt_platform::send_to_watcher(pid, m, w).unwrap();
    assert_eq!(send(msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND), 1);
    assert_eq!(send(msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC), 1);
    assert_eq!(send(msg::WM_QUERYENDSESSION, 0), 1, "does not block the shutdown");
    assert_eq!(send(msg::WM_ENDSESSION, 1), 0);
    let events = got.lock().unwrap().clone();
    assert_eq!(
        events,
        vec![PlatformEvent::Suspend, PlatformEvent::Resume, PlatformEvent::QueryEndSession, PlatformEvent::EndSession { ending: true }]
    );
    let actions: Vec<_> = events.into_iter().filter_map(to_action).collect();
    assert_eq!(actions, vec![Action::SystemSuspend, Action::SystemResume, Action::Shutdown]);
    assert!(takt_platform::send_to_watcher(4_000_000_000, msg::WM_QUERYENDSESSION, 0).is_err(), "no such process");
}

/// Single instance: a name is held by only one, and a command sent by the second goes to the first. Once released, the name
/// can be acquired again.
#[test]
fn single_instance_and_command_pipe() {
    use std::path::Path;
    use takt_platform::{acquire_single_instance, instance_name, send_to_first, serve_commands};
    let name = instance_name(Path::new(&format!("C:/takt-test/{}/takt.db", std::process::id())));
    assert_eq!(name, instance_name(Path::new(&format!("c:\\TAKT-TEST\\{}\\takt.db", std::process::id()))), "same name for either spelling");
    assert_ne!(name, instance_name(Path::new("C:/other/takt.db")));

    let first = acquire_single_instance(&name).expect("first instance");
    assert!(acquire_single_instance(&name).is_none(), "the second cannot acquire it");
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
    assert!(acquire_single_instance(&name).is_some(), "acquired again once the first instance has ended");
}

/// Local time conversion for the History screen: converting the current time gives the same date as GetLocalTime.
#[test]
fn utc_to_local_matches_local_date() {
    let now = SystemClock.now().wall_ms;
    let t = takt_platform::to_local(now);
    assert_eq!(format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), takt_platform::local_date());
    assert!(t.hour < 24 && t.minute < 60);
}

/// Before installing or uninstalling: makes the running app exit normally and waits. True at once if there is none, false if
/// it does not exit.
#[test]
fn quit_and_wait_waits_for_the_first_instance() {
    use std::time::{Duration, Instant};
    use takt_platform::{acquire_single_instance, instance_name, quit_and_wait, serve_commands};
    let name = instance_name(std::path::Path::new(&format!("C:/takt-test-quit/{}/takt.db", std::process::id())));
    assert!(quit_and_wait(&name, Duration::from_secs(1)), "not running");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let n = name.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let app = std::thread::spawn(move || {
        let guard = acquire_single_instance(&n).unwrap();
        serve_commands(&n, Box::new(move |c| drop(tx.send(c)))).unwrap();
        ready_tx.send(()).unwrap();
        assert_eq!(rx.recv().unwrap(), "quit"); // the first request is ignored (an app that does not exit)
        assert_eq!(rx.recv().unwrap(), "quit");
        std::thread::sleep(Duration::from_millis(300)); // the time it took to save
        drop(guard);
    });
    ready_rx.recv().unwrap();
    assert!(!quit_and_wait(&name, Duration::from_millis(400)), "false if it does not exit");
    let t0 = Instant::now();
    assert!(quit_and_wait(&name, Duration::from_secs(5)));
    assert!(t0.elapsed() >= Duration::from_millis(300), "waits until it has exited");
    app.join().unwrap();
}

/// Every command that was sent arrives. When several senders send in quick succession, some of them have sent and disconnected
/// before the first instance has even started waiting.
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
    assert!(sent.len() > 200, "too few were sent: {}", sent.len());
    assert_eq!(got, sent, "a command reported as sent was lost");
}
