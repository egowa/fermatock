//! `check`: end-to-end checks of the timer rules, without the interface, using sessions that last a few seconds.
//!
//! Starts itself (`takt-cli run`) as a child process, sends commands on standard input, and judges the output
//! lines. Everything is real: the clock, the SQLite file, and the process being killed. Sleep and Windows
//! shutdown notifications are sent to the child's hidden watcher window along the same window-message path as
//! real ones (the PC is not actually put to sleep).

use crate::run::out;
use crate::stress;
use crate::Args;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use takt_platform::msg;

type Kv = HashMap<String, String>;

fn kv(line: &str) -> Kv {
    line.split_whitespace().skip(1).filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn num(m: &Kv, k: &str) -> i64 {
    m.get(k).and_then(|v| v.parse().ok()).unwrap_or(i64::MIN)
}

struct Proc {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    log: Vec<String>,
    name: String,
}

impl Proc {
    fn spawn(exe: &Path, name: &str, db: &Path, extra: &[&str]) -> Result<Proc, String> {
        let mut child = Command::new(exe)
            .arg("run")
            .arg("--db")
            .arg(db)
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{}: failed to start {}", name, e))?;
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        });
        let stdin = child.stdin.take();
        let mut p = Proc { child, stdin, rx, log: Vec::new(), name: name.to_string() };
        p.wait_for(0, |l| l.starts_with("open "), 10_000)?;
        Ok(p)
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn mark(&self) -> usize {
        self.log.len()
    }

    /// The first line after `since` that matches.
    fn wait_for(&mut self, since: usize, pred: impl Fn(&str) -> bool, timeout_ms: u64) -> Result<String, String> {
        if let Some(l) = self.log[since.min(self.log.len())..].iter().find(|l| pred(l)) {
            return Ok(l.clone());
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(l) => {
                    self.log.push(l.clone());
                    if pred(&l) {
                        return Ok(l);
                    }
                }
                Err(_) => {
                    let tail: Vec<&String> = self.log.iter().rev().take(6).collect();
                    return Err(format!("{}: the expected line did not arrive within {} ms. Last output: {:?}", self.name, timeout_ms, tail));
                }
            }
        }
    }

    /// Sends a command and collects the lines up to `ok`, `err`, `confirm-needed` or `bye`.
    fn cmd(&mut self, c: &str) -> Result<Vec<String>, String> {
        let since = self.mark();
        let w = self.stdin.as_mut().ok_or("input is closed")?;
        writeln!(w, "{}", c).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
        let end = self.wait_for(
            since,
            |l| l.starts_with("ok ") || l.starts_with("err ") || l.starts_with("confirm-needed") || l == "bye",
            15_000,
        )?;
        if end.starts_with("err ") {
            return Err(format!("{}: `{}` → {}", self.name, c, end));
        }
        let lines = self.log[since..].to_vec();
        Ok(lines)
    }

    fn state(&mut self) -> Result<Kv, String> {
        let lines = self.cmd("status")?;
        let l = lines.iter().rev().find(|l| l.starts_with("state ")).ok_or("no state line")?;
        Ok(kv(l))
    }

    fn records(&mut self) -> Result<Vec<Kv>, String> {
        let lines = self.cmd("records")?;
        Ok(lines.iter().filter(|l| l.starts_with("record ")).map(|l| kv(l)).collect())
    }

    fn quit(&mut self) -> Result<(), String> {
        self.cmd("quit")?;
        self.wait_exit(5_000)
    }

    fn wait_exit(&mut self, ms: u64) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(format!("{}: did not exit within {} ms", self.name, ms))
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.kill();
        }
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn ensure(cond: bool, what: impl Into<String>) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(what.into())
    }
}

fn near(got: i64, want: i64, tol: i64, what: &str) -> Result<(), String> {
    ensure((got - want).abs() <= tol, format!("{}: {} (expected {} ± {})", what, got, want, tol))
}

struct Ctx {
    exe: PathBuf,
    dir: PathBuf,
    kill_rounds: u32,
}

impl Ctx {
    fn db(&self, name: &str) -> PathBuf {
        let d = self.dir.join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("takt.db")
    }
}

type Check = fn(&Ctx) -> Result<String, String>;

