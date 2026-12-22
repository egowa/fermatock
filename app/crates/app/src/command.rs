//! 명령어 팔레트(6-2): 글자 한 줄 → [`Command`]. 실행은 controller가 GUI와 같은 [`crate::Cmd`]·`Action`으로 한다(NFR-03).
//!
//! - 맨 앞의 ':'는 있어도 없어도 된다. 다른 명령과 겹치지 않을 만큼만 적어도 된다(`:q`, `:t 5`).
//! - 한글 입력 상태로 명령을 쳐도 같은 자리의 영문 키로 읽는다(P-08과 같은 규칙). `:add` 뒤의 제목은 그대로 둔다.

use crate::keymap::jamo_to_latin;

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
    /// 뒤에 적을 것("분", "제목"). 없으면 빈 글자.
    pub arg: &'static str,
    pub help: &'static str,
}

impl Spec {
    /// 목록에 보일 모양: ":timer 분".
    pub fn usage(&self) -> String {
        format!(":{} {}", self.name, self.arg).trim_end().to_string()
    }
}

pub const COMMANDS: &[Spec] = &[
    Spec { name: "timer", arg: "분", help: "다음 집중 한 번만 이 길이로 (1~180)" },
    Spec { name: "add", arg: "제목", help: "할 일 추가" },
    Spec { name: "start", arg: "", help: "시작 · 재개" },
    Spec { name: "stop", arg: "", help: "일시정지 (남은 시간 유지)" },
    Spec { name: "reset", arg: "", help: "초기화 (진행 중 집중이면 확인)" },
    Spec { name: "settings", arg: "", help: "설정 화면" },
    Spec { name: "quit", arg: "", help: "Takt 종료 (진행 중이면 일시정지로 저장)" },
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

/// 명령 이름과 나머지.
fn split(line: &str) -> (String, &str) {
    let l = line.trim_start();
    let l = l.strip_prefix(':').unwrap_or(l).trim_start();
    let (word, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
    (hangul_to_keys(word).to_ascii_lowercase(), rest.trim())
}

/// 지금 적은 글자에 맞는 명령들(목록에 보일 순서).
pub fn suggestions(line: &str) -> Vec<&'static Spec> {
    let (word, _) = split(line);
    COMMANDS.iter().filter(|c| c.name.starts_with(&word)).collect()
}

/// 고른 명령을 입력 칸에 채울 글자. 이미 적은 뒷부분은 남긴다. 뒤에 적을 것이 남았으면 빈칸으로 끝난다.
pub fn fill(spec: &Spec, line: &str) -> String {
    let (_, rest) = split(line);
    if spec.arg.is_empty() {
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
        None if found.is_empty() => return Err(format!("모르는 명령입니다: :{}", word)),
        None => {
            let names: Vec<String> = found.iter().map(|c| format!(":{}", c.name)).collect();
            return Err(format!("어느 명령인지 더 적어 주세요: {}", names.join(", ")));
        }
    };
    if spec.arg.is_empty() && !rest.is_empty() {
        return Err(format!(":{} 뒤에는 아무것도 적지 않습니다", spec.name));
    }
    Ok(Some(match spec.name {
        "timer" => {
            let min = rest.strip_suffix('분').unwrap_or(rest).trim().parse::<i64>().ok();
            let ok = min.filter(|m| (takt_core::settings::MIN_MINUTES..=takt_core::settings::MAX_MINUTES).contains(m));
            Command::Timer(ok.ok_or("분을 1~180 사이로 적으세요. 예: :timer 5")?)
        }
        "add" if rest.is_empty() => return Err("할 일 제목을 적으세요. 예: :add 메일 답장".into()),
        "add" => Command::Add(rest.to_string()),
        "start" => Command::Start,
        "stop" => Command::Stop,
        "reset" => Command::Reset,
        "settings" => Command::Settings,
        _ => Command::Quit,
    }))
}
