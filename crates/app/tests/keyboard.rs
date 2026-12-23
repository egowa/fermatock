//! Tests of the keymap (standard keys, Vim keys, Hangul input on), the main flows by keyboard alone, Esc in a text field
//! (docs/behavior.md), key help, saving the interface preferences, the theme (the settings part), the notification sound
//! playing once, and quitting on close.
//! They run only the controller and the keymap, without Slint (a virtual clock and a temporary database file).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::controller::CloseOutcome;
use takt_app::keymap::{self, chord, KeyAction, KeyInput, Keymap, Press, BINDINGS};
use takt_app::prefs::{CloseAction, Prefs, ThemePref};
use takt_app::{ClickRequest, Cmd, Controller, KeyOutcome, Page, SoundRequest};
use takt_core::{Mode, Now, SoundCue, Status};
use takt_platform::sound::{ClickKey, Voice};
use takt_platform::LocalTime;
use takt_service::{ManualClock, Options};

const MIN: i64 = 60_000;
static N: AtomicU32 = AtomicU32::new(0);

fn utc(_: i64) -> LocalTime {
    LocalTime { year: 2026, month: 12, day: 22, hour: 12, minute: 0 }
}

struct T {
    dir: PathBuf,
    clock: ManualClock,
    c: Controller<ManualClock>,
}

impl T {
    fn new() -> T {
        let dir = std::env::temp_dir().join(format!("takt-key-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
        let c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), utc).unwrap();
        T { dir, clock, c }
    }

    /// With Vim keys turned on.
    fn vim() -> T {
        let mut t = T::new();
        t.c.handle(Cmd::SetVim(true));
        t
    }

    fn reopen(mut self) -> T {
        let tmp = self.dir.join("swap.db");
        let old = std::mem::replace(&mut self.c, Controller::open(&tmp, self.clock.clone(), Options::default(), utc).unwrap());
        drop(old);
        self.c = Controller::open(&self.dir.join("takt.db"), self.clock.clone(), Options::default(), utc).unwrap();
        self
    }

    /// One key (for a letter key, the physical key is that letter's position).
    fn key(&mut self, chord_text: &str) -> KeyOutcome {
        let input = input(chord_text);
        self.clock.advance(50);
        self.c.key(&input).0
    }

    fn keys(&mut self, seq: &[&str]) {
        for k in seq {
            self.key(k);
        }
    }

    fn add(&mut self, title: &str) -> i64 {
        self.c.handle(Cmd::AddTask(title.into()));
        self.c.view().tasks.iter().find(|t| t.title == title).unwrap().id
    }

    fn titles(&mut self) -> Vec<String> {
        self.c.view().tasks.iter().map(|t| t.title.clone()).collect()
    }

    fn cursor_title(&mut self) -> Option<String> {
        let v = self.c.view();
        v.tasks.iter().chain(v.done_tasks.iter()).find(|t| t.cursor).map(|t| t.title.clone())
    }

    fn pass(&mut self, ms: i64) {
        self.clock.advance(ms);
        self.c.tick();
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A name such as "Ctrl+R", "Shift+J", "j", "Space", "Enter", "Esc", "↓", "Alt+↑", "F2", "Delete", "?" or ","
/// → the key the interface delivers.
fn input(name: &str) -> KeyInput {
    let mut k = KeyInput::default();
    let mut rest = name;
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            k.ctrl = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            k.alt = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            k.shift = true;
            rest = r;
        } else {
            break;
        }
    }
    k.text = match rest {
        "Space" => " ".into(),
        "Enter" => "\n".into(),
        "Esc" => "\u{1b}".into(),
        "Delete" => "\u{7f}".into(),
        "↑" => "\u{F700}".into(),
        "↓" => "\u{F701}".into(),
        "←" => "\u{F702}".into(),
        "→" => "\u{F703}".into(),
        "F1" => "\u{F704}".into(),
        "F2" => "\u{F705}".into(),
        "Home" => "\u{F729}".into(),
        "End" => "\u{F72B}".into(),
        "Tab" => "\t".into(),
        other => {
            let c = other.chars().next().unwrap();
            if c.is_ascii_alphabetic() && other.len() == 1 {
                k.physical = Some(c.to_ascii_lowercase());
                // With Ctrl, Windows sometimes delivers a control character: the key has to be found from the physical key.
                if k.ctrl {
                    char::from_u32(c.to_ascii_lowercase() as u32 - 'a' as u32 + 1).unwrap().to_string()
                } else if k.shift {
                    c.to_ascii_uppercase().to_string()
                } else {
                    c.to_string()
                }
            } else {
                other.to_string()
            }
        }
    };
    k
}

