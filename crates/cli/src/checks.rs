//! `check`: 타이머 규칙을 화면 없이 초 단위 짧은 세션으로 확인한다(3-6).
//!
//! 자기 자신(`takt-cli run`)을 자식 프로세스로 띄워 표준 입력으로 명령을 보내고, 출력 줄을 읽어 판정한다.
//! 실제 시계·실제 SQLite 파일·실제 프로세스 종료를 쓴다. 절전·Windows 종료 통지는 실제와 같은 창 메시지
//! 경로로 자식의 숨은 통지 창에 보낸다(PC를 실제로 절전시키지 않는다).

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
            .map_err(|e| format!("{}: 실행 실패 {}", name, e))?;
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

    /// `since` 이후의 줄 가운데 처음으로 조건에 맞는 줄.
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
                    return Err(format!("{}: {} ms 안에 기다리던 줄이 오지 않음. 마지막 출력: {:?}", self.name, timeout_ms, tail));
                }
            }
        }
    }

    /// 명령을 보내고 `ok`/`err`/`confirm-needed`/`bye`까지의 줄을 모은다.
    fn cmd(&mut self, c: &str) -> Result<Vec<String>, String> {
        let since = self.mark();
        let w = self.stdin.as_mut().ok_or("입력이 닫힘")?;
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
        let l = lines.iter().rev().find(|l| l.starts_with("state ")).ok_or("state 줄 없음")?;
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
        Err(format!("{}: {} ms 안에 끝나지 않음", self.name, ms))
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
    ensure((got - want).abs() <= tol, format!("{}: {} (기대 {} ± {})", what, got, want, tol))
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
    ("pause-resume", "여러 번 일시정지·재개: 일시정지 동안 시간이 줄지 않음", pause_resume),
    ("reset", "미완료 집중을 초기화: 진행 기록 없음", reset_unfinished),
    ("long-break", "집중 4회 완료: 긴 휴식 준비, 자동 시작 OFF면 진행 아님", long_break_after_four),
    ("auto-start", "자동 시작 설정 각각: 해당 휴식·집중에만 적용", auto_start_each),
    ("quit", "진행 중 명시적 종료 후 재실행: 남은 시간을 유지한 일시정지 세션", quit_and_restart),
    ("kill", "강제 종료 후 재실행: Paused 복원, 다운타임 불인정, 잃는 양 ≤ checkpoint 주기", kill_and_restart),
    ("kill-during-writes", "쓰기 도중 강제 종료 반복: 파일 정상, 완료 중복 없음, 카운터 = 기록 수", kill_during_writes),
    ("sleep", "절전 통지(가상, 창 메시지 경로): 즉시 일시정지·저장, 복귀 후에도 일시정지, 절전 시간 불인정", sleep_notification),
    ("shutdown", "Windows 종료 통지(가상, 창 메시지 경로): 종료 질문엔 계속, 종료 확정 때 정확한 남은 시간으로 저장", shutdown_notification),
    ("stall", "UI 지연(루프 정지) 중 완료: 오차 누적 없음, 중복 기록 없음", stalled_loop),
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
    out(&format!("check done: {} 항목, 실패 {}, {:.1} s", rows.len(), failed, total));
    if let Some(path) = a.value("--out") {
        let mut md = String::new();
        md.push_str(&format!(
            "<!-- takt-cli check 결과. 만든 때(UTC ms): {} / 걸린 시간 {:.1} s -->\n",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            total
        ));
        md.push_str("| 점검 | 결과 | 시나리오 | 확인한 값 | 시간 |\n|---|---|---|---|---:|\n");
        for r in &rows {
            md.push_str(r);
            md.push('\n');
        }
        std::fs::write(&path, md).map_err(|e| e.to_string())?;
    }
    if !a.has("--keep") {
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        out(&format!("작업 폴더: {}", dir.display()));
    }
    Ok(if failed == 0 { 0 } else { 1 })
}

// ---------------- 시나리오 ----------------

