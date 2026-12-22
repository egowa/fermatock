//! 강제 종료 시험용 부하와 점검(3-4 "프로세스를 죽이는 시험").
//!
//! `stress`는 아주 짧은 세션(기본 20 ms)을 자동 시작으로 쉬지 않고 이어 가며 매 순간 저장한다.
//! 바깥에서 아무 때나 프로세스를 강제 종료(TerminateProcess)한 뒤 `verify`로 파일을 점검한다.
//! 긴 휴식 간격을 아주 크게 둬서 순환 카운터가 0으로 돌아가지 않게 했으므로, 완료 트랜잭션이
//! 원자적이면 언제 죽여도 "카운터 = 기록 수"가 성립한다.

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

/// 점검 결과 요약(문자열) 또는 실패 이유.
pub fn verify(db: &Path) -> Result<String, String> {
    let (store, rep) = takt_store::Store::open(db).map_err(|e| format!("열기 실패: {}", e))?;
    if let Some(q) = rep.quarantined {
        return Err(format!("손상으로 격리됨: {} ({:?})", q.display(), rep.quarantine_reason));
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
        return Err(format!("같은 세션 기록 중복: 기록 {} / 세션 {}", records, distinct));
    }
    if records != cycle {
        return Err(format!("카운터 {} ≠ 기록 {} (완료 트랜잭션이 쪼개짐)", cycle, records));
    }
    if bad_remaining != 0 {
        return Err("남은 시간이 범위를 벗어남".into());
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

/// 강제 종료를 `rounds`번 반복한다. (총 완료 기록 수, 마지막 요약)
pub fn kill_rounds(exe: &Path, db: &Path, rounds: u32, seed: u64) -> Result<(i64, String), String> {
    use std::io::BufRead;
    let mut rng = seed.max(1);
    let mut last = String::new();
    for round in 0..rounds {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let delay = 40 + rng % 360; // 40~400 ms
        let mut child = std::process::Command::new(exe)
            .args(["stress", "--db"])
            .arg(db)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        // 준비 신호를 받은 뒤부터 시간을 잰다(파일 열기 도중이 아니라 쓰기 도중에 죽이려고).
        let stdout = child.stdout.take().unwrap();
        let mut line = String::new();
        let _ = std::io::BufReader::new(stdout).read_line(&mut line);
        if !line.starts_with("stress-ready") {
            let _ = child.kill();
            return Err(format!("{}회차: 부하 프로세스가 시작하지 못함: {:?}", round + 1, line));
        }
        std::thread::sleep(Duration::from_millis(delay));
        child.kill().map_err(|e| e.to_string())?; // TerminateProcess
        let _ = child.wait();
        last = verify(db).map_err(|e| format!("{}회차(죽이기 {} ms 뒤): {}", round + 1, delay, e))?;
    }
    let records = last.split_whitespace().find_map(|kv| kv.strip_prefix("records=")).and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok((records, last))
}