// ---------------- Keymap table (P-10) ----------------

#[test]
fn p10_keymap_has_no_conflicts_and_every_action_has_both_keys() {
    assert!(keymap::conflicts().is_empty(), "conflicts: {:?}", keymap::conflicts());
    for b in BINDINGS.iter().filter(|b| b.action.is_some()) {
        assert!(!b.standard.is_empty(), "{:?}: no standard key (users who do not know Vim must be able to use it too)", b.action);
        assert!(!b.vim.is_empty(), "{:?}: no Vim key", b.action);
    }
    // Every key written in the table really triggers that action (the table and the handling are the same data)
    for b in BINDINGS.iter().filter(|b| b.action.is_some()) {
        for (keys, vim) in [(b.standard, false), (b.vim, true)] {
            for k in keys {
                let mut m = Keymap::new();
                let got = if k.chars().count() == 2 && k.chars().all(|c| c.is_ascii_lowercase()) {
                    let first = &k[..1];
                    assert_eq!(m.press(first, vim, 0), Press::Pending, "{}", k);
                    m.press(first, vim, 100)
                } else {
                    m.press(k, vim, 0)
                };
                assert_eq!(got, Press::Action(b.action.unwrap()), "{} (vim={})", k, vim);
            }
        }
    }
}

#[test]
fn p10_help_screen_rows_come_from_the_same_table() {
    let rows = keymap::help_rows(None);
    let text: String = rows.iter().map(|r| format!("{} {} {}\n", r.label, r.standard, r.vim)).collect();
    for b in BINDINGS {
        for k in b.standard.iter().chain(b.vim.iter()) {
            assert!(text.contains(k), "{} is missing from the key help", k);
        }
    }
    // The group name appears only on the first row of the group
    let groups: Vec<&str> = rows.iter().filter(|r| !r.group.is_empty()).map(|r| r.group.as_str()).collect();
    assert_eq!(groups, vec!["타이머", "이동", "할 일", "기록", "설정", "확인 질문", "화면", "입력 칸 · 단추"]);
    // The three modes are shown merged into one row
    let mode = rows.iter().find(|r| r.label.starts_with("모드")).unwrap();
    assert_eq!((mode.standard.as_str(), mode.vim.as_str()), ("1 / 2 / 3", "1 / 2 / 3"));
    let area = rows.iter().find(|r| r.label.starts_with("영역")).unwrap();
    assert_eq!((area.standard.as_str(), area.vim.as_str()), ("← / →", "h / l"));
}