fn pause_resume(c: &Ctx) -> Result<String, String> {
    let db = c.db("pause-resume");
    let mut p = Proc::spawn(&c.exe, "pause-resume", &db, &["--focus-sec", "3"])?;
    p.cmd("start")?;
    sleep(500);
    p.cmd("pause")?;
    let r1 = num(&p.state()?, "remaining_ms");
    sleep(1_000);
    let r2 = num(&p.state()?, "remaining_ms");
    ensure(r1 == r2, format!("첫 일시정지 동안 줄었음 {} → {}", r1, r2))?;
    p.cmd("resume")?;
    sleep(500);
    p.cmd("pause")?;
    let r3 = num(&p.state()?, "remaining_ms");
    sleep(1_000);
    let r4 = num(&p.state()?, "remaining_ms");
    ensure(r3 == r4, format!("두 번째 일시정지 동안 줄었음 {} → {}", r3, r4))?;
    let since = p.mark();
    let t = Instant::now();
    p.cmd("resume")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 5_000)?;
    let tail = t.elapsed().as_millis() as i64;
    near(tail, r4, 250, "재개 후 완료까지 걸린 시간(남은 시간과 같아야)")?;
    let recs = p.records()?;
    ensure(recs.len() == 1, format!("기록 수 {}", recs.len()))?;
    ensure(num(&recs[0], "duration_ms") == 3_000, "기록 길이는 세션 길이 3000 ms")?;
    p.quit()?;
    Ok(format!(
        "일시정지 1초 두 번 동안 남은 시간 {}→{}, {}→{} ms(변화 0). 재개 후 {} ms 만에 완료(남은 {} ms). 기록 1건 3000 ms",
        r1, r2, r3, r4, tail, r4
    ))
}

fn reset_unfinished(c: &Ctx) -> Result<String, String> {
    let db = c.db("reset");
    let mut p = Proc::spawn(&c.exe, "reset", &db, &["--focus-sec", "3"])?;
    p.cmd("start")?;
    sleep(1_000);
    let first = p.cmd("reset")?;
    ensure(first.iter().any(|l| l.starts_with("confirm-needed")), "진행 중 집중 초기화는 확인을 물어야 함(P-03)")?;
    ensure(p.state()?.get("status").map(String::as_str) == Some("running"), "확인 전에는 계속 진행")?;
    p.cmd("reset -y")?;
    let s = p.state()?;
    ensure(s["status"] == "ready" && num(&s, "remaining_ms") == 3_000, format!("초기화 뒤 상태 {:?}", s))?;
    sleep(3_000); // 원래 끝났을 시각을 넘긴다
    let s = p.state()?;
    ensure(s["status"] == "ready", "초기화한 세션이 혼자 끝나면 안 됨")?;
    let n = p.records()?.len();
    ensure(n == 0, format!("기록 {}건", n))?;
    p.quit()?;
    let (store, _) = takt_store::Store::open(&db).map_err(|e| e.to_string())?;
    ensure(store.record_count().map_err(|e| e.to_string())? == 0, "파일에도 기록 없음")?;
    Ok("1초 진행 후 reset → 확인 질문(confirm-needed), reset -y → Ready 3000 ms. 3초 더 기다려도 기록 0건(파일도 0건)".into())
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
            ensure(s["mode"] == "short_break" && s["status"] == "ready", format!("{}회째 뒤 {:?}", i + 1, s))?;
            let since = p.mark();
            p.cmd("start")?;
            p.wait_for(since, |l| l.starts_with("event completed finished=short_break"), 4_000)?;
        }
    }
    sleep(1_500);
    let s = p.state()?;
    ensure(s["mode"] == "long_break", format!("4회 뒤 모드 {}", s["mode"]))?;
    ensure(s["status"] == "ready", format!("자동 시작 OFF인데 상태 {}", s["status"]))?;
    ensure(cycles == vec![1, 2, 3, 4], format!("카운터 {:?}", cycles))?;
    // 긴 휴식을 마치면 순환이 0으로(C3-a)
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=long_break"), 4_000)?;
    let after = p.state()?;
    ensure(num(&after, "cycle") == 0 && after["mode"] == "focus" && after["status"] == "ready", format!("긴 휴식 뒤 {:?}", after))?;
    p.quit()?;
    Ok(format!("카운터 {:?}, 4회째 뒤 long_break·ready(1.5초 뒤에도 ready). 긴 휴식 완료 뒤 focus·ready·카운터 0", cycles))
}

