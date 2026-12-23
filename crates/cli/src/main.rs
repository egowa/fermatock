//! takt-cli: a command-line runner for development. It drives the timer without the interface.
//!
//! ```text
//! takt-cli run    --db <file> [--focus-sec N] [--short-sec N] [--long-sec N] [--interval N]
//!                 [--auto-break on|off] [--auto-focus on|off] [--checkpoint-ms N] [--backup-dir <folder>]
//!                 [--no-watch] [--quiet]
//! takt-cli status --db <file>
//! takt-cli stress --db <file> [--session-ms N]          (for the kill test: completes sessions without a pause)
//! takt-cli verify --db <file>                           (checks the database file after a kill)
//! takt-cli check  [--only <name>] [--out <file.md>] [--keep] [--kill-rounds N]
//! takt-cli sounds --out <folder> [--volume 0-100] [--play]  (writes the notification sounds and button clicks as WAV
//!                                                            files, using the same synthesis code as the app)
//! ```
//!
//! `run` reads one command per line from standard input (`help` lists them). Output is one item per line in a
//! machine-readable `name key=value ...` form. `check` starts itself as a child process and checks the timer
//! rules end to end; `--only` takes the start of a check's name, such as `kill` or `sleep`.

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
            Some(v) => v.parse().map(Some).map_err(|_| format!("{} is not a number: {}", name, v)),
        }
    }
    fn onoff(&self, name: &str) -> Result<Option<bool>, String> {
        match self.value(name).as_deref() {
            None => Ok(None),
            Some("on") | Some("true") | Some("1") => Ok(Some(true)),
            Some("off") | Some("false") | Some("0") => Ok(Some(false)),
            Some(v) => Err(format!("{} must be on or off: {}", name, v)),
        }
    }
    fn db(&self) -> Result<PathBuf, String> {
        self.value("--db")
            .map(PathBuf::from)
            .ok_or_else(|| "--db <file> is required (name the file yourself so that it never mixes with the app's real data)".to_string())
    }
}

fn usage() -> &'static str {
    "usage: takt-cli <run|status|stress|verify|check|sounds> [options]   (details at the top of src/main.rs)"
}

/// Writes every notification sound (each voice, after a focus session and after a break) as a WAV file,
/// for listening to them and choosing the defaults.
fn sounds(args: &Args) -> Result<i32, String> {
    use takt_core::SoundCue;
    use takt_platform::sound::{synth, wav, Voice};
    let out = PathBuf::from(args.value("--out").ok_or("--out <folder> is required")?);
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
    // Button click sounds: Start and Reset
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
            eprintln!("error: {}", e);
            std::process::exit(2);
        }
    }
}