#[test]
fn p08_chord_uses_physical_key_then_hangul_jamo() {
    let k = |text: &str, shift: bool, physical: Option<char>| KeyInput { text: text.into(), shift, physical, ..Default::default() };
    assert_eq!(chord(&k("j", false, Some('j'))).as_deref(), Some("j"));
    // Hangul input on: the character is a jamo, the physical key is the J position
    assert_eq!(chord(&k("ㅓ", false, Some('j'))).as_deref(), Some("j"));
    // Also by the two-set (Dubeolsik) position when the physical key is unknown
    assert_eq!(chord(&k("ㅓ", false, None)).as_deref(), Some("j"));
    assert_eq!(chord(&k("ㅇ", false, None)).as_deref(), Some("d"));
    assert_eq!(chord(&k("ㅑ", false, None)).as_deref(), Some("i"));
    assert_eq!(chord(&k("ㅐ", false, None)).as_deref(), Some("o"));
    assert_eq!(chord(&k("ㄱ", false, None)).as_deref(), Some("r"));
    assert_eq!(chord(&k("ㅌ", false, None)).as_deref(), Some("x"));
    // Shift: written as a capital letter. The double-consonant positions count as Shift too
    assert_eq!(chord(&k("ㅓ", true, Some('j'))).as_deref(), Some("Shift+J"));
    assert_eq!(chord(&k("G", true, Some('g'))).as_deref(), Some("Shift+G"));
    assert_eq!(chord(&k("ㄲ", false, None)).as_deref(), Some("Shift+R"));
    // Ctrl + letter: by the physical key even when a control character arrives
    assert_eq!(
        chord(&KeyInput { text: "\u{12}".into(), ctrl: true, physical: Some('r'), ..Default::default() }).as_deref(),
        Some("Ctrl+R")
    );
    assert_eq!(chord(&KeyInput { text: "n".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+N"));
    // Symbols and special keys
    assert_eq!(chord(&k("?", true, None)).as_deref(), Some("?"));
    assert_eq!(chord(&k("=", false, None)).as_deref(), Some("+"));
    assert_eq!(chord(&k("+", true, None)).as_deref(), Some("+"));
    assert_eq!(chord(&KeyInput { text: ",".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+,"));
    assert_eq!(chord(&KeyInput { text: "\n".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+Enter"));
    assert_eq!(chord(&KeyInput { text: "\u{F700}".into(), alt: true, ..Default::default() }).as_deref(), Some("Alt+↑"));
    assert_eq!(chord(&k("\u{1b}", false, None)).as_deref(), Some("Esc"));
    assert_eq!(chord(&k("\u{F705}", false, None)).as_deref(), Some("F2"));
    // Modifier keys alone and several characters (committed by the input method) are not shortcuts
    assert_eq!(chord(&k("\u{10}", true, None)), None);
    assert_eq!(chord(&k("한글", false, None)), None);
    assert_eq!(chord(&k("", false, None)), None);
}

#[test]
fn p10_two_key_sequences_need_both_keys_within_one_second() {
    let mut m = Keymap::new();
    assert_eq!(m.press("d", true, 0), Press::Pending);
    assert_eq!(m.press("d", true, 900), Press::Action(KeyAction::DeleteTask));
    // Too late: back to the first key again
    assert_eq!(m.press("d", true, 2000), Press::Pending);
    assert_eq!(m.press("d", true, 3500), Press::Pending);
    // When another key comes in between, the first key is dropped and that key is handled
    assert_eq!(m.press("j", true, 3600), Press::Action(KeyAction::CursorDown));
    assert_eq!(m.press("g", true, 4000), Press::Pending);
    assert_eq!(m.press("g", true, 4100), Press::Action(KeyAction::CursorFirst));
    // With Vim off, letter keys do nothing and only standard keys work
    assert_eq!(m.press("d", false, 5000), Press::Unhandled);
    assert_eq!(m.press("j", false, 5100), Press::Unhandled);
    assert_eq!(m.press("Delete", false, 5200), Press::Action(KeyAction::DeleteTask));
    assert_eq!(m.press("Space", false, 5300), Press::Action(KeyAction::Toggle));
}

// ---------------- Main flows by keyboard alone ----------------

#[test]
fn standard_keys_only_flow() {
    let mut t = T::new(); // standard keys are the default
    // Start · pause
    assert_eq!(t.key("Space"), KeyOutcome::Handled);
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Paused);
    // Add: Ctrl+N → the add field (the interface takes the input) → Enter = AddTask
    assert_eq!(t.key("Ctrl+N"), KeyOutcome::FocusAdd);
    t.add("보고서");
    t.add("메일");
    t.add("발표");
    // Select: ↓ → Enter
    assert_eq!(t.key("↓"), KeyOutcome::Refocus);
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    t.key("↓");
    t.key("Enter");
    let v = t.c.view();
    assert!(v.tasks.iter().find(|r| r.title == "메일").unwrap().selected);
    assert_eq!(v.session_target, "이번 세션 → 메일");
    // Edit: F2 → the edit field → save
    assert_eq!(t.key("F2"), KeyOutcome::FocusEdit);
    assert_eq!(t.c.view().editing.as_ref().map(|e| e.1.as_str()), Some("메일"));
    t.c.handle(Cmd::SaveEdit { title: "메일 답장".into() });
    assert_eq!(t.titles(), vec!["보고서", "메일 답장", "발표"]);
    // Order: Alt+↑
    t.key("Alt+↑");
    assert_eq!(t.titles(), vec!["메일 답장", "보고서", "발표"]);
    assert_eq!(t.cursor_title().as_deref(), Some("메일 답장"), "the cursor follows the moved task");
    // Complete: Ctrl+Enter → goes to the completed list, the cursor moves to the next row
    t.key("Ctrl+Enter");
    assert_eq!(t.titles(), vec!["보고서", "발표"]);
    assert_eq!(t.c.view().done_tasks.len(), 1);
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    // Delete: Delete → undo with Ctrl+Z
    t.key("Delete");
    assert_eq!(t.titles(), vec!["발표"]);
    assert!(t.c.view().undo.is_some());
    assert_eq!(t.cursor_title().as_deref(), Some("발표"));
    t.key("Ctrl+Z");
    assert_eq!(t.titles(), vec!["보고서", "발표"]);
    // First · last
    t.key("End");
    assert_eq!(t.cursor_title().as_deref(), Some("발표"));
    t.key("Home");
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    // Reset: a running focus session asks first → Esc means "Keep going" (does not discard)
    t.key("Space");
    t.key("Ctrl+R");
    assert!(t.c.view().confirm.is_some());
    t.key("Esc");
    assert!(t.c.view().confirm.is_none());
    assert_eq!(t.c.view().status, Status::Running, "Esc does not discard");
    // Screens: Ctrl+U History, Ctrl+, Settings, Esc goes back
    t.key("Ctrl+U");
    assert_eq!(t.c.page(), Page::Records);
    t.key("Ctrl+,");
    assert_eq!(t.c.page(), Page::Settings);
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn vim_keys_flow() {
    let mut t = T::vim();
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Space");
    assert_eq!(t.key("o"), KeyOutcome::FocusAdd);
    t.add("하나");
    t.add("둘");
    t.add("셋");
    t.keys(&["j", "j"]);
    assert_eq!(t.cursor_title().as_deref(), Some("둘"));
    t.key("Enter");
    assert!(t.c.view().tasks[1].selected);
    assert_eq!(t.key("i"), KeyOutcome::FocusEdit);
    t.c.handle(Cmd::EscapeInput { editing: true, text: "둘째".into() }); // Vim: Esc = save and leave
    assert_eq!(t.titles(), vec!["하나", "둘째", "셋"]);
    assert!(t.c.view().editing.is_none());
    t.key("Shift+J");
    assert_eq!(t.titles(), vec!["하나", "셋", "둘째"]);
    t.key("Shift+K");
    assert_eq!(t.titles(), vec!["하나", "둘째", "셋"]);
    t.key("x");
    assert_eq!(t.titles(), vec!["하나", "셋"]);
    assert_eq!(t.cursor_title().as_deref(), Some("셋"));
    t.keys(&["d", "d"]);
    assert_eq!(t.titles(), vec!["하나"]);
    t.key("u");
    assert_eq!(t.titles(), vec!["하나", "셋"]);
    t.keys(&["g", "g"]);
    assert_eq!(t.cursor_title().as_deref(), Some("하나"));
    t.key("Shift+G");
    assert_eq!(t.cursor_title().as_deref(), Some("셋"));
    // Modes: 1 2 3. Switching away from a paused focus session asks first (P-03)
    t.key("2");
    assert!(t.c.view().confirm.is_some());
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("3");
    assert_eq!(t.c.view().mode, Mode::LongBreak);
    t.key("1");
    assert_eq!(t.c.view().mode, Mode::Focus);
    // Length of this session: - +
    t.keys(&["-", "-", "-"]);
    assert_eq!(t.c.view().remaining_ms, 22 * MIN);
    t.key("+");
    assert_eq!(t.c.view().remaining_ms, 23 * MIN);
    // r: no prompt when ready, a prompt for a running focus session
    t.key("Space");
    t.key("r");
    assert!(t.c.view().confirm.is_some());
    t.key("Esc");
    assert_eq!(t.c.view().status, Status::Running);
    // Screens: Shift+U, ",", pressing again goes back to Tasks
    t.key("Shift+U");
    assert_eq!(t.c.page(), Page::Records);
    t.key("Shift+U");
    assert_eq!(t.c.page(), Page::Tasks);
    t.key(",");
    assert_eq!(t.c.page(), Page::Settings);
    t.key(",");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn p08_vim_keys_work_while_hangul_input_is_on() {
    let mut t = T::vim();
    t.add("가");
    t.add("나");
    // With the Korean input method on (the character is a jamo and the physical key is unknown = the worst case)
    let jamo = |s: &str, shift: bool| KeyInput { text: s.into(), shift, ..Default::default() };
    t.c.key(&jamo("ㅓ", false)); // j
    t.c.key(&jamo("ㅓ", false)); // j
    assert_eq!(t.cursor_title().as_deref(), Some("나"));
    t.c.key(&jamo("ㅏ", false)); // k
    assert_eq!(t.cursor_title().as_deref(), Some("가"));
    t.c.key(&jamo("ㅌ", false)); // x
    assert_eq!(t.titles(), vec!["나"]);
    t.c.key(&jamo("ㅇ", false)); // d
    t.c.key(&jamo("ㅇ", false)); // d
    assert!(t.titles().is_empty());
    t.c.key(&jamo("ㅕ", false)); // u
    assert_eq!(t.titles(), vec!["나"]);
    assert_eq!(t.c.key(&jamo("ㅐ", false)).0, KeyOutcome::FocusAdd); // o
    t.c.key(&KeyInput { text: " ".into(), ..Default::default() });
    assert_eq!(t.c.view().status, Status::Running);
}

#[test]
fn typing_context_is_not_routed_and_escape_rules() {
    // The interface does not pass characters typed in a text field to the controller (main.slint: only Esc while typing).
    // This test checks the Esc rules.
    let mut t = T::vim();
    let id = t.add("원래");
    // Vim: Esc while editing = save (docs/behavior.md)
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "바꿈".into() });
    assert_eq!(t.titles(), vec!["바꿈"]);
    // Vim: Esc while editing with an empty title = leave without changing
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "  ".into() });
    assert_eq!(t.titles(), vec!["바꿈"]);
    assert!(t.c.view().editing.is_none());
    // Vim: Esc in the add field = add if there is text, otherwise just leave
    t.c.handle(Cmd::EscapeInput { editing: false, text: "새 일".into() });
    t.c.handle(Cmd::EscapeInput { editing: false, text: "".into() });
    assert_eq!(t.titles(), vec!["바꿈", "새 일"]);
    // Standard: Esc while editing = cancel, Esc in the add field = do not add
    t.c.handle(Cmd::SetVim(false));
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "취소될 제목".into() });
    t.c.handle(Cmd::EscapeInput { editing: false, text: "안 들어감".into() });
    assert_eq!(t.titles(), vec!["바꿈", "새 일"]);
    assert!(t.c.view().editing.is_none());
    // j, k, r, d, o typed as characters: saved in the title as they are (the keymap does not see characters in a text field)
    t.c.handle(Cmd::AddTask("jkrdo".into()));
    assert_eq!(t.titles(), vec!["바꿈", "새 일", "jkrdo"]);
    assert_eq!(t.c.view().status, Status::Ready);
}

#[test]
fn p09_escape_chain_help_confirm_page_selection_cursor() {
    let mut t = T::vim();
    let a = t.add("가");
    t.c.handle(Cmd::ClickTask(a)); // selection + cursor
    t.key("Space");
    t.key("?");
    assert!(t.c.view().help.is_some());
    // While key help is showing, other keys do nothing
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Esc");
    assert!(t.c.view().help.is_none());
    t.key("r");
    assert!(t.c.view().confirm.is_some());
    t.key("Esc");
    assert!(t.c.view().confirm.is_none());
    t.key(",");
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
    assert!(t.c.view().tasks[0].selected);
    t.key("Esc");
    assert!(!t.c.view().tasks[0].selected, "clears the selection");
    assert!(t.c.view().tasks[0].cursor);
    t.key("Esc");
    assert!(!t.c.view().tasks[0].cursor, "hides the cursor");
    assert_eq!(t.key("Esc"), KeyOutcome::Ignored);
    assert_eq!(t.c.view().status, Status::Running, "the Esc chain does not touch the timer");
    // F1 opens key help too
    t.key("F1");
    assert!(t.c.view().help.is_some());
    t.key("F1");
    assert!(t.c.view().help.is_none());
}

#[test]
fn p10_list_keys_only_on_tasks_page_and_cursor_survives_done_view() {
    let mut t = T::vim();
    t.add("가");
    t.add("나");
    t.key(",");
    assert_eq!(t.key("j"), KeyOutcome::Refocus, "on the Settings screen, j moves the settings row");
    assert_eq!(t.cursor_title(), None, "the task cursor stays as it is");
    assert_eq!(t.key("Delete"), KeyOutcome::Ignored);
    t.key("Esc");
    // Without a cursor, Enter and delete do nothing
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored);
    t.keys(&["d", "d"]);
    assert_eq!(t.titles(), vec!["가", "나"]);
    // With the completed list expanded, the cursor also goes to completed rows
    t.key("j");
    t.key("x");
    t.c.handle(Cmd::ShowDone(true));
    t.keys(&["j", "j", "j"]);
    assert_eq!(t.cursor_title().as_deref(), Some("가"));
    t.key("x"); // mark not done
    assert_eq!(t.titles(), vec!["가", "나"]);
}

// ---------------- Interface preferences, theme, closing ----------------

#[test]
fn prefs_defaults_and_persist_across_restart() {
    let mut t = T::new();
    let d = Prefs::default();
    assert_eq!(t.c.prefs(), &d);
    assert_eq!((d.theme, d.vim, d.close, d.sound_on, d.volume), (ThemePref::System, false, CloseAction::Tray, true, 70));
    t.c.handle(Cmd::SetTheme(ThemePref::Dark));
    t.c.handle(Cmd::SetVim(true));
    t.c.handle(Cmd::SetCloseAction(CloseAction::Quit));
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::Volume(-3));
    t.c.handle(Cmd::SetVoice { cue: SoundCue::FocusDone, voice: Voice::Glass });
    t.c.handle(Cmd::SetVoice { cue: SoundCue::BreakDone, voice: Voice::Beep });
    let mut t = t.reopen();
    let p = t.c.prefs().clone();
    assert_eq!((p.theme, p.vim, p.close, p.sound_on, p.volume), (ThemePref::Dark, true, CloseAction::Quit, false, 40));
    assert_eq!((p.focus_voice, p.break_voice), (Voice::Glass, Voice::Beep));
    // Volume is 0 to 100, in 10% steps
    for _ in 0..20 {
        t.c.handle(Cmd::Volume(1));
    }
    assert_eq!(t.c.prefs().volume, 100);
    for _ in 0..20 {
        t.c.handle(Cmd::Volume(-1));
    }
    assert_eq!(t.c.prefs().volume, 0);
    // Timer settings and state are not touched
    assert_eq!(t.c.view().settings, takt_core::Settings::default());
}

#[test]
fn d05_vim_is_off_in_new_files_and_unchanged_in_existing_ones() {
    // New install: off. Letter keys do nothing and standard keys work. The same after reopening
    let mut t = T::new().reopen();
    assert!(!t.c.prefs().vim);
    t.add("가");
    assert_eq!(t.key("j"), KeyOutcome::Ignored);
    assert_eq!(t.key("o"), KeyOutcome::Ignored);
    assert_eq!(t.key("Ctrl+N"), KeyOutcome::FocusAdd);
    // What was turned on or off stays as saved
    let mut t = T::vim().reopen();
    assert!(t.c.prefs().vim);
    t.c.handle(Cmd::SetVim(false));
    let mut t = t.reopen();
    assert!(!t.c.prefs().vim);
    // A file created when the default was on, whose setting was never changed (no value): stays on, also when other settings change
    t.c.service().store().conn().execute("DELETE FROM settings WHERE key = 'ui.vim'", []).unwrap();
    let mut t = t.reopen();
    assert!(t.c.prefs().vim);
    t.c.handle(Cmd::SetTheme(ThemePref::Dark));
    let t = t.reopen();
    assert!(t.c.prefs().vim);
}

#[test]
fn theme_choice_and_state_is_kept() {
    assert!(ThemePref::Dark.is_dark(false));
    assert!(!ThemePref::Light.is_dark(true));
    assert!(ThemePref::System.is_dark(true));
    assert!(!ThemePref::System.is_dark(false));
    // Changing the theme leaves the running session, tasks and selection as they are (state is preserved)
    let mut t = T::new();
    let a = t.add("가");
    t.c.handle(Cmd::ClickTask(a));
    t.c.handle(Cmd::Toggle);
    t.pass(5_000);
    let before = t.c.view();
    for th in [ThemePref::Dark, ThemePref::Light, ThemePref::System] {
        t.c.handle(Cmd::SetTheme(th));
    }
    let after = t.c.view();
    assert_eq!(
        (after.status, after.remaining_ms, after.session_target.clone()),
        (before.status, before.remaining_ms, before.session_target)
    );
    assert_eq!(after.tasks, before.tasks);
}

#[test]
fn p12_close_quits_when_set() {
    let mut t = T::new();
    assert_eq!(t.c.close_requested(), CloseOutcome::ShowHint, "the first close shows the hint (P-31)");
    assert_eq!(t.c.close_requested(), CloseOutcome::Hide);
    t.c.handle(Cmd::SetCloseAction(CloseAction::Quit));
    assert_eq!(t.c.close_requested(), CloseOutcome::Quit);
}

// ---------------- Notification sound ----------------

fn quick(t: &mut T) {
    // 1-minute focus, 1-minute short break
    t.c.handle(Cmd::SettingLength { mode: Mode::Focus, delta_min: -24 });
    t.c.handle(Cmd::SettingLength { mode: Mode::ShortBreak, delta_min: -4 });
}

#[test]
fn each_completion_plays_its_sound_once() {
    let mut t = T::new();
    quick(&mut t);
    t.c.handle(Cmd::SetVoice { cue: SoundCue::FocusDone, voice: Voice::Wood });
    t.c.handle(Cmd::SetVoice { cue: SoundCue::BreakDone, voice: Voice::Glass });
    let _ = t.c.take_sound(); // drop the sound played when choosing
    t.c.handle(Cmd::Toggle);
    t.pass(30_000);
    assert_eq!(t.c.take_sound(), None, "no sound while running (no ticking)");
    t.pass(30_000);
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: Voice::Wood, cue: SoundCue::FocusDone, volume: 70 }));
    assert_eq!(t.c.take_sound(), None, "once only");
    t.pass(5_000);
    assert_eq!(t.c.take_sound(), None);
    // Break finished
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: Voice::Glass, cue: SoundCue::BreakDone, volume: 70 }));
    assert_eq!(t.c.take_sound(), None);
}

