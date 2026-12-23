//! Command palette: one line of text → [`Command`]. The controller runs it through the same [`crate::Cmd`] and `Action` as the GUI.
//!
//! - The leading ':' is optional. Typing just enough to tell a command from the others is fine (`:q`, `:t 5`).
//! - A command typed while the Korean IME is on is read as the Latin keys in the same positions (the same rule as P-08).
//!   Full-width characters and the full-width space are read too. The title after `:add` is left as it is.

use crate::keymap::jamo_to_latin;
use takt_core::lang::{msg, pick, Msg};
use takt_core::tr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Length (minutes) of the next focus session only (or of the one that is ready now).
    Timer(i64),
    Add(String),
    Start,
    /// Pause. Nothing is discarded (the meaning is kept apart from `:reset`, see docs/behavior.md).
    Stop,
    Reset,
    Settings,
    Quit,
}

/// One row of the palette list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    /// What to type after the name ("min", "title").
    pub arg: Option<Msg>,
    pub help: Msg,
}

impl Spec {
    /// How it appears in the list: ":timer min".
    pub fn usage(&self) -> String {
        match self.arg {
            Some(a) => format!(":{} {}", self.name, a.get()),
            None => format!(":{}", self.name),
        }
    }
}

pub const COMMANDS: &[Spec] = &[
    Spec { name: "timer", arg: Some(msg("분", "min")), help: msg("다음 집중만 이 길이로 (1~180)", "Next focus only (1–180)") },
    Spec { name: "add", arg: Some(msg("제목", "title")), help: msg("할 일 추가", "Add a task") },
    Spec { name: "start", arg: None, help: msg("시작 · 재개", "Start or resume") },
    Spec { name: "stop", arg: None, help: msg("일시정지 (남은 시간 유지)", "Pause (keeps the time left)") },
    Spec { name: "reset", arg: None, help: msg("초기화 (집중 중이면 확인)", "Reset (asks first during a focus)") },
    Spec { name: "settings", arg: None, help: msg("설정 화면", "Open settings") },
    Spec { name: "quit", arg: None, help: msg("앱 종료 (일시정지로 저장)", "Quit (saves your session)") },
];

/// Turns Hangul back into the Latin keys typed on a two-set (Dubeolsik) keyboard ("샤ㅡㄷㄱ" → "timer"). Other characters stay as they
/// are.
pub fn hangul_to_keys(s: &str) -> String {
    const L: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
    const V: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
    const T: &str = "ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
    const PAIRS: &[(char, &str)] = &[
        ('ㅘ', "ㅗㅏ"),
        ('ㅙ', "ㅗㅐ"),
        ('ㅚ', "ㅗㅣ"),
        ('ㅝ', "ㅜㅓ"),
        ('ㅞ', "ㅜㅔ"),
        ('ㅟ', "ㅜㅣ"),
        ('ㅢ', "ㅡㅣ"),
        ('ㄳ', "ㄱㅅ"),
        ('ㄵ', "ㄴㅈ"),
        ('ㄶ', "ㄴㅎ"),
        ('ㄺ', "ㄹㄱ"),
        ('ㄻ', "ㄹㅁ"),
        ('ㄼ', "ㄹㅂ"),
        ('ㄽ', "ㄹㅅ"),
        ('ㄾ', "ㄹㅌ"),
        ('ㄿ', "ㄹㅍ"),
        ('ㅀ', "ㄹㅎ"),
        ('ㅄ', "ㅂㅅ"),
    ];
    let mut jamo = String::new();
    for c in s.chars() {
        match (c as u32).checked_sub(0xAC00).filter(|i| *i < 11_172) {
            Some(i) => {
                jamo.extend(L.chars().nth((i / 588) as usize));
                jamo.extend(V.chars().nth((i % 588 / 28) as usize));
                if i % 28 > 0 {
                    jamo.extend(T.chars().nth((i % 28 - 1) as usize));
                }
            }
            None => jamo.push(c),
        }
    }
    let mut out = String::new();
    for c in jamo.chars() {
        let parts = PAIRS.iter().find(|(p, _)| *p == c).map(|(_, s)| s.to_string()).unwrap_or_else(|| c.to_string());
        out.extend(parts.chars().map(|p| jamo_to_latin(p).map(|(l, _)| l).unwrap_or(p)));
    }
    out
}

/// Full-width characters entered by Japanese and Chinese input methods ("：ｔ５") to half-width.
fn half_width(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '！'..='～') { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c }).collect()
}

/// The command name and the rest.
fn split(line: &str) -> (String, &str) {
    let l = line.trim_start();
    let l = l.strip_prefix([':', '：']).unwrap_or(l).trim_start();
    let (word, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
    (hangul_to_keys(&half_width(word)).to_ascii_lowercase(), rest.trim())
}

/// The commands that match the text typed so far (in the order the list shows them).
pub fn suggestions(line: &str) -> Vec<&'static Spec> {
    let (word, _) = split(line);
    COMMANDS.iter().filter(|c| c.name.starts_with(&word)).collect()
}

/// Text to put into the input field for the chosen command. The part already typed after the name is kept. When something is still
/// to be typed after the name, the text ends with a space.
pub fn fill(spec: &Spec, line: &str) -> String {
    let (_, rest) = split(line);
    if spec.arg.is_none() {
        format!(":{}", spec.name)
    } else {
        format!(":{} {}", spec.name, rest)
    }
}

/// `Ok(None)` for an empty line.
pub fn parse(line: &str) -> Result<Option<Command>, String> {
    let (word, rest) = split(line);
    if word.is_empty() {
        return Ok(None);
    }
    let found = suggestions(line);
    let spec = match found.iter().find(|c| c.name == word).or(if found.len() == 1 { found.first() } else { None }) {
        Some(s) => *s,
        None if found.is_empty() => return Err(tr!("모르는 명령입니다: :{}", "Unknown command: :{}", word)),
        None => {
            let names: Vec<String> = found.iter().map(|c| format!(":{}", c.name)).collect();
            return Err(tr!("어느 명령인지 더 적어 주세요: {}", "Which one? {}", names.join(", ")));
        }
    };
    if spec.arg.is_none() && !rest.is_empty() {
        return Err(tr!(":{} 뒤에는 아무것도 적지 않습니다", ":{} takes nothing after it", spec.name));
    }
    Ok(Some(match spec.name {
        "timer" => {
            let rest = half_width(rest);
            // The unit shown in the list may be typed after the number as well. "分" comes after "分钟".
            let number = ["분", "min", "m", "分钟", "分鐘", "分間", "分"].iter().find_map(|unit| rest.strip_suffix(unit)).unwrap_or(&rest);
            let min = number.trim().parse::<i64>().ok();
            let ok = min.filter(|m| (takt_core::settings::MIN_MINUTES..=takt_core::settings::MAX_MINUTES).contains(m));
            Command::Timer(ok.ok_or(pick("분을 1~180 사이로 적으세요. 예: :timer 5", "Enter 1 to 180 minutes, like :timer 5"))?)
        }
        "add" if rest.is_empty() => return Err(pick("할 일 제목을 적으세요. 예: :add 메일 답장", "Enter a title, like :add Reply to emails").into()),
        "add" => Command::Add(rest.to_string()),
        "start" => Command::Start,
        "stop" => Command::Stop,
        "reset" => Command::Reset,
        "settings" => Command::Settings,
        _ => Command::Quit,
    }))
}
