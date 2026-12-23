//! Forced-termination test: while writes are piling up, kill the process at an arbitrary moment with
//! TerminateProcess and check the database file every time (integrity_check, no duplicate session,
//! counter = number of records). The number of rounds comes from `TAKT_KILL_ROUNDS` (60 by default).

use std::path::PathBuf;

#[test]
fn kill_during_writes_never_corrupts_or_duplicates() {
    let rounds: u32 = std::env::var("TAKT_KILL_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_takt-cli"));
    let dir = std::env::temp_dir().join(format!("takt-kill-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("takt.db");
    let mut rng = 0x00C0_FFEE_u64;
    let mut done = 0u32;
    let started = std::time::Instant::now();
    let mut last = String::new();
    while done < rounds {
        // One round of the same procedure as takt-cli's kill_rounds (split up so that progress is visible).
        let out = std::process::Command::new(&exe).args(["verify", "--db"]).arg(&db).output().unwrap();
        if done > 0 {
            let s = String::from_utf8_lossy(&out.stdout);
            assert!(s.starts_with("verify ok"), "check failed after round {}: {}", done, s);
            last = s.trim().to_string();
        }
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let delay = 40 + rng % 360;
        let mut child = std::process::Command::new(&exe)
            .args(["stress", "--db"])
            .arg(&db)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        assert!(line.starts_with("stress-ready"), "{:?}", line);
        std::thread::sleep(std::time::Duration::from_millis(delay));
        child.kill().unwrap();
        child.wait().unwrap();
        done += 1;
    }
    let out = std::process::Command::new(&exe).args(["verify", "--db"]).arg(&db).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(s.starts_with("verify ok"), "last check failed: {}", s);
    eprintln!("killed {} times, {:.1} s, last check: {} (previous {})", rounds, started.elapsed().as_secs_f64(), s, last);
    let records: i64 = s.split_whitespace().find_map(|kv| kv.strip_prefix("records=")).and_then(|v| v.parse().ok()).unwrap();
    assert!(records > rounds as i64, "the test means something only if enough sessions completed: {}", records);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_command_completes_a_short_session_from_stdin() {
    use std::io::Write;
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_takt-cli"));
    let dir = std::env::temp_dir().join(format!("takt-cli-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = std::process::Command::new(&exe)
        .args(["run", "--no-watch", "--focus-sec", "0.5", "--db"])
        .arg(dir.join("takt.db"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The process keeps running after input ends, until the running session is over.
    writeln!(child.stdin.take().unwrap(), "start").unwrap();
    let out = child.wait_with_output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("event completed finished=focus next=short_break auto=false"), "{}", s);
    assert!(s.contains("event sound cue=focus_done"), "{}", s);
    assert!(s.trim_end().ends_with("bye"), "{}", s);
    let _ = std::fs::remove_dir_all(&dir);
}
