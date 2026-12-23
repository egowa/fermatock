//! `run`: 표준 입력 명령 + 실제 시계 + 실제 절전·종료 통지로 타이머를 돌린다.

use crate::Args;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use takt_core::{Action, Mode, Settings, Status};
use takt_platform::{msg, PlatformEvent, SystemClock};
use takt_service::{Event, Options, Service};

const MIN: i64 = 60_000;

enum Msg {
    Line(String),
    Eof,
    Platform(PlatformEvent, mpsc::SyncSender<()>),
}

enum Flow {
    Continue,
    /// 이미 답을 냈다(확인 질문). `ok` 줄을 붙이지 않는다.
    Answered,
    Quit,
}

pub(crate) fn out(line: &str) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", line);
    let _ = o.flush();
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

pub(crate) fn state_line(svc: &mut Service<SystemClock>) -> String {
    let s = svc.snapshot();
    let now = svc.now();
    format!(
        "state mode={} status={} remaining_ms={} target_ms={} cycle={} interval={} task={} last_completed={} session={} mono={} wall={}{}",
        s.mode.as_str(),
        s.status.as_str(),
        s.remaining_ms,
        s.target_ms,
        s.cycle_count,
        s.long_break_interval,
        opt(s.selected_task),
        opt(s.last_completed.map(|m| m.as_str())),
        opt(s.session_id),
        now.mono_ms,
        now.wall_ms,
        s.store_error.map(|e| format!(" store_error={:?}", e)).unwrap_or_default()
    )
}

pub(crate) fn event_line(e: &Event) -> String {
    match e {
        Event::Completed { finished, next, auto_started } => {
            format!("event completed finished={} next={} auto={}", finished.as_str(), next.as_str(), auto_started)
        }
        Event::Sound(c) => format!("event sound cue={}", if *c == takt_core::SoundCue::FocusDone { "focus_done" } else { "break_done" }),
        Event::SleepDetected { slept_ms } => format!("event sleep_detected slept_ms={}", slept_ms),
        Event::CycleReset(r) => format!("event cycle_reset reason={:?}", r),
        Event::StoreError(m) => format!("event store_error msg={:?}", m),
    }
}

fn print_events(events: &[Event]) {
    for e in events {
        out(&event_line(e));
    }
}

fn notice_name(ev: PlatformEvent) -> String {
    match ev {
        PlatformEvent::Suspend => "suspend".into(),
        PlatformEvent::Resume => "resume".into(),
        PlatformEvent::QueryEndSession => "query_end_session".into(),
        PlatformEvent::DisplayChange => "display_change".into(),
        PlatformEvent::EndSession { ending } => format!("end_session ending={}", ending),
        PlatformEvent::ConsoleCtrl(k) => format!("console_ctrl kind={}", k),
    }
}

