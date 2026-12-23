//! Keymap: standard keys and Vim keys live in one table ([`BINDINGS`]). Key handling and the keyboard shortcuts screen both read
//! this table (the requirement is that the keymap table and the screen come from the same data).
//!
//! - One key goes from [`KeyInput`] (the text the UI gave + modifiers + physical key) to a [`chord`] string ("Ctrl+R", "j", "Shift+J").
//! - Used only in Normal state (outside text fields). Inside a text field the UI passes on nothing but Esc.
//! - Korean IME on (P-08): the physical key is checked first. When the physical key is unknown and a two-set (Dubeolsik) jamo
//!   arrives, it becomes the Latin key in the same position (ㅓ → j). Outside text fields the IME is normally off and Latin letters arrive.
//! - Two-character keys (`dd`, `gg`) must be pressed one after the other within 1 second (docs/behavior.md).
//! - The decision and the reasons for the changes: P-10 in docs/decisions.md. The current key layout: docs/keyboard.md.

use takt_core::lang::{msg, pick, Msg};
use takt_platform::hotkey::Combo;

/// An action done with a key. Turning it into a UI action (Cmd) is the controller's job.
/// The same key does different things on different screens (up/down: the items of that screen, left/right: areas or a value);
/// the controller tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    Toggle,
    Reset,
    /// Choose the mode: focus, short break, long break.
    ModeFocus,
    ModeShort,
    ModeLong,
    LengthDown,
    LengthUp,
    /// Move between areas (tasks · unassigned · all history). In Settings: decrease or increase the value. In a confirmation prompt:
    /// move between the buttons.
    AreaPrev,
    AreaNext,
    CursorUp,
    CursorDown,
    CursorFirst,
    CursorLast,
    Select,
    AddTask,
    EditTask,
    /// Delete the row under the cursor (task, record).
    DeleteTask,
    ToggleDone,
    MoveUp,
    MoveDown,
    Undo,
    Records,
    Settings,
    /// Turn the floating timer on or off.
    Float,
    /// Command palette.
    Palette,
    Help,
    Escape,
}

/// Groups on the keyboard shortcuts screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Timer,
    Move,
    Tasks,
    Records,
    Settings,
    Confirm,
    Screen,
    /// Inside a text field or on a button (keys that only appear in the table; this module does not handle them).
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

/// Definition of one key. Without an `action` it only appears in the help (a key that means something else on that screen only, or a
/// key that text fields and buttons handle themselves).
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub action: Option<KeyAction>,
    /// For a row that the help merges with the rows after it into one: the label ("Move between items (down / up)") and the number
    /// of rows to merge. The keys are joined with " / ".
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

/// Merge with the next row.
const fn pair(first: Binding, label: Msg) -> Binding {
    Binding { merged: Some((label, 1)), ..first }
}

/// Merge with the next two rows.
const fn triple(first: Binding, label: Msg) -> Binding {
    Binding { merged: Some((label, 2)), ..first }
}

const fn info(group: Group, label: Msg, standard: &'static [&'static str], vim: &'static [&'static str]) -> Binding {
    Binding { action: None, merged: None, group, label, standard, vim }
}

/// The keymap table. Standard keys keep working when Vim keys are on (D-05).
/// There is one rule: left/right move between areas, up/down between the items of an area, Enter runs the selected item, Esc closes
/// (docs/keyboard.md).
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

/// One key from the UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyInput {
    /// Slint `KeyEvent.text` (special keys are characters in Slint's private use area).
    pub text: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Latin letter at the position of the physical key (winit `KeyCode::KeyA`..`KeyZ`). `None` when unknown.
    pub physical: Option<char>,
}

/// Jamo on a two-set (Dubeolsik) keyboard → the Latin key in the same position (lowercase). Double consonants, ㅒ and ㅖ are Shift positions.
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

/// One key → the name used in the table. `None` when only a modifier was pressed or the key is unknown.
pub fn chord(k: &KeyInput) -> Option<String> {
    let mut chars = k.text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None; // several characters (an IME commit, for example) are not a shortcut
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
        return None; // modifiers and other special keys
    }
    // Letter keys: physical key → two-set jamo → the character as it is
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
    // Symbols: the character as it came ("?", ",", "+"). '=' counts as the '+' key pressed without Shift.
    let sym = match c {
        '=' => '+',
        '_' => '-',
        other => other,
    };
    Some(format!("{}{}", prefix, sym))
}

/// Result of handling one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Action(KeyAction),
    /// The first character of a two-character key (`d`, `g`) was stored. The UI treats the key as handled.
    Pending,
    /// This key is not used (the UI passes it on elsewhere: Tab navigation, for example).
    Unhandled,
}

/// How long the second press of a two-character key may take.
pub const SEQUENCE_MS: i64 = 1000;

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pending: Option<(String, i64)>,
}

impl Keymap {
    pub fn new() -> Keymap {
        Keymap::default()
    }

    /// Drops the stored first character (when the window loses keyboard focus or a text field is entered).
    pub fn clear(&mut self) {
        self.pending = None;
    }

    /// One key in Normal state. With `vim` off, only the standard keys are checked.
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

/// Whether this is the first character of a two-character key (the `d` of `dd`, the `g` of `gg`).
fn is_sequence_start(chord: &str) -> bool {
    BINDINGS.iter().flat_map(|b| b.vim.iter()).any(|k| k.chars().count() == 2 && k.starts_with(chord) && chord.chars().count() == 1)
}

/// Look up in the table. Standard keys are checked first.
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

/// One row of the key help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRow {
    /// The group name, on the first row of a group only.
    pub group: String,
    pub label: String,
    pub standard: String,
    pub vim: String,
}

/// Rows of the keyboard shortcuts screen (built from this module's table). `everywhere`: the key that also works in other programs,
/// if it is on. It is not in the table because Windows, not this module, handles it.
pub fn help_rows(everywhere: Option<Combo>) -> Vec<HelpRow> {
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
    if let Some(c) = everywhere {
        // Below the first row, which is the same action.
        let label = pick("어느 프로그램에서나 시작 · 일시정지", "Start or pause from any program").to_string();
        rows.insert(1, HelpRow { group: String::new(), label, standard: c.to_string(), vim: String::new() });
    }
    rows
}

/// Conflict check of the table: returns the keys that are bound to two actions (must be empty in the tests).
pub fn conflicts() -> Vec<String> {
    let mut out = Vec::new();
    let acts: Vec<&Binding> = BINDINGS.iter().filter(|b| b.action.is_some()).collect();
    for (i, a) in acts.iter().enumerate() {
        for b2 in &acts[i + 1..] {
            for k in a.standard.iter().chain(a.vim.iter()) {
                // Standard keys work with Vim keys on too, so a standard key and a Vim key must not collide either.
                if b2.standard.contains(k) || b2.vim.contains(k) {
                    out.push(format!("{} ({:?} / {:?})", k, a.action, b2.action));
                }
            }
        }
    }
    out
}
