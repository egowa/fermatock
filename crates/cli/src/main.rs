//! takt-cli: 화면 없이 타이머를 돌려 보는 개발용 실행기(03 문서 3-6).
//!
//! ```text
//! takt-cli run    --db <파일> [--focus-sec N] [--short-sec N] [--long-sec N] [--interval N]
//!                 [--auto-break on|off] [--auto-focus on|off] [--checkpoint-ms N] [--backup-dir <폴더>]
//!                 [--no-watch] [--quiet]
//! takt-cli status --db <파일>
//! takt-cli stress --db <파일> [--session-ms N]          (강제 종료 시험용: 쉬지 않고 완료를 반복)
//! takt-cli verify --db <파일>                           (강제 종료 뒤 저장 파일 점검)
//! takt-cli check  [--only kill] [--out <파일.md>] [--keep] [--kill-rounds N]
//! takt-cli sounds --out <폴더> [--volume 0~100] [--play]  (알림음 후보와 단추 클릭음을 WAV로 쓴다. 앱과 같은 합성 코드)
//! ```
//!
//! `run`은 표준 입력에서 명령을 한 줄씩 받는다(`help`로 목록). 출력은 한 줄에 하나씩, 기계가 읽기 쉬운
//! `이름 키=값 ...` 꼴이다. `check`는 자기 자신을 자식 프로세스로 띄워 수용 기준을 확인한다.

mod checks;
mod run;
mod stress;

use std::path::PathBuf;

pub(crate) struct Args(Vec<String>);

impl Args {
    fn value(&self, name: &str) -> Option<String> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).cloned()
    }
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }
    fn num<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(v) => v.parse().map(Some).map_err(|_| format!("{} 값이 숫자가 아닙니다: {}", name, v)),
        }
    }
    fn onoff(&self, name: &str) -> Result<Option<bool>, String> {
        match self.value(name).as_deref() {
            None => Ok(None),
            Some("on") | Some("true") | Some("1") => Ok(Some(true)),
            Some("off") | Some("false") | Some("0") => Ok(Some(false)),
            Some(v) => Err(format!("{} 값은 on/off: {}", name, v)),
        }
    }
    fn db(&self) -> Result<PathBuf, String> {
        self.value("--db")
            .map(PathBuf::from)
            .ok_or_else(|| "--db <파일>이 필요합니다(실제 앱 데이터와 섞이지 않도록 직접 지정)".to_string())
    }
}

fn usage() -> &'static str {
    "사용법: takt-cli <run|status|stress|verify|check|sounds> [옵션]   (자세한 것은 src/main.rs 머리말)"
}

/// 알림음 후보(음색 × 집중 완료·휴식 완료)를 WAV 파일로 쓴다. 들어 보고 기본값을 고르는 데 쓴다.
fn sounds(args: &Args) -> Result<i32, String> {
    use takt_core::SoundCue;
    use takt_platform::sound::{synth, wav, Voice};
    let out = PathBuf::from(args.value("--out").ok_or("--out <폴더>가 필요합니다")?);
    let volume: u32 = args.num("--volume")?.unwrap_or(100);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for v in Voice::ALL {
        for (cue, name) in [(SoundCue::FocusDone, "focus"), (SoundCue::BreakDone, "break")] {
            let samples = synth(v, cue);
            let path = out.join(format!("{}-{}.wav", v.id(), name));
            std::fs::write(&path, wav(&samples, volume)).map_err(|e| e.to_string())?;
            println!("sound voice={} cue={} secs={:.2} file={}", v.id(), name, samples.len() as f32 / 44_100.0, path.display());
            if args.has("--play") {
                takt_platform::sound::play(v, cue, volume);
                std::thread::sleep(std::time::Duration::from_millis((samples.len() as u64 * 1000) / 44_100 + 300));
            }
        }
    }
    // 단추 클릭음: 시작·초기화
    use takt_platform::sound::{click_synth, ClickKey};
    for (key, name) in [(ClickKey::Start, "start"), (ClickKey::Reset, "reset")] {
        let samples = click_synth(key);
        let path = out.join(format!("click-{}.wav", name));
        std::fs::write(&path, wav(&samples, volume)).map_err(|e| e.to_string())?;
        println!("click key={} secs={:.3} file={}", name, samples.len() as f32 / 44_100.0, path.display());
    }
    Ok(0)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = raw.first().cloned() else {
        eprintln!("{}", usage());
        std::process::exit(2);
    };
    let args = Args(raw[1..].to_vec());
    let result = match cmd.as_str() {
        "run" => run::main(&args),
        "status" => run::status(&args),
        "stress" => stress::main(&args),
        "verify" => stress::verify_cmd(&args),
        "check" => checks::main(&args),
        "sounds" => sounds(&args),
        _ => Err(usage().to_string()),
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("오류: {}", e);
            std::process::exit(2);
        }
    }
}