#[test]
fn no_sound_when_off_or_volume_zero_and_one_per_catch_up() {
    let mut t = T::new();
    quick(&mut t);
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), None, "sound off");
    t.c.handle(Cmd::SetSoundOn(true));
    for _ in 0..10 {
        t.c.handle(Cmd::Volume(-1));
    }
    t.c.handle(Cmd::SwitchMode(Mode::Focus));
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), None, "volume 0");
    // When auto-start makes a focus session and a break end in one catch-up (the window was hidden and woke late),
    // there is still one sound (the last one)
    t.c.handle(Cmd::Volume(5));
    t.c.handle(Cmd::SettingAutoBreaks(true));
    t.c.handle(Cmd::SwitchMode(Mode::Focus));
    t.c.handle(Cmd::Toggle);
    t.clock.advance(150_000);
    let events = t.c.tick();
    let completions = events.iter().filter(|e| matches!(e, takt_service::Event::Completed { .. })).count();
    assert_eq!(completions, 2, "the focus session and the auto-started break end together");
    assert_eq!(t.c.take_sound().map(|s| s.cue), Some(SoundCue::BreakDone));
    assert_eq!(t.c.take_sound(), None);
}

#[test]
fn preview_plays_chosen_voice_even_when_off() {
    let mut t = T::new();
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::PreviewSound(SoundCue::BreakDone));
    let p = t.c.prefs().clone();
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: p.break_voice, cue: SoundCue::BreakDone, volume: p.volume }));
    t.c.handle(Cmd::SetVoice { cue: SoundCue::FocusDone, voice: Voice::Beep });
    assert_eq!(t.c.take_sound().map(|s| (s.voice, s.cue)), Some((Voice::Beep, SoundCue::FocusDone)), "choosing plays it at once");
}

