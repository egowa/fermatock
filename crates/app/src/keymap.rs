//! 키맵(5-1~5-3): 표준 키와 Vim 키를 한 표([`BINDINGS`])에 둔다. 키 처리와 키 도움말 화면이 모두 이 표를
//! 읽는다(5-3의 검증: "키맵 표와 화면이 같은 자료에서 나오는지").
//!
//! - 키 하나는 [`KeyInput`](화면이 준 글자 + 수식키 + 물리 키) → [`chord`] 문자열("Ctrl+R", "j", "Shift+J")로 바꾼다.
//! - Normal 상태(입력 칸 밖)에서만 쓴다. 입력 칸에서는 화면이 Esc 말고는 넘기지 않는다(AC-16).
//! - 한글 입력 상태 대응(P-08): 물리 키를 먼저 본다. 물리 키를 모를 때 두벌식 자모가 들어오면 같은 자리의
//!   영문 키로 바꾼다(ㅓ → j). 입력 칸 밖에서는 입력기가 꺼져 영문이 들어오는 것이 보통이다(04 문서 6절).
//! - 두 글자 키(`dd`, `gg`)는 1초 안에 이어 눌러야 한다(01 문서 1.5절).
//! - 결정과 바꾼 이유: decisions.md P-10, docs/07-stage5-keyboard-sound-theme.md 2절. 지금의 키 배치는 docs/15-keyboard-only.md.

use takt_core::lang::{msg, pick, Msg};

/// 키로 하는 동작. 화면 동작(Cmd)으로 바꾸는 일은 controller가 한다.
/// 같은 키라도 화면에 따라 하는 일이 다르다(위아래는 그 화면의 항목, 좌우는 영역 또는 값): 그 구분은 controller가 한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    Toggle,
    Reset,
    /// 모드 고르기: 집중, 짧은 휴식, 긴 휴식.
    ModeFocus,
    ModeShort,
    ModeLong,
    LengthDown,
    LengthUp,
    /// 영역 사이 이동(할 일 · 미할당 · 전체 기록). 설정에서는 값 줄이기·늘리기, 확인 질문에서는 단추 옮기기.
    AreaPrev,
    AreaNext,
    CursorUp,
    CursorDown,
    CursorFirst,
    CursorLast,
    Select,
    AddTask,
    EditTask,
    /// 커서 줄 지우기(할 일, 기록).
    DeleteTask,
    ToggleDone,
    MoveUp,
    MoveDown,
    Undo,
    Records,
    Settings,
    /// 플로팅 타이머 켜고 끄기(6-1).
    Float,
    /// 명령어 팔레트(6-2).
    Palette,
    Help,
    Escape,
}

/// 도움말 화면의 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Timer,
    Move,
    Tasks,
    Records,
    Settings,
    Confirm,
    Screen,
    /// 입력 칸 안이나 단추 위에서(표에만 보이고 이 모듈이 처리하지 않는 키).
    Typing,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Timer => pick("타이머", "Timer"),
            Group::Move => pick("이동", "Moving around"),
            Group::Tasks => pick("할 일", "Tasks"),
            Group::Records => pick("기록", "History"),
            Group::Settings => pick("설정", "Settings"),
            Group::Confirm => pick("확인 질문", "Confirmation"),
            Group::Screen => pick("화면", "Window"),
            Group::Typing => pick("입력 칸 · 단추", "Text fields and buttons"),
        }
    }
}

/// 키 하나의 정의. `action`이 없으면 도움말에만 보인다(그 화면에서만 뜻이 다른 키, 입력 칸·단추가 직접 처리하는 키).
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub action: Option<KeyAction>,
    /// 도움말에서 뒤의 줄들과 한 줄로 합칠 때의 이름("항목 이동 (아래 / 위)")과 합칠 줄 수. 키는 " / "로 잇는다.
    pub merged: Option<(Msg, usize)>,
    pub group: Group,
    pub label: Msg,
    pub standard: &'static [&'static str],
    pub vim: &'static [&'static str],
}

const fn b(
    action: KeyAction,
    group: Group,
    label: Msg,
    standard: &'static [&'static str],
    vim: &'static [&'static str],
) -> Binding {
    Binding { action: Some(action), merged: None, group, label, standard, vim }
}