pub fn main(a: &Args) -> Result<i32, String> {
    let db = a.db()?;
    let quiet = a.has("--quiet");
    let backup = a.value("--backup-dir").map(|d| (std::path::PathBuf::from(d), takt_platform::local_date()));
    let opts = Options { checkpoint_every_ms: a.num("--checkpoint-ms")?, backup };
    let mut svc = Service::open(&db, SystemClock, opts).map_err(|e| e.to_string())?;

    // 개발용 짧은 세션(초 단위). 검증을 건너뛰므로 화면에서는 쓰지 않는다.
    let mut s = svc.settings().clone();
    let mut dev = false;
    for (flag, field) in [("--focus-sec", 0), ("--short-sec", 1), ("--long-sec", 2)] {
        if let Some(sec) = a.num::<f64>(flag)? {
            let ms = (sec * 1000.0).round() as i64;
            match field {
                0 => s.focus_ms = ms,
                1 => s.short_break_ms = ms,
                _ => s.long_break_ms = ms,
            }
            dev = true;
        }
    }
    if let Some(n) = a.num::<u32>("--interval")? {
        s.long_break_interval = n;
        dev = true;
    }
    if let Some(v) = a.onoff("--auto-break")? {
        s.auto_start_breaks = v;
        dev = true;
    }
    if let Some(v) = a.onoff("--auto-focus")? {
        s.auto_start_focus = v;
        dev = true;
    }
    if dev {
        if !s.is_sane() {
            return Err("설정 값이 말이 안 됩니다".into());
        }
        svc.set_settings_unchecked(s).map_err(|e| e.to_string())?;
    }

    let info = svc.open_info().clone();
    out(&format!(
        "open pid={} created={} version={} migrated_from={} recovered={} quarantined={} backup={}",
        std::process::id(),
        info.report.created,
        info.report.version,
        opt(info.report.migrated_from),
        info.recovered_from_running,
        opt(info.report.quarantined.map(|p| p.display().to_string())),
        opt(info.backup_made.map(|p| p.display().to_string()).or(info.backup_error))
    ));
    out(&state_line(&mut svc));

    let (tx, rx) = mpsc::channel::<Msg>();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(l) => {
                        if tx.send(Msg::Line(l)).is_err() {
                            return;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(Msg::Eof);
        });
    }
    let watching = !a.has("--no-watch");
    if watching {
        let tx = Mutex::new(tx.clone());
        let handler = Arc::new(move |ev: PlatformEvent| {
            // 저장이 끝날 때까지 통지 처리를 붙잡는다(Windows는 처리가 끝나면 곧 절전·종료한다).
            let (ack_tx, ack_rx) = mpsc::sync_channel(1);
            if tx.lock().unwrap().send(Msg::Platform(ev, ack_tx)).is_ok() {
                let _ = ack_rx.recv_timeout(Duration::from_secs(4));
            }
        });
        takt_platform::start_watcher(handler)?;
        takt_platform::watch_console()?;
    }
    drop(tx);

    let mut eof = false;
    loop {
        if eof && svc.snapshot().status != Status::Running {
            // 입력이 끝났고 진행 중인 세션도 없으면 저장하고 끝낸다.
            print_events(&svc.shutdown());
            out(&state_line(&mut svc));
            out("bye");
            return Ok(0);
        }
        let now_mono = svc.now().mono_ms;
        let wait = match svc.next_wake_mono() {
            Some(w) => Duration::from_millis((w - now_mono).max(0) as u64),
            None => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => {
                let ev = svc.tick();
                if !ev.is_empty() {
                    print_events(&ev);
                    if !quiet {
                        out(&state_line(&mut svc));
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) | Ok(Msg::Eof) => {
                // 입력이 끝났다. 받을 것이 더 없으므로 다음 깨어날 때까지 그냥 잔다.
                // (채널이 끊긴 뒤 recv_timeout은 바로 돌아오므로 여기서 기다리지 않으면 헛돈다.)
                if eof {
                    std::thread::sleep(wait);
                    let ev = svc.tick();
                    if !ev.is_empty() {
                        print_events(&ev);
                        if !quiet {
                            out(&state_line(&mut svc));
                        }
                    }
                }
                eof = true;
            }
            Ok(Msg::Platform(ev, ack)) => {
                out(&format!("notice {}", notice_name(ev)));
                let action = takt_platform::to_action(ev);
                let shutdown = action == Some(Action::Shutdown);
                if let Some(act) = action {
                    match svc.dispatch(act) {
                        Ok(evs) => print_events(&evs),
                        Err(e) => out(&format!("err {}", e)),
                    }
                }
                out(&state_line(&mut svc));
                let _ = ack.send(());
                if shutdown {
                    out("bye");
                    return Ok(0);
                }
            }
            Ok(Msg::Line(line)) => {
                let line = line.trim().to_string();
                if line.is_empty() {
                    continue;
                }
                match command(&mut svc, &line, quiet) {
                    Ok(Flow::Continue) => out(&format!("ok {}", line.split_whitespace().next().unwrap_or(""))),
                    Ok(Flow::Answered) => {}
                    Ok(Flow::Quit) => {
                        out("bye");
                        return Ok(0);
                    }
                    Err(e) => out(&format!("err {}", e)),
                }
            }
        }
    }
}

const HELP: &str = "명령: start pause resume toggle | reset [-y] | mode focus|short|long [-y] | len <분> | cycle-reset
      select <id>|none | add <제목> | done <id> | undone <id> | del <id> | tasks | records [unassigned]
      assign <기록id> <할일id>|none | set focus=25 short=5 long=15 interval=4 auto-break=on auto-focus=off
      settings | status | notice suspend|resume|query-end|end | stall <ms> | tickstorm <n> | quit";

fn command(svc: &mut Service<SystemClock>, line: &str, quiet: bool) -> Result<Flow, String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let arg = |i: usize| parts.get(i).copied().ok_or_else(|| format!("인자가 부족합니다: {}", line));
    let yes = parts.contains(&"-y");
    let act = |svc: &mut Service<SystemClock>, a: Action| -> Result<(), String> {
        let ev = svc.dispatch(a).map_err(|e| e.to_string())?;
        print_events(&ev);
        Ok(())
    };
    let wall = svc.now().wall_ms;
    match parts[0] {
        "help" => {
            out(HELP);
            return Ok(Flow::Continue);
        }
        "start" => act(svc, Action::Start)?,
        "pause" => act(svc, Action::Pause)?,
        "resume" => act(svc, Action::Resume)?,
        "toggle" => act(svc, Action::Toggle)?,
        "reset" | "mode" => {
            let a = if parts[0] == "reset" {
                Action::Reset
            } else {
                Action::SwitchMode(Mode::parse(arg(1)?).ok_or("모드는 focus|short|long")?)
            };
            if svc.needs_confirmation(&a) && !yes {
                // P-03: 진행 중인 집중을 버리는 조작은 한 번 확인한다.
                out(&format!("confirm-needed {} (이 집중 세션을 버릴까요? 버리려면 -y를 붙여 다시)", parts[0]));
                return Ok(Flow::Answered);
            }
            act(svc, a)?;
        }
        "len" => {
            let m: i64 = arg(1)?.parse().map_err(|_| "분은 정수")?;
            act(svc, Action::SetSessionLength(m * MIN))?;
        }
        "cycle-reset" => act(svc, Action::ResetCycle)?,
        "select" => {
            let t = if arg(1)? == "none" { None } else { Some(arg(1)?.parse::<i64>().map_err(|_| "할 일 id")?) };
            print_events(&svc.select_task(t).map_err(|e| e.to_string())?);
        }
        "add" => {
            let title = line.split_once(' ').map(|x| x.1).ok_or("제목이 필요합니다")?;
            let id = svc.store_mut().add_task(title, None, wall).map_err(|e| e.to_string())?;
            out(&format!("task-added id={}", id));
        }
        "done" | "undone" => {
            let id: i64 = arg(1)?.parse().map_err(|_| "할 일 id")?;
            print_events(&svc.set_task_done(id, parts[0] == "done").map_err(|e| e.to_string())?);
        }
        "del" => {
            let id: i64 = arg(1)?.parse().map_err(|_| "할 일 id")?;
            print_events(&svc.delete_task(id).map_err(|e| e.to_string())?);
        }
        "tasks" => {
            for t in svc.store().list_tasks(true).map_err(|e| e.to_string())? {
                out(&format!(
                    "task id={} done={} title={:?} estimate={} focus_count={} focus_ms={}",
                    t.id,
                    t.done,
                    t.title,
                    opt(t.estimate),
                    t.focus_count,
                    t.focus_ms
                ));
            }
        }
        "records" => {
            let rows = svc.store().list_records(parts.get(1) == Some(&"unassigned"), 1000).map_err(|e| e.to_string())?;
            out(&format!("records count={}", rows.len()));
            for r in rows {
                out(&format!(
                    "record id={} session={} task={} duration_ms={} completed_at={}",
                    r.id,
                    r.session_id,
                    opt(r.task_id),
                    r.duration_ms,
                    r.completed_at_utc
                ));
            }
        }
        "assign" => {
            let rec: i64 = arg(1)?.parse().map_err(|_| "기록 id")?;
            let t = if arg(2)? == "none" { None } else { Some(arg(2)?.parse::<i64>().map_err(|_| "할 일 id")?) };
            svc.store().assign_record(rec, t).map_err(|e| e.to_string())?;
        }
        "set" => {
            let mut s: Settings = svc.settings().clone();
            for kv in &parts[1..] {
                let (k, v) = kv.split_once('=').ok_or("키=값")?;
                let mins = || v.parse::<i64>().map(|m| m * MIN).map_err(|_| format!("{}: 분은 정수", k));
                match k {
                    "focus" => s.focus_ms = mins()?,
                    "short" => s.short_break_ms = mins()?,
                    "long" => s.long_break_ms = mins()?,
                    "interval" => s.long_break_interval = v.parse().map_err(|_| "interval은 정수")?,
                    "auto-break" => s.auto_start_breaks = v == "on",
                    "auto-focus" => s.auto_start_focus = v == "on",
                    _ => return Err(format!("모르는 설정: {}", k)),
                }
            }
            act(svc, Action::UpdateSettings(s))?;
        }
        "settings" => {
            let s = svc.settings().clone();
            out(&format!(
                "settings focus_ms={} short_ms={} long_ms={} interval={} auto_break={} auto_focus={}",
                s.focus_ms, s.short_break_ms, s.long_break_ms, s.long_break_interval, s.auto_start_breaks, s.auto_start_focus
            ));
        }
        "status" => {
            out(&state_line(svc));
            return Ok(Flow::Continue);
        }
        "notice" => {
            // 가상 통지: 실제 Windows 통지와 같은 창 메시지 경로로 자기 통지 창에 보낸다.
            let (m, w) = match arg(1)? {
                "suspend" => (msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND),
                "resume" => (msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC),
                "query-end" => (msg::WM_QUERYENDSESSION, 0),
                "end" => (msg::WM_ENDSESSION, 1),
                x => return Err(format!("모르는 통지: {}", x)),
            };
            let pid = std::process::id();
            // 통지 처리가 이 반복문의 응답을 기다리므로 다른 스레드에서 보낸다.
            std::thread::spawn(move || {
                if let Err(e) = takt_platform::send_to_watcher(pid, m, w) {
                    out(&format!("err notice {}", e));
                }
            });
            return Ok(Flow::Continue);
        }
        "stall" => {
            // 화면이 멈춘 상황 흉내: 이 동안 아무도 tick을 부르지 않는다.
            let ms: u64 = arg(1)?.parse().map_err(|_| "ms")?;
            std::thread::sleep(Duration::from_millis(ms));
            return Ok(Flow::Continue);
        }
        "tickstorm" => {
            let n: u32 = arg(1)?.parse().map_err(|_| "횟수")?;
            for _ in 0..n {
                print_events(&svc.tick());
            }
        }
        "quit" | "exit" => {
            print_events(&svc.shutdown());
            out(&state_line(svc));
            return Ok(Flow::Quit);
        }
        x => return Err(format!("모르는 명령: {} (help)", x)),
    }
    if !quiet {
        out(&state_line(svc));
    }
    Ok(Flow::Continue)
}