fn auto_start_each(c: &Ctx) -> Result<String, String> {
    // (가) 휴식만 자동
    let db = c.db("auto-start-breaks");
    let mut p = Proc::spawn(&c.exe, "auto-start-breaks", &db, &["--focus-sec", "1", "--short-sec", "1", "--auto-break", "on", "--auto-focus", "off"])?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus next=short_break auto=true"), 4_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "short_break" && s["status"] == "running", format!("휴식 자동 시작 안 됨 {:?}", s))?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=false"), 4_000)?;
    sleep(800);
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "ready", format!("집중이 자동 시작되면 안 됨 {:?}", s))?;
    p.quit()?;
    // (나) 집중만 자동
    let db = c.db("auto-start-focus");
    let mut p = Proc::spawn(&c.exe, "auto-start-focus", &db, &["--focus-sec", "1", "--short-sec", "1", "--auto-break", "off", "--auto-focus", "on"])?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus next=short_break auto=false"), 4_000)?;
    sleep(800);
    let s = p.state()?;
    ensure(s["mode"] == "short_break" && s["status"] == "ready", format!("휴식이 자동 시작되면 안 됨 {:?}", s))?;
    let since = p.mark();
    p.cmd("start")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=true"), 4_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "running", format!("집중 자동 시작 안 됨 {:?}", s))?;
    p.quit()?;
    Ok("휴식만 ON: 집중 완료 → 휴식 running, 휴식 완료 → 집중 ready(0.8초 뒤에도). 집중만 ON: 집중 완료 → 휴식 ready(0.8초 뒤에도), 휴식 완료 → 집중 running".into())
}

fn quit_and_restart(c: &Ctx) -> Result<String, String> {
    let db = c.db("quit");
    let mut p = Proc::spawn(&c.exe, "quit", &db, &["--focus-sec", "6"])?;
    p.cmd("start")?;
    sleep(1_500);
    let lines = p.cmd("quit")?;
    let at_quit = lines.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("종료 때 state 없음")?;
    ensure(at_quit["status"] == "paused", "종료하면서 일시정지로 저장")?;
    let rem_quit = num(&at_quit, "remaining_ms");
    p.wait_exit(5_000)?;
    sleep(2_000); // 꺼져 있는 시간
    let mut p = Proc::spawn(&c.exe, "quit-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=false"), "정상 종료였으므로 비정상 복원 표시 없음")?;
    let s = p.state()?;
    ensure(s["status"] == "paused", format!("재실행 상태 {}", s["status"]))?;
    let rem = num(&s, "remaining_ms");
    ensure(rem == rem_quit, format!("남은 시간 {} ≠ 종료 때 {}", rem, rem_quit))?;
    near(rem, 4_500, 300, "1.5초 진행 뒤 남은 시간")?;
    sleep(1_000);
    ensure(num(&p.state()?, "remaining_ms") == rem, "재실행 뒤에도 일시정지 동안 줄지 않음")?;
    let since = p.mark();
    p.cmd("resume")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 8_000)?;
    ensure(p.records()?.len() == 1, "이어서 완료하면 기록 1건")?;
    p.quit()?;
    Ok(format!(
        "1.5초 진행 후 quit → paused {} ms 저장. 2초 꺼져 있다가 재실행 → paused {} ms(같음), 재개해 완료 → 기록 1건",
        rem_quit, rem
    ))
}