/// 다음 줄과 한 줄로.
const fn pair(first: Binding, label: Msg) -> Binding {
    Binding { merged: Some((label, 1)), ..first }
}

/// 다음 두 줄과 한 줄로.
const fn triple(first: Binding, label: Msg) -> Binding {
    Binding { merged: Some((label, 2)), ..first }
}

const fn info(group: Group, label: Msg, standard: &'static [&'static str], vim: &'static [&'static str]) -> Binding {
    Binding { action: None, merged: None, group, label, standard, vim }
}

/// 키맵 표. 표준 키는 Vim을 켜도 그대로 동작한다(D-05).
/// 규칙은 하나다: 좌우는 영역 사이, 위아래는 영역 안의 항목, Enter는 고른 것 실행, Esc는 닫기(docs/15-keyboard-only.md).
pub const BINDINGS: &[Binding] = &[
    b(KeyAction::Toggle, Group::Timer, msg("시작 · 일시정지 · 재개", "Start, pause, resume"), &["Space"], &["Space"]),
    b(KeyAction::Reset, Group::Timer, msg("초기화 (집중 중이면 확인)", "Reset (asks first during a focus)"), &["Ctrl+R"], &["r"]),
    triple(b(KeyAction::ModeFocus, Group::Timer, msg("집중 모드", "Focus mode"), &["1"], &["1"]), msg("모드: 집중 / 짧은 휴식 / 긴 휴식", "Mode: focus / short break / long break")),
    b(KeyAction::ModeShort, Group::Timer, msg("짧은 휴식 모드", "Short break mode"), &["2"], &["2"]),
    b(KeyAction::ModeLong, Group::Timer, msg("긴 휴식 모드", "Long break mode"), &["3"], &["3"]),
    pair(b(KeyAction::LengthDown, Group::Timer, msg("이번 세션 1분 줄이기 (준비 상태)", "This session −1 min (before start)"), &["-"], &["-"]), msg("이번 세션 1분 줄이기/늘리기", "This session −1 / +1 min")),
    b(KeyAction::LengthUp, Group::Timer, msg("이번 세션 1분 늘리기 (준비 상태)", "This session +1 min (before start)"), &["+"], &["+"]),
    pair(b(KeyAction::AreaPrev, Group::Move, msg("이전 영역으로", "Previous area"), &["←"], &["h"]), msg("영역 옮기기: 할 일 · 미할당 · 전체 기록", "Switch area: tasks, unassigned, all history")),
    b(KeyAction::AreaNext, Group::Move, msg("다음 영역으로", "Next area"), &["→"], &["l"]),
    pair(b(KeyAction::CursorDown, Group::Move, msg("아래 항목으로", "Next item"), &["↓"], &["j"]), msg("항목 옮기기 (아래 / 위)", "Move between items (down / up)")),
    b(KeyAction::CursorUp, Group::Move, msg("위 항목으로", "Previous item"), &["↑"], &["k"]),
    pair(b(KeyAction::CursorFirst, Group::Move, msg("처음 항목", "First item"), &["Home"], &["gg"]), msg("처음 / 마지막 항목", "First / last item")),
    b(KeyAction::CursorLast, Group::Move, msg("마지막 항목", "Last item"), &["End"], &["Shift+G"]),
    b(KeyAction::Select, Group::Move, msg("고른 항목 실행 · 열기", "Use or open the item"), &["Enter"], &["Enter"]),
    info(Group::Tasks, msg("세션 대상 고르기 · 풀기", "Pick or unpick a task"), &["Enter"], &["Enter"]),
    b(KeyAction::AddTask, Group::Tasks, msg("할 일 추가", "Add a task"), &["Ctrl+N"], &["o"]),
    b(KeyAction::EditTask, Group::Tasks, msg("할 일 수정", "Edit a task"), &["F2"], &["i"]),
    b(KeyAction::DeleteTask, Group::Tasks, msg("할 일 삭제 (실행 취소 가능)", "Delete a task (can undo)"), &["Delete"], &["dd"]),
    b(KeyAction::ToggleDone, Group::Tasks, msg("완료 · 완료 취소", "Mark done / not done"), &["Ctrl+Enter"], &["x"]),
    pair(b(KeyAction::MoveUp, Group::Tasks, msg("순서 위로", "Move up"), &["Alt+↑"], &["Shift+K"]), msg("순서 바꾸기 (위 / 아래)", "Reorder (up / down)")),
    b(KeyAction::MoveDown, Group::Tasks, msg("순서 아래로", "Move down"), &["Alt+↓"], &["Shift+J"]),
    b(KeyAction::Undo, Group::Tasks, msg("삭제 실행 취소", "Undo delete"), &["Ctrl+Z"], &["u"]),
    info(Group::Records, msg("기록을 붙일 할 일 고르기", "Choose a task for the record"), &["Enter"], &["Enter"]),
    info(Group::Records, msg("기록 삭제 (실행 취소 가능)", "Delete a record (can undo)"), &["Delete"], &["dd"]),
    info(Group::Settings, msg("값 바꾸기 (줄이기·끄기 / 늘리기·켜기)", "Change the value (less, off / more, on)"), &["←", "→"], &["h", "l"]),
    info(Group::Settings, msg("켜고 끄기 · 단추 누르기", "Turn on or off, press the button"), &["Space", "Enter"], &["Space", "Enter"]),
    info(Group::Confirm, msg("단추 옮기기", "Move between the buttons"), &["←", "→", "Tab"], &["h", "l"]),
    info(Group::Confirm, msg("버리기", "Discard"), &["y"], &["y"]),
    info(Group::Confirm, msg("계속하기", "Keep going"), &["n", "Esc"], &["n", "Esc"]),
    pair(b(KeyAction::Records, Group::Screen, msg("기록 화면", "History"), &["Ctrl+U"], &["Shift+U"]), msg("기록 / 설정 화면", "History / settings")),
    b(KeyAction::Settings, Group::Screen, msg("설정 화면", "Settings"), &["Ctrl+,"], &[","]),
    b(KeyAction::Float, Group::Screen, msg("플로팅 타이머 켜기 · 끄기", "Floating timer on / off"), &["Ctrl+Shift+F"], &["f"]),
    b(KeyAction::Palette, Group::Screen, msg("명령어 입력 (:timer 5 등)", "Commands (:timer 5 etc.)"), &["Ctrl+Shift+P"], &[":"]),
    b(KeyAction::Help, Group::Screen, msg("키 도움말 열기 · 닫기", "Show or hide this list"), &["F1"], &["?"]),
    b(KeyAction::Escape, Group::Screen, msg("닫기 · 할 일 화면 · 풀기", "Close, go back, unpick"), &["Esc"], &["Esc"]),
    info(Group::Screen, msg("다음 · 이전 단추로", "Next / previous button"), &["Tab", "Shift+Tab"], &[]),
    info(Group::Typing, msg("포커스 있는 단추 누르기", "Press the focused button"), &["Space", "Enter"], &[]),
    info(Group::Typing, msg("입력 칸에서 추가 · 저장", "Add or save the text"), &["Enter"], &["Enter"]),
    info(Group::Typing, msg("입력 칸 나가기 (Vim은 저장)", "Leave the field (Vim: save)"), &["Esc"], &["Esc"]),
];