// ---------------- Click sound of the Start and Reset buttons ----------------

#[test]
fn click_on_start_and_reset_buttons_by_mouse_and_key() {
    let mut t = T::vim();
    assert!(t.c.prefs().click_on, "on by default");
    // Start button by mouse
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), Some(ClickRequest { key: ClickKey::Start, volume: 70 }));
    assert_eq!(t.c.take_click(), None, "once only");
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start));
    assert_eq!(t.c.view().status, Status::Running, "the same action as Toggle");
    // Keys: Space (start · pause), Ctrl+R · r (reset). Resetting a running focus session plays the sound
    // even though the confirmation prompt appears.
    t.key("Space");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Start));
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start), "pressed by key, the interface shows the button as pressed");
    assert_eq!(t.c.view().status, Status::Paused);
    t.key("Ctrl+R");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Reset));
    assert!(t.c.view().confirm.is_some(), "discarding a running focus session still gets the confirmation prompt (D-16)");
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.c.take_click(), None, "the confirm button is silent");
    t.key("r");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Reset));
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Reset));
    // Start from the tray menu (Toggle) and the other buttons are silent
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.c.take_click(), None, "the tray menu is not a button press");
    assert_eq!(t.c.take_pressed(), None);
    t.c.handle(Cmd::Toggle);
    let a = t.add("가");
    t.c.handle(Cmd::SetDone(a, true));
    t.c.handle(Cmd::SwitchMode(Mode::ShortBreak));
    assert_eq!(t.c.take_click(), None, "tasks and mode tabs are silent");
}