const ALL: &[(&str, &str, Check)] = &[
    ("pause-resume", "pause and resume several times: time does not run down while paused", pause_resume),
    ("reset", "reset an unfinished focus session: nothing is recorded", reset_unfinished),
    ("long-break", "four focus sessions: long break is ready, and not running when auto-start is off", long_break_after_four),
    ("auto-start", "each auto-start setting applies only to its own kind of session", auto_start_each),
    ("quit", "quit while running, then start again: a paused session with the same remaining time", quit_and_restart),
    ("kill", "kill, then start again: restored as paused, downtime not counted, loss <= checkpoint interval", kill_and_restart),
    ("kill-during-writes", "kill repeatedly during writes: file intact, no duplicate completion, counter = number of records", kill_during_writes),
    ("sleep", "sleep notification (simulated): paused and saved at once, still paused after wake, sleep not counted", sleep_notification),
    ("shutdown", "shutdown notification (simulated): keeps running on the query, saves the exact remaining time on shutdown", shutdown_notification),
    ("stall", "sessions end while the loop is stalled: no accumulated drift, no duplicate record", stalled_loop),
];

pub fn main(a: &Args) -> Result<i32, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join(format!("takt-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ctx = Ctx { exe, dir: dir.clone(), kill_rounds: a.num("--kill-rounds")?.unwrap_or(30) };
    let only = a.value("--only");
    let started = Instant::now();
    let mut rows = Vec::new();
    let mut failed = 0;
    for (id, what, f) in ALL {
        if only.as_deref().is_some_and(|o| !id.starts_with(o)) {
            continue;
        }
        let t = Instant::now();
        let r = f(&ctx);
        let secs = t.elapsed().as_secs_f64();
        let (mark, detail) = match r {
            Ok(d) => ("PASS", d),
            Err(e) => {
                failed += 1;
                ("FAIL", e)
            }
        };
        out(&format!("{} {} ({:.1} s) {} — {}", id, mark, secs, what, detail));
        rows.push(format!("| {} | {} | {} | {} | {:.1} s |", id, mark, what, detail.replace('|', "/"), secs));
    }
    let total = started.elapsed().as_secs_f64();
    out(&format!("check done: {} checks, {} failed, {:.1} s", rows.len(), failed, total));
    if let Some(path) = a.value("--out") {
        let mut md = String::new();
        md.push_str(&format!(
            "<!-- takt-cli check results. Written at (UTC ms): {} / took {:.1} s -->\n",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            total
        ));
        md.push_str("| Check | Result | Scenario | Observed | Time |\n|---|---|---|---|---:|\n");
        for r in &rows {
            md.push_str(r);
            md.push('\n');
        }
        std::fs::write(&path, md).map_err(|e| e.to_string())?;
    }
    if !a.has("--keep") {
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        out(&format!("working folder: {}", dir.display()));
    }
    Ok(if failed == 0 { 0 } else { 1 })
}

// ---------------- Scenarios ----------------

fn pause_resume(c: &Ctx) -> Result<String, String> {
    let db = c.db("pause-resume");
    let mut p = Proc::spawn(&c.exe, "pause-resume", &db, &["--focus-sec", "3"])?;
    p.cmd("start")?;
    sleep(500);
    p.cmd("pause")?;
    let r1 = num(&p.state()?, "remaining_ms");
    sleep(1_000);
    let r2 = num(&p.state()?, "remaining_ms");
    ensure(r1 == r2, format!("time ran down during the first pause {} → {}", r1, r2))?;
    p.cmd("resume")?;
    sleep(500);
    p.cmd("pause")?;
    let r3 = num(&p.state()?, "remaining_ms");
    sleep(1_000);
    let r4 = num(&p.state()?, "remaining_ms");
    ensure(r3 == r4, format!("time ran down during the second pause {} → {}", r3, r4))?;
    let since = p.mark();
    let t = Instant::now();
    p.cmd("resume")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 5_000)?;
    let tail = t.elapsed().as_millis() as i64;
    near(tail, r4, 250, "time from resume to completion (must equal the remaining time)")?;
    let recs = p.records()?;
    ensure(recs.len() == 1, format!("{} records", recs.len()))?;
    ensure(num(&recs[0], "duration_ms") == 3_000, "the record's length is the session length, 3000 ms")?;
    p.quit()?;
    Ok(format!(
        "remaining time over two 1 s pauses: {}→{}, {}→{} ms (no change). Completed {} ms after resume ({} ms were left). 1 record of 3000 ms",
        r1, r2, r3, r4, tail, r4
    ))
}

