//! 명령어 팔레트(6-2): 글자 한 줄 → [`Command`]. 실행은 controller가 GUI와 같은 [`crate::Cmd`]·`Action`으로 한다(NFR-03).
//!
//! - 맨 앞의 ':'는 있어도 없어도 된다. 다른 명령과 겹치지 않을 만큼만 적어도 된다(`:q`, `:t 5`).
//! - 한글 입력 상태로 명령을 쳐도 같은 자리의 영문 키로 읽는다(P-08과 같은 규칙). 전각 글자와 전각 빈칸도 읽는다. `:add` 뒤의 제목은 그대로 둔다.

use crate::keymap::jamo_to_latin;
use takt_core::lang::{msg, pick, Msg};
use takt_core::tr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// 다음(또는 지금 준비된) 집중 한 번의 길이(분).
    Timer(i64),
    Add(String),
    Start,
    /// 일시정지. 버리지 않는다(`:reset`과 뜻을 나눈다, 01 문서 2.5절).
    Stop,
    Reset,
    Settings,
    Quit,
}

/// 팔레트 목록 한 줄.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    /// 뒤에 적을 것("분", "제목").
    pub arg: Option<Msg>,
    pub help: Msg,
}

impl Spec {
    /// 목록에 보일 모양: ":timer 분".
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

/// 한글을 두벌식 자판에서 친 영문 키로 되돌린다("샤ㅡㄷㄱ" → "timer"). 한글이 아닌 글자는 그대로.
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

/// 일본어·중국어 입력기가 넣는 전각 글자("：ｔ５")를 반각으로.
fn half_width(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '！'..='～') { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c }).collect()
}

/// 명령 이름과 나머지.
fn split(line: &str) -> (String, &str) {
    let l = line.trim_start();
    let l = l.strip_prefix([':', '：']).unwrap_or(l).trim_start();
    let (word, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
    (hangul_to_keys(&half_width(word)).to_ascii_lowercase(), rest.trim())
}

/// 지금 적은 글자에 맞는 명령들(목록에 보일 순서).
pub fn suggestions(line: &str) -> Vec<&'static Spec> {
    let (word, _) = split(line);
    COMMANDS.iter().filter(|c| c.name.starts_with(&word)).collect()
}

/// 고른 명령을 입력 칸에 채울 글자. 이미 적은 뒷부분은 남긴다. 뒤에 적을 것이 남았으면 빈칸으로 끝난다.
pub fn fill(spec: &Spec, line: &str) -> String {
    let (_, rest) = split(line);
    if spec.arg.is_none() {
        format!(":{}", spec.name)
    } else {
        format!(":{} {}", spec.name, rest)
    }
}

/// 빈 줄이면 `Ok(None)`.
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
            // 목록에 보이는 단위를 그대로 따라 적어도 된다. "分"은 "分钟"보다 뒤에.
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