fn kill_and_restart(c: &Ctx) -> Result<String, String> {
    let db = c.db("kill");
    let mut p = Proc::spawn(&c.exe, "kill", &db, &["--focus-sec", "20", "--checkpoint-ms", "1000"])?;
    let st = p.cmd("start")?;
    let start = st.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("start state 없음")?;
    sleep(3_400);
    let now_mono = num(&p.state()?, "mono");
    let ran = now_mono - num(&start, "mono");
    p.kill(); // TerminateProcess: 저장할 틈이 없다
    let actual_left = 20_000 - ran;
    sleep(1_500); // 다운타임
    let mut p = Proc::spawn(&c.exe, "kill-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=true"), format!("비정상 종료 복원 표시 없음: {}", open))?;
    let s = p.state()?;
    ensure(s["status"] == "paused", format!("복원 상태 {}", s["status"]))?;
    let rem = num(&s, "remaining_ms");
    let lost = rem - actual_left;
    ensure(lost >= -60, format!("실제보다 적게 남음(다운타임을 인정한 셈): 남은 {} / 실제 {}", rem, actual_left))?;
    ensure(lost <= 1_000 + 150, format!("checkpoint 주기보다 많이 잃음: {} ms", lost))?;
    ensure(p.records()?.is_empty(), "기록 없음")?;
    p.quit()?;
    Ok(format!(
        "{} ms 진행 중 강제 종료, 1.5초 뒤 재실행 → paused {} ms(실제 남은 {} ms, 잃은 진행분 {} ms ≤ checkpoint 1000 ms), 다운타임 불인정, 기록 0",
        ran, rem, actual_left, lost
    ))
}