fn reset_unfinished(c: &Ctx) -> Result<String, String> {
    let db = c.db("reset");
    let mut p = Proc::spawn(&c.exe, "reset", &db, &["--focus-sec", "3"])?;
    p.cmd("start")?;
    sleep(1_000);
    let first = p.cmd("reset")?;
    ensure(first.iter().any(|l| l.starts_with("confirm-needed")), "resetting a running focus session must ask for confirmation (P-03)")?;
    ensure(p.state()?.get("status").map(String::as_str) == Some("running"), "keeps running until confirmed")?;
    p.cmd("reset -y")?;
    let s = p.state()?;
    ensure(s["status"] == "ready" && num(&s, "remaining_ms") == 3_000, format!("state after reset {:?}", s))?;
    sleep(3_000); // past the time the session would have ended
    let s = p.state()?;
    ensure(s["status"] == "ready", "a session that was reset must not complete on its own")?;
    let n = p.records()?.len();
    ensure(n == 0, format!("{} records", n))?;
    p.quit()?;
    let (store, _) = takt_store::Store::open(&db).map_err(|e| e.to_string())?;
    ensure(store.record_count().map_err(|e| e.to_string())? == 0, "no record in the file either")?;
    Ok("reset after 1 s → confirmation prompt (confirm-needed), reset -y → ready, 3000 ms. Still 0 records 3 s later (0 in the file too)".into())
}

fn long_break_after_four(c: &Ctx) -> Result<String, String> {
    let db = c.db("long-break");
    let mut p = Proc::spawn(&c.exe, "long-break", &db, &["--focus-sec", "1", "--short-sec", "1", "--long-sec", "1", "--interval", "4"])?;
    let mut cycles = Vec::new();
    for i in 0..4 {
        let since = p.mark();
        p.cmd("start")?;
        p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 4_000)?;
        let s = p.state()?;
        cycles.push(num(&s, "cycle"));
        if i < 3 {
            ensure(s["mode"] == "short_break" && s["status"] == "ready", format!("after session {}: {:?}", i + 1, s))?;
            let since = p.mark();
            p.cmd("start")?;
            p.wait_for(since, |l| l.starts_with("event completed finished=short_break"), 4_000)?;
        }
    }
    sleep(1_500);
    let s = p.state()?;
    ensure(s["mode"] == "long_break", format!("mode after four sessions: {}", s["mode"]))?;
    ensure(s["status"] == "ready", format!("auto-start is off but the status is {}", s["status"]))?;
    ensure(cycles == vec![1, 2, 3, 4], format!("counter {:?}", cycles))?;
    // Finishing the long break sets the cycle to 0 (rule C3-a).
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=long_break"), 4_000)?;
    let after = p.state()?;
    ensure(num(&after, "cycle") == 0 && after["mode"] == "focus" && after["status"] == "ready", format!("after the long break {:?}", after))?;
    p.quit()?;
    Ok(format!("counter {:?}; after the fourth: long_break, ready (still ready 1.5 s later). After the long break: focus, ready, counter 0", cycles))
}

fn auto_start_each(c: &Ctx) -> Result<String, String> {
    // (a) Only breaks start automatically.
    let db = c.db("auto-start-breaks");
    let mut p = Proc::spawn(&c.exe, "auto-start-breaks", &db, &["--focus-sec", "1", "--short-sec", "1", "--auto-break", "on", "--auto-focus", "off"])?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus next=short_break auto=true"), 4_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "short_break" && s["status"] == "running", format!("the break did not start automatically {:?}", s))?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=false"), 4_000)?;
    sleep(800);
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "ready", format!("the focus session must not start automatically {:?}", s))?;
    p.quit()?;
    // (b) Only focus sessions start automatically.
    let db = c.db("auto-start-focus");
    let mut p = Proc::spawn(&c.exe, "auto-start-focus", &db, &["--focus-sec", "1", "--short-sec", "1", "--auto-break", "off", "--auto-focus", "on"])?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus next=short_break auto=false"), 4_000)?;
    sleep(800);
    let s = p.state()?;
    ensure(s["mode"] == "short_break" && s["status"] == "ready", format!("the break must not start automatically {:?}", s))?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=true"), 4_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "running", format!("the focus session did not start automatically {:?}", s))?;
    p.quit()?;
    Ok("breaks only: focus ends → break running, break ends → focus ready (still ready 0.8 s later). Focus only: focus ends → break ready (still ready 0.8 s later), break ends → focus running".into())
}