/// 화면이 준 키 하나.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyInput {
    /// Slint `KeyEvent.text`(특수 키는 Slint의 사적 사용 영역 글자).
    pub text: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// 물리 키 자리의 영문 글자(winit `KeyCode::KeyA`..`KeyZ`). 모르면 `None`.
    pub physical: Option<char>,
}

/// 두벌식 자판에서 자모 → 같은 자리 영문 키(소문자). 쌍자음·ㅒ·ㅖ는 Shift 자리.
pub fn jamo_to_latin(c: char) -> Option<(char, bool)> {
    const MAP: &[(char, char, bool)] = &[
        ('ㅂ', 'q', false),
        ('ㅈ', 'w', false),
        ('ㄷ', 'e', false),
        ('ㄱ', 'r', false),
        ('ㅅ', 't', false),
        ('ㅛ', 'y', false),
        ('ㅕ', 'u', false),
        ('ㅑ', 'i', false),
        ('ㅐ', 'o', false),
        ('ㅔ', 'p', false),
        ('ㅁ', 'a', false),
        ('ㄴ', 's', false),
        ('ㅇ', 'd', false),
        ('ㄹ', 'f', false),
        ('ㅎ', 'g', false),
        ('ㅗ', 'h', false),
        ('ㅓ', 'j', false),
        ('ㅏ', 'k', false),
        ('ㅣ', 'l', false),
        ('ㅋ', 'z', false),
        ('ㅌ', 'x', false),
        ('ㅊ', 'c', false),
        ('ㅍ', 'v', false),
        ('ㅠ', 'b', false),
        ('ㅜ', 'n', false),
        ('ㅡ', 'm', false),
        ('ㅃ', 'q', true),
        ('ㅉ', 'w', true),
        ('ㄸ', 'e', true),
        ('ㄲ', 'r', true),
        ('ㅆ', 't', true),
        ('ㅒ', 'o', true),
        ('ㅖ', 'p', true),
    ];
    MAP.iter().find(|(j, _, _)| *j == c).map(|(_, l, s)| (*l, *s))
}

