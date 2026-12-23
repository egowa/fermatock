//! Load generator and checks for the forced-termination test.
//!
//! `stress` runs very short sessions (20 ms by default) back to back with auto-start and saves all the time.
//! Something outside kills the process at an arbitrary moment (TerminateProcess), then `verify` checks the file.
//! The long break interval is set so high that the cycle counter never returns to 0, so if the completion
//! transaction is atomic, "counter = number of records" holds no matter when the process is killed.

use crate::run::out;
use crate::Args;
use std::path::Path;
use std::time::Duration;
use takt_core::{Action, Settings, Status};
use takt_platform::SystemClock;
use takt_service::{Options, Service};

pub const STRESS_INTERVAL: u32 = 1_000_000_000;

pub fn main(a: &Args) -> Result<i32, String> {
    let db = a.db()?;
    let session_ms: i64 = a.num("--session-ms")?.unwrap_or(20);
    let mut svc = Service::open(&db, SystemClock, Options { checkpoint_every_ms: Some(3), backup: None }).map_err(|e| e.to_string())?;
    svc.set_settings_unchecked(Settings {
        focus_ms: session_ms,
        short_break_ms: session_ms,
        long_break_ms: session_ms,
        long_break_interval: STRESS_INTERVAL,
        auto_start_breaks: true,
        auto_start_focus: true,
    })
    .map_err(|e| e.to_string())?;
    let st = svc.snapshot().status;
    let a = if st == Status::Paused { Action::Resume } else { Action::Start };
    svc.dispatch(a).map_err(|e| e.to_string())?;
    out(&format!("stress-ready pid={}", std::process::id()));
    loop {
        std::thread::sleep(Duration::from_millis(1));
        svc.tick();
    }
}

/// A summary of the checks (a string), or the reason for the failure.
pub fn verify(db: &Path) -> Result<String, String> {
    let (store, rep) = takt_store::Store::open(db).map_err(|e| format!("failed to open: {}", e))?;
    if let Some(q) = rep.quarantined {
        return Err(format!("quarantined as damaged: {} ({:?})", q.display(), rep.quarantine_reason));
    }
    let ic = store.integrity_check().map_err(|e| e.to_string())?;
    if ic != "ok" {
        return Err(format!("integrity_check: {}", ic));
    }
    let c = store.conn();
    let q = |sql: &str| -> Result<i64, String> { c.query_row(sql, [], |r| r.get(0)).map_err(|e| e.to_string()) };
    let records = q("SELECT COUNT(*) FROM focus_records")?;
    let distinct = q("SELECT COUNT(DISTINCT session_id) FROM focus_records")?;
    let cycle = q("SELECT COALESCE((SELECT cycle_count FROM timer_state WHERE id = 1), 0)")?;
    let bad_remaining = q("SELECT COUNT(*) FROM timer_state WHERE remaining_ms > target_ms OR remaining_ms < 0")?;
    if records != distinct {
        return Err(format!("duplicate records for one session: {} records / {} sessions", records, distinct));
    }
    if records != cycle {
        return Err(format!("counter {} != records {} (the completion transaction was split)", cycle, records));
    }
    if bad_remaining != 0 {
        return Err("remaining time is out of range".into());
    }
    let status: String = c.query_row("SELECT status FROM timer_state WHERE id = 1", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    Ok(format!("integrity=ok records={} cycle={} saved_status={}", records, cycle, status))
}

pub fn verify_cmd(a: &Args) -> Result<i32, String> {
    match verify(&a.db()?) {
        Ok(s) => {
            out(&format!("verify ok {}", s));
            Ok(0)
        }
        Err(e) => {
            out(&format!("verify fail {}", e));
            Ok(1)
        }
    }
}

/// Kills the process `rounds` times. Returns (total number of records, last summary).
pub fn kill_rounds(exe: &Path, db: &Path, rounds: u32, seed: u64) -> Result<(i64, String), String> {
    use std::io::BufRead;
    let mut rng = seed.max(1);
    let mut last = String::new();
    for round in 0..rounds {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let delay = 40 + rng % 360; // 40 to 400 ms
        let mut child = std::process::Command::new(exe)
            .args(["stress", "--db"])
            .arg(db)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        // Time the delay from the ready signal, so that the kill lands during writes and not while the file is being opened.
        let stdout = child.stdout.take().unwrap();
        let mut line = String::new();
        let _ = std::io::BufReader::new(stdout).read_line(&mut line);
        if !line.starts_with("stress-ready") {
            let _ = child.kill();
            return Err(format!("round {}: the load process did not start: {:?}", round + 1, line));
        }
        std::thread::sleep(Duration::from_millis(delay));
        child.kill().map_err(|e| e.to_string())?; // TerminateProcess
        let _ = child.wait();
        last = verify(db).map_err(|e| format!("round {} (killed after {} ms): {}", round + 1, delay, e))?;
    }
    let records = last.split_whitespace().find_map(|kv| kv.strip_prefix("records=")).and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok((records, last))
}