fn quit_and_restart(c: &Ctx) -> Result<String, String> {
    let db = c.db("quit");
    let mut p = Proc::spawn(&c.exe, "quit", &db, &["--focus-sec", "6"])?;
    p.cmd("start")?;
    sleep(1_500);
    let lines = p.cmd("quit")?;
    let at_quit = lines.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("no state line at quit")?;
    ensure(at_quit["status"] == "paused", "quitting saves the session as paused")?;
    let rem_quit = num(&at_quit, "remaining_ms");
    p.wait_exit(5_000)?;
    sleep(2_000); // time spent not running
    let mut p = Proc::spawn(&c.exe, "quit-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=false"), "a normal quit must not be reported as a recovery")?;
    let s = p.state()?;
    ensure(s["status"] == "paused", format!("status after restart: {}", s["status"]))?;
    let rem = num(&s, "remaining_ms");
    ensure(rem == rem_quit, format!("remaining time {} != {} at quit", rem, rem_quit))?;
    near(rem, 4_500, 300, "remaining time after running 1.5 s")?;
    sleep(1_000);
    ensure(num(&p.state()?, "remaining_ms") == rem, "time does not run down while paused after the restart")?;
    let since = p.mark();
    p.cmd("resume")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 8_000)?;
    ensure(p.records()?.len() == 1, "resuming and finishing gives 1 record")?;
    p.quit()?;
    Ok(format!(
        "quit after 1.5 s → saved as paused, {} ms. Started again after 2 s → paused, {} ms (the same); resumed and finished → 1 record",
        rem_quit, rem
    ))
}

fn kill_and_restart(c: &Ctx) -> Result<String, String> {
    let db = c.db("kill");
    let mut p = Proc::spawn(&c.exe, "kill", &db, &["--focus-sec", "20", "--checkpoint-ms", "1000"])?;
    let st = p.cmd("start")?;
    let start = st.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("no state line after start")?;
    sleep(3_400);
    let now_mono = num(&p.state()?, "mono");
    let ran = now_mono - num(&start, "mono");
    p.kill(); // TerminateProcess: no chance to save
    let actual_left = 20_000 - ran;
    sleep(1_500); // downtime
    let mut p = Proc::spawn(&c.exe, "kill-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=true"), format!("the recovery after a kill is not reported: {}", open))?;
    let s = p.state()?;
    ensure(s["status"] == "paused", format!("restored status: {}", s["status"]))?;
    let rem = num(&s, "remaining_ms");
    let lost = rem - actual_left;
    ensure(lost >= -60, format!("less time left than there really was (downtime was counted): {} left / really {}", rem, actual_left))?;
    ensure(lost <= 1_000 + 150, format!("lost more than the checkpoint interval: {} ms", lost))?;
    ensure(p.records()?.is_empty(), "no record")?;
    p.quit()?;
    Ok(format!(
        "killed after {} ms, started again 1.5 s later → paused, {} ms (really {} ms left; lost {} ms <= checkpoint 1000 ms), downtime not counted, 0 records",
        ran, rem, actual_left, lost
    ))
}

fn kill_during_writes(c: &Ctx) -> Result<String, String> {
    let db = c.db("kill-during-writes");
    let (records, last) = stress::kill_rounds(&c.exe, &db, c.kill_rounds, 0x5EED_1234)?;
    ensure(records > 0, "no session ever completed")?;
    Ok(format!("killed {} times (after a random 40 to 400 ms), every check passed. Last: {}", c.kill_rounds, last))
}

fn sleep_notification(c: &Ctx) -> Result<String, String> {
    let db = c.db("sleep");
    let mut p = Proc::spawn(&c.exe, "sleep", &db, &["--focus-sec", "20"])?;
    p.cmd("start")?;
    sleep(1_000);
    let since = p.mark();
    takt_platform::send_to_watcher(p.pid(), msg::WM_POWERBROADCAST, msg::PBT_APMSUSPEND)?;
    p.wait_for(since, |l| l == "notice suspend", 3_000)?;
    let at = p.wait_for(since, |l| l.starts_with("state "), 3_000)?;
    let s1 = kv(&at);
    ensure(s1["status"] == "paused", "paused as soon as the sleep notification arrives")?;
    let (store, _) = takt_store::Store::open(&db).map_err(|e| e.to_string())?;
    let saved = store.load_timer().map_err(|e| e.to_string())?.ok_or("nothing saved")?;
    drop(store);
    ensure(
        saved.status == takt_core::Status::Paused && saved.remaining_ms == num(&s1, "remaining_ms"),
        "saved to the file as paused while the notification is handled",
    )?;
    sleep(2_000); // counts as time asleep
    let since = p.mark();
    takt_platform::send_to_watcher(p.pid(), msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC)?;
    p.wait_for(since, |l| l == "notice resume", 3_000)?;
    sleep(500);
    let s2 = p.state()?;
    ensure(s2["status"] == "paused", "no automatic resume after wake (D-04)")?;
    ensure(num(&s2, "remaining_ms") == num(&s1, "remaining_ms"), "time does not run down during sleep")?;
    p.quit()?;
    Ok(format!(
        "PBT_APMSUSPEND → paused at once, {} ms (saved to the file too); PBT_APMRESUMEAUTOMATIC 2 s later → still paused, {} ms",
        num(&s1, "remaining_ms"),
        num(&s2, "remaining_ms")
    ))
}