/// 키 하나 → 표에 쓰는 이름. 수식키만 눌렀거나 모르는 키면 `None`.
pub fn chord(k: &KeyInput) -> Option<String> {
    let mut chars = k.text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None; // 여러 글자(입력기 확정 등)는 단축키가 아니다
    }
    let named = match c {
        ' ' => Some("Space"),
        '\n' | '\r' => Some("Enter"),
        '\u{1b}' => Some("Esc"),
        '\u{7f}' => Some("Delete"),
        '\u{8}' => Some("Backspace"),
        '\t' => Some("Tab"),
        '\u{19}' => Some("Tab"), // Backtab(Shift+Tab)
        '\u{F700}' => Some("↑"),
        '\u{F701}' => Some("↓"),
        '\u{F702}' => Some("←"),
        '\u{F703}' => Some("→"),
        '\u{F704}' => Some("F1"),
        '\u{F705}' => Some("F2"),
        '\u{F729}' => Some("Home"),
        '\u{F72B}' => Some("End"),
        _ => None,
    };
    let mut prefix = String::new();
    if k.ctrl {
        prefix.push_str("Ctrl+");
    }
    if k.alt {
        prefix.push_str("Alt+");
    }
    if let Some(n) = named {
        if k.shift {
            prefix.push_str("Shift+");
        }
        return Some(format!("{}{}", prefix, n));
    }
    let physical = k.physical.filter(|p| p.is_ascii_lowercase());
    if physical.is_none() && (('\u{0}'..='\u{1f}').contains(&c) || ('\u{F700}'..='\u{F8FF}').contains(&c)) {
        return None; // 수식키, 그 밖의 특수 키
    }
    // 글자 키: 물리 키 → 두벌식 자모 → 글자 그대로
    let letter = physical.map(|p| (p, false)).or_else(|| jamo_to_latin(c)).or_else(|| {
        let l = c.to_ascii_lowercase();
        l.is_ascii_lowercase().then_some((l, c.is_ascii_uppercase()))
    });
    if let Some((l, jamo_shift)) = letter {
        let shift = k.shift || jamo_shift;
        if k.ctrl || k.alt {
            if shift {
                prefix.push_str("Shift+");
            }
            return Some(format!("{}{}", prefix, l.to_ascii_uppercase()));
        }
        return Some(if shift { format!("Shift+{}", l.to_ascii_uppercase()) } else { l.to_string() });
    }
    // 기호: 나온 글자 그대로("?", ",", "+"). '='는 Shift 없이 누른 '+' 자리로 본다.
    let sym = match c {
        '=' => '+',
        '_' => '-',
        other => other,
    };
    Some(format!("{}{}", prefix, sym))
}

/// 키 하나를 처리한 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Action(KeyAction),
    /// 두 글자 키의 첫 글자(`d`, `g`)를 받아 두었다. 화면은 키를 받은 것으로 처리한다.
    Pending,
    /// 이 키는 쓰지 않는다(화면이 다른 곳으로 넘긴다: Tab 이동 등).
    Unhandled,
}

/// 두 글자 키를 이어 받는 시간.
pub const SEQUENCE_MS: i64 = 1000;

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pending: Option<(String, i64)>,
}

impl Keymap {
    pub fn new() -> Keymap {
        Keymap::default()
    }