#[test]
fn click_off_or_volume_zero_is_silent_but_button_still_works() {
    let mut t = T::new();
    t.c.handle(Cmd::SetClickOn(false));
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), None, "click sound off");
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start), "the pressed look does not depend on the sound setting");
    assert_eq!(t.c.view().status, Status::Running);
    // The click sound is separate, also when the notification sound is off (they share the volume)
    t.c.handle(Cmd::SetClickOn(true));
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::Volume(-2));
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), Some(ClickRequest { key: ClickKey::Start, volume: 50 }));
    for _ in 0..10 {
        t.c.handle(Cmd::Volume(-1));
    }
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), None, "volume 0");
    // Saved, and the same after reopening
    t.c.handle(Cmd::SetClickOn(false));
    let t = t.reopen();
    assert!(!t.c.prefs().click_on);
}

// ---------------- Floating timer and command palette ----------------

#[test]
fn float_and_palette_keys() {
    let mut t = T::vim();
    for k in ["Ctrl+Shift+F", "f"] {
        let before = t.c.float_visible();
        assert_eq!(t.key(k), KeyOutcome::Handled, "{}", k);
        assert_ne!(t.c.float_visible(), before, "{}", k);
    }
    for k in ["Ctrl+Shift+P", ":"] {
        assert_eq!(t.key(k), KeyOutcome::FocusPalette, "{}", k);
        assert!(t.c.palette_open());
        // While it is open, a key that leaks out of the text field does not touch the timer
        t.key("Space");
        assert_eq!(t.c.view().status, Status::Ready);
        t.key("Esc");
        assert!(!t.c.palette_open(), "Esc closes it");
    }
    // With Vim off, only standard keys
    t.c.handle(Cmd::SetVim(false));
    assert_eq!(t.key(":"), KeyOutcome::Ignored);
    assert_eq!(t.key("f"), KeyOutcome::Ignored);
    assert_eq!(t.key("Ctrl+Shift+P"), KeyOutcome::FocusPalette);
}