fn kill_during_writes(c: &Ctx) -> Result<String, String> {
    let db = c.db("kill-during-writes");
    let (records, last) = stress::kill_rounds(&c.exe, &db, c.kill_rounds, 0x5EED_1234)?;
    ensure(records > 0, "완료가 한 번도 일어나지 않음")?;
    Ok(format!("{}회 강제 종료(40~400 ms 무작위), 매회 점검 통과. 마지막: {}", c.kill_rounds, last))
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
    ensure(s1["status"] == "paused", "절전 통지 즉시 일시정지")?;
    let (store, _) = takt_store::Store::open(&db).map_err(|e| e.to_string())?;
    let saved = store.load_timer().map_err(|e| e.to_string())?.ok_or("저장 없음")?;
    drop(store);
    ensure(
        saved.status == takt_core::Status::Paused && saved.remaining_ms == num(&s1, "remaining_ms"),
        "통지 처리 중에 파일에 일시정지로 저장",
    )?;
    sleep(2_000); // 절전 중이라고 본다
    let since = p.mark();
    takt_platform::send_to_watcher(p.pid(), msg::WM_POWERBROADCAST, msg::PBT_APMRESUMEAUTOMATIC)?;
    p.wait_for(since, |l| l == "notice resume", 3_000)?;
    sleep(500);
    let s2 = p.state()?;
    ensure(s2["status"] == "paused", "복귀 후 자동 재개 없음(D-04)")?;
    ensure(num(&s2, "remaining_ms") == num(&s1, "remaining_ms"), "절전 동안 줄지 않음")?;
    p.quit()?;
    Ok(format!(
        "PBT_APMSUSPEND → 즉시 paused {} ms(파일에도 저장), 2초 뒤 PBT_APMRESUMEAUTOMATIC → 여전히 paused {} ms",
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
    ensure(r == 1, "종료 질문에 막지 않음(TRUE)")?;
    p.wait_for(since, |l| l == "notice query_end_session", 3_000)?;
    ensure(p.state()?["status"] == "running", "종료 질문만으로는 일시정지하지 않음(취소될 수 있음)")?;
    sleep(300);
    let since = p.mark();
    takt_platform::send_to_watcher(p.pid(), msg::WM_ENDSESSION, 1)?;
    let at = p.wait_for(since, |l| l.starts_with("state "), 3_000)?;
    let s = kv(&at);
    ensure(s["status"] == "paused", "종료 확정 때 일시정지로 저장")?;
    p.wait_for(since, |l| l == "bye", 3_000)?;
    p.wait_exit(5_000)?;
    let mut p = Proc::spawn(&c.exe, "shutdown-2", &db, &[])?;
    let open = p.log.iter().find(|l| l.starts_with("open ")).cloned().unwrap_or_default();
    ensure(open.contains("recovered=false"), "통지를 받아 저장했으므로 비정상 복원 아님")?;
    let s2 = p.state()?;
    ensure(num(&s2, "remaining_ms") == num(&s, "remaining_ms"), "재실행 남은 시간 = 종료 때 값(checkpoint 30초와 무관하게 정확)")?;
    near(num(&s2, "remaining_ms"), 18_500, 400, "1.5초 진행 뒤 남은 시간")?;
    p.quit()?;
    Ok(format!(
        "WM_QUERYENDSESSION → TRUE, 계속 running. WM_ENDSESSION(TRUE) → paused {} ms 저장 후 종료, 재실행 {} ms(정확)",
        num(&s, "remaining_ms"),
        num(&s2, "remaining_ms")
    ))
}

fn stalled_loop(c: &Ctx) -> Result<String, String> {
    let db = c.db("stall");
    let mut p = Proc::spawn(&c.exe, "stall", &db, &["--focus-sec", "2", "--short-sec", "2", "--auto-break", "on", "--auto-focus", "on"])?;
    let st = p.cmd("start")?;
    let start = st.iter().rev().find(|l| l.starts_with("state ")).map(|l| kv(l)).ok_or("start state 없음")?;
    let (m0, w0) = (num(&start, "mono"), num(&start, "wall"));
    // 5.3초 동안 루프를 멈춘다(화면 지연·백그라운드 흉내). 그동안 집중(2초)과 휴식(2초)이 끝나야 한다.
    let since = p.mark();
    p.cmd("stall 5300")?;
    p.wait_for(since, |l| l.starts_with("event completed finished=short_break next=focus auto=true"), 3_000)?;
    let s = p.state()?;
    ensure(s["mode"] == "focus" && s["status"] == "running", format!("자동으로 이어진 집중 {:?}", s))?;
    let expect = 2_000 - ((num(&s, "mono") - m0) - 4_000);
    near(num(&s, "remaining_ms"), expect, 30, "새 집중의 남은 시간(4초 시점에 시작한 것으로)")?;
    let recs = p.records()?;
    ensure(recs.len() == 1, format!("기록 {}건", recs.len()))?;
    let c1 = num(&recs[0], "completed_at") - w0;
    near(c1, 2_000, 40, "첫 기록 완료 시각(시작 + 2초)")?;
    p.cmd("tickstorm 3000")?;
    ensure(p.records()?.len() == 1, "tick 3000번에도 기록 1건")?;
    let since = p.mark();
    p.wait_for(since, |l| l.starts_with("event completed finished=focus"), 4_000)?;
    let recs = p.records()?;
    ensure(recs.len() == 2, format!("두 번째 집중 뒤 기록 {}건", recs.len()))?;
    let c2 = recs.iter().map(|r| num(r, "completed_at")).max().unwrap() - w0;
    near(c2, 6_000, 40, "두 번째 완료 시각(집중 2 + 휴식 2 + 집중 2초)")?;
    let sounds = p.log.iter().filter(|l| l.starts_with("event sound")).count();
    ensure(sounds == 3, format!("알림음 사건 {}번(집중·휴식·집중 각 1번이어야)", sounds))?;
    p.quit()?;
    Ok(format!(
        "5.3초 정지 뒤 한 번에 처리: 새 집중 남은 {} ms(기대 {}), 완료 시각 +{} / +{} ms(기대 2000 / 6000), tick 3000번에도 중복 0, 알림음 3번",
        num(&s, "remaining_ms"),
        expect,
        c1,
        c2
    ))
}