fn shutdown_notification(c: &Ctx) -> Result<String, String> {
    let db = c.db("shutdown");
    let mut p = Proc::spawn(&c.exe, "shutdown", &db, &["--focus-sec", "20", "--checkpoint-ms", "30000"])?;
    p.cmd("start")?;
    sleep(1_200);
    let since = p.mark();
    let r = takt_platform::send_to_watcher(p.pid(), msg::WM_QUERYENDSESSION, 0)?;
    ensure(r == 1, "the shutdown query is not blocked (TRUE)")?;
    p.wait_for(since, |l| l == "notice query_end_session", 3_000)?;
    ensure(p.state()?["status"] == "running", "the query alone does not pause (the shutdown may be cancelled)")?;
    sleep(300);
    let since = p.mark();
    takt_platform::send_to_watcher(p.pid(), msg::WM_ENDSESSION, 1)?;
    let at = p.wait_for(since, |l| l.starts_with("state "), 3_000)?;
    let s = kv(&at);
    ensure(s["status"] == "paused", "saved as paused when the shutdown is confirmed")?;
    p.wait_for(since, |l| l == "bye", 3_000)?;
    p.wait_exit(5_000)?;
    let mut p = Proc::spawn(&c.exe, "shutdown-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=false"), "saved on the notification, so it is not a recovery")?;
    let s2 = p.state()?;
    ensure(num(&s2, "remaining_ms") == num(&s, "remaining_ms"), "remaining time after restart = the value at shutdown (exact, whatever the 30 s checkpoint)")?;
    near(num(&s2, "remaining_ms"), 18_500, 400, "remaining time after running 1.5 s")?;
    p.quit()?;
    Ok(format!(
        "WM_QUERYENDSESSION → TRUE, still running. WM_ENDSESSION(TRUE) → saved as paused, {} ms, then exit; {} ms after restart (exact)",
        num(&s, "remaining_ms"),
        num(&s2, "remaining_ms")
    ))
}

fn stalled_loop(c: &Ctx) -> Result<String, String> {
    let db = c.db("stall");
    let mut p = Proc::spawn(&c.exe, "stall", &db, &["--focus-sec", "2", "--short-sec", "2", "--auto-break", "on", "--auto-focus", "on"])?;
    let st = p.cmd("start")?;
    let start = st.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("no state line after start")?;
    let (m0, w0) = (num(&start, "mono"), num(&start, "wall"));
    // Stall the loop for 5.3 s (imitating a frozen interface or a background process).
    // Meanwhile a focus session (2 s) and a break (2 s) must end.
    let since = p.mark();
    p.cmd("stall 5300")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=true"), 3_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "running", format!("the focus session that followed automatically {:?}", s))?;
    let expect = 2_000 - ((num(&s, "mono") - m0) - 4_000);
    near(num(&s, "remaining_ms"), expect, 30, "remaining time of the new focus session (as if started at the 4 s mark)")?;
    let recs = p.records()?;
    ensure(recs.len() == 1, format!("{} records", recs.len()))?;
    let c1 = num(&recs[0], "completed_at") - w0;
    near(c1, 2_000, 40, "completion time of the first record (start + 2 s)")?;
    p.cmd("tickstorm 3000")?;
    ensure(p.records()?.len() == 1, "still 1 record after 3000 ticks")?;
    let since = p.mark();
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 4_000)?;
    let recs = p.records()?;
    ensure(recs.len() == 2, format!("{} records after the second focus session", recs.len()))?;
    let c2 = recs.iter().map(|r| num(r, "completed_at")).max().unwrap() - w0;
    near(c2, 6_000, 40, "second completion time (focus 2 + break 2 + focus 2 s)")?;
    let sounds = p.log.iter().filter(|l| l.starts_with("event sound")).count();
    ensure(sounds == 3, format!("{} sound events (must be one each for focus, break, focus)", sounds))?;
    p.quit()?;
    Ok(format!(
        "handled in one go after a 5.3 s stall: new focus session has {} ms left (expected {}), completions at +{} / +{} ms (expected 2000 / 6000), no duplicate after 3000 ticks, 3 sounds",
        num(&s, "remaining_ms"),
        expect,
        c1,
        c2
    ))
}