    /// 받아 둔 첫 글자를 버린다(창이 포커스를 잃거나 입력 칸에 들어갈 때).
    pub fn clear(&mut self) {
        self.pending = None;
    }

    /// Normal 상태의 키 하나. `vim`이 꺼져 있으면 표준 키만 본다.
    pub fn press(&mut self, chord: &str, vim: bool, now_ms: i64) -> Press {
        let pending = self.pending.take();
        if vim {
            if let Some((first, at)) = pending {
                if now_ms - at <= SEQUENCE_MS && first == chord {
                    let seq = format!("{}{}", first, chord);
                    if let Some(a) = lookup(&seq, true) {
                        return Press::Action(a);
                    }
                }
            }
            if is_sequence_start(chord) {
                self.pending = Some((chord.to_string(), now_ms));
                return Press::Pending;
            }
        }
        match lookup(chord, vim) {
            Some(a) => Press::Action(a),
            None => Press::Unhandled,
        }
    }
}

/// 두 글자 키의 첫 글자인지(`dd`의 `d`, `gg`의 `g`).
fn is_sequence_start(chord: &str) -> bool {
    BINDINGS.iter().flat_map(|b| b.vim.iter()).any(|k| k.chars().count() == 2 && k.starts_with(chord) && chord.chars().count() == 1)
}

/// 표에서 찾기. 표준 키를 먼저 본다.
pub fn lookup(chord: &str, vim: bool) -> Option<KeyAction> {
    let found = |keys: &[&str]| keys.contains(&chord);
    BINDINGS.iter().filter(|b| b.action.is_some()).find(|b| found(b.standard)).and_then(|b| b.action).or_else(|| {
        if vim {
            BINDINGS.iter().filter(|b| b.action.is_some()).find(|b| found(b.vim)).and_then(|b| b.action)
        } else {
            None
        }
    })
}

/// 키 도움말 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRow {
    /// 묶음의 첫 줄에만 묶음 이름.
    pub group: String,
    pub label: String,
    pub standard: String,
    pub vim: String,
}

/// 키 도움말 화면의 줄들(이 모듈의 표에서 만든다).
pub fn help_rows() -> Vec<HelpRow> {
    let mut rows = Vec::new();
    let mut last: Option<Group> = None;
    let mut i = 0;
    while i < BINDINGS.len() {
        let b = &BINDINGS[i];
        let group = if last != Some(b.group) { b.group.label().to_string() } else { String::new() };
        last = Some(b.group);
        let join = |a: &[&str], c: &[&str]| {
            let (x, y) = (a.join(" / "), c.join(" / "));
            if x.is_empty() || y.is_empty() {
                format!("{}{}", x, y)
            } else {
                format!("{} / {}", x, y)
            }
        };
        match b.merged {
            Some((label, more)) if i + more < BINDINGS.len() => {
                let mut standard = b.standard.join(" / ");
                let mut vim = b.vim.join(" / ");
                for n in &BINDINGS[i + 1..=i + more] {
                    standard = join(&[standard.as_str()], n.standard);
                    vim = join(&[vim.as_str()], n.vim);
                }
                rows.push(HelpRow { group, label: label.get().to_string(), standard, vim });
                i += more + 1;
            }
            _ => {
                rows.push(HelpRow { group, label: b.label.get().to_string(), standard: b.standard.join(" / "), vim: b.vim.join(" / ") });
                i += 1;
            }
        }
    }
    rows
}

/// 표의 충돌 검사: 같은 키가 두 동작에 묶여 있으면 그 키들을 돌려준다(시험에서 비어 있어야 한다).
pub fn conflicts() -> Vec<String> {
    let mut out = Vec::new();
    let acts: Vec<&Binding> = BINDINGS.iter().filter(|b| b.action.is_some()).collect();
    for (i, a) in acts.iter().enumerate() {
        for b2 in &acts[i + 1..] {
            for k in a.standard.iter().chain(a.vim.iter()) {
                // 표준 키는 Vim을 켜도 동작하므로 표준·Vim 사이도 겹치면 안 된다.
                if b2.standard.contains(k) || b2.vim.contains(k) {
                    out.push(format!("{} ({:?} / {:?})", k, a.action, b2.action));
                }
            }
        }
    }
    out
}