/// `status`: 저장 파일에 무엇이 들어 있는지 본다(복원하지 않고 그대로).
pub fn status(a: &Args) -> Result<i32, String> {
    let db = a.db()?;
    let (store, rep) = takt_store::Store::open(&db).map_err(|e| e.to_string())?;
    out(&format!(
        "open created={} version={} quarantined={}",
        rep.created,
        rep.version,
        opt(rep.quarantined.map(|p| p.display().to_string()))
    ));
    let settings = store.load_settings().map_err(|e| e.to_string())?;
    out(&format!(
        "settings focus_ms={} short_ms={} long_ms={} interval={} auto_break={} auto_focus={}",
        settings.focus_ms,
        settings.short_break_ms,
        settings.long_break_ms,
        settings.long_break_interval,
        settings.auto_start_breaks,
        settings.auto_start_focus
    ));
    match store.load_timer().map_err(|e| e.to_string())? {
        None => out("saved none"),
        Some(t) => out(&format!(
            "saved mode={} status={} remaining_ms={} target_ms={} cycle={} session={}",
            t.mode.as_str(),
            t.status.as_str(),
            t.remaining_ms,
            t.target_ms,
            t.cycle_count,
            opt(t.session_id)
        )),
    }
    out(&format!("records count={}", store.record_count().map_err(|e| e.to_string())?));
    out(&format!("integrity {}", store.integrity_check().map_err(|e| e.to_string())?));
    Ok(0)
}
