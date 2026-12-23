//! Using the app by keyboard alone: for each screen, checks through the controller and the keymap that "this job can be
//! finished without a mouse" (without Slint, on a virtual clock and a temporary database file).
//! The rules are in docs/keyboard.md. Keyboard focus and text fields in the real window are checked by tools/test_keyboard.py.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::colors::{Target, PRESETS};
use takt_app::controller::SettingRow;
use takt_app::keymap::KeyInput;
use takt_app::prefs::{CloseAction, ThemePref};
use takt_app::update::{Manual, Release};
use takt_app::{Cmd, Controller, KeyOutcome, Page};
use takt_core::{Mode, Now, SoundCue, Status};
use takt_platform::hotkey::Combo;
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
        let dir = std::env::temp_dir().join(format!("takt-keyonly-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clock = ManualClock::new(Now { mono_ms: 1_000_000, boot_ms: 1_000_000, wall_ms: 1_797_908_400_000 });
        let c = Controller::open(&dir.join("takt.db"), clock.clone(), Options::default(), utc).unwrap();
        T { dir, clock, c }
    }

    fn vim() -> T {
        let mut t = T::new();
        t.c.handle(Cmd::SetVim(true));
        t
    }

    fn key(&mut self, name: &str) -> KeyOutcome {
        self.clock.advance(50);
        self.c.key(&input(name)).0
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

    /// Runs focus to the end `n` times (n records, all unassigned). Afterwards it is in Focus mode, ready.
    fn focuses(&mut self, n: usize) {
        for _ in 0..n {
            self.c.handle(Cmd::Toggle);
            let rem = self.c.view().remaining_ms;
            self.clock.advance(rem);
            self.c.tick();
            self.clock.advance(MIN);
            self.c.handle(Cmd::SwitchMode(Mode::Focus));
        }
    }

    fn cursor_title(&mut self) -> Option<String> {
        let v = self.c.view();
        v.tasks.iter().chain(v.done_tasks.iter()).find(|t| t.cursor).map(|t| t.title.clone())
    }

    /// Which row of the list the record with the cursor is on.
    fn record_at(&mut self) -> Option<usize> {
        self.c.view().records.iter().position(|r| r.cursor)
    }

    fn picked(&mut self) -> Option<String> {
        self.c.view().assign.and_then(|a| a.rows.into_iter().find(|r| r.picked).map(|r| r.title))
    }

    fn row(&mut self) -> SettingRow {
        self.c.view().setting.expect("the Settings screen").row
    }

    /// Goes to that row on the Settings screen using keys.
    fn goto(&mut self, row: SettingRow) {
        self.key("Home");
        for _ in 0..40 {
            if self.row() == row {
                return;
            }
            self.key("↓");
        }
        panic!("could not reach row {:?}", row);
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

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
        "Tab" => "\t".into(),
        "↑" => "\u{F700}".into(),
        "↓" => "\u{F701}".into(),
        "←" => "\u{F702}".into(),
        "→" => "\u{F703}".into(),
        "F1" => "\u{F704}".into(),
        "F2" => "\u{F705}".into(),
        "Home" => "\u{F729}".into(),
        "End" => "\u{F72B}".into(),
        other => {
            let c = other.chars().next().unwrap();
            if c.is_ascii_alphabetic() && other.len() == 1 {
                k.physical = Some(c.to_ascii_lowercase());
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

// ---------------- Left/right for areas, digits for modes ----------------

#[test]
fn arrows_move_between_areas_and_digits_pick_the_mode() {
    let mut t = T::new(); // Vim is off: standard keys only
    t.focuses(1);
    // Digits 1 2 3: focus, short break, long break
    t.key("2");
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("3");
    assert_eq!(t.c.view().mode, Mode::LongBreak);
    t.key("1");
    assert_eq!(t.c.view().mode, Mode::Focus);
    assert_eq!(t.key("1"), KeyOutcome::Handled, "pressing the current mode again changes nothing");
    // Left/right: Tasks → unassigned → all records. Stops at the end and does not touch the mode
    let area = |t: &mut T| (t.c.page(), t.c.view().unassigned_only);
    assert_eq!(t.key("←"), KeyOutcome::Handled);
    assert_eq!(t.c.page(), Page::Tasks);
    assert_eq!(t.key("→"), KeyOutcome::Refocus);
    assert_eq!(area(&mut t), (Page::Records, true));
    t.key("→");
    assert_eq!(area(&mut t), (Page::Records, false));
    assert_eq!(t.key("→"), KeyOutcome::Handled);
    assert_eq!(area(&mut t), (Page::Records, false));
    // Timer keys work the same on the History screen (the timer is visible)
    t.key("2");
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Space");
    t.key("←");
    assert_eq!(area(&mut t), (Page::Records, true));
    t.key("←");
    assert_eq!(t.c.page(), Page::Tasks);
    assert_eq!(t.c.view().mode, Mode::ShortBreak, "left/right does not change the mode");
    // The key that opens the History screen goes to the area viewed last
    t.key("Ctrl+U");
    assert_eq!(area(&mut t), (Page::Records, true));
    assert_eq!(t.record_at(), Some(0), "on entering, the cursor is on the first record");
    // Vim: h l
    t.c.handle(Cmd::SetVim(true));
    t.key("l");
    assert_eq!(area(&mut t), (Page::Records, false));
    t.keys(&["h", "h"]);
    assert_eq!(t.c.page(), Page::Tasks);
}

// ---------------- History: assigning unassigned records to a task ----------------

#[test]
fn unassigned_records_can_be_assigned_with_keys_only() {
    let mut t = T::new();
    t.add("가");
    t.add("나");
    t.focuses(3);
    // →: the unassigned area. The cursor is on the first record
    t.key("→");
    let v = t.c.view();
    assert_eq!((v.page, v.unassigned_only, v.records.len(), v.unassigned_count), (Page::Records, true, 3, 3));
    assert_eq!(t.record_at(), Some(0));
    t.key("↓");
    assert_eq!(t.record_at(), Some(1));
    let second = t.c.view().records[1].id;
    // Enter: choose the task to assign to. Starts at the first task
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    let a = t.c.view().assign.expect("the task chooser");
    assert_eq!(a.record, second);
    assert_eq!(a.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["가", "나"]);
    assert_eq!(t.picked().as_deref(), Some("가"));
    // While choosing, other keys are not handled
    t.keys(&["Space", "→", "2", "Ctrl+,"]);
    let v = t.c.view();
    assert_eq!((v.status, v.mode, v.page, v.unassigned_only), (Status::Ready, Mode::Focus, Page::Records, true));
    assert!(v.assign.is_some());
    // ↓ ↑ to choose (stops at the end), Enter to assign
    t.keys(&["↓", "↓"]);
    assert_eq!(t.picked().as_deref(), Some("나"));
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    let v = t.c.view();
    assert!(v.assign.is_none());
    assert_eq!((v.unassigned_count, v.records.len()), (2, 2), "an assigned record leaves the unassigned list");
    assert_eq!(v.tasks.iter().find(|x| x.title == "나").unwrap().count, 1);
    assert_eq!(t.record_at(), Some(1), "the cursor moves to the next record");
    // Enter again: starts at the task just assigned to (assigning to the same task several times in a row)
    t.key("Enter");
    assert_eq!(t.picked().as_deref(), Some("나"));
    t.key("Home");
    assert_eq!(t.picked().as_deref(), Some("가"));
    t.key("End");
    assert_eq!(t.picked().as_deref(), Some("나"));
    t.key("Enter");
    assert_eq!(t.c.view().tasks.iter().find(|x| x.title == "나").unwrap().count, 2);
    assert_eq!((t.c.view().unassigned_count, t.record_at()), (1, Some(0)), "assigning the last row moves the cursor to the row before");
    // Esc: closes only the chooser (the screen stays)
    t.key("Enter");
    assert_eq!(t.key("Esc"), KeyOutcome::Refocus);
    assert!(t.c.view().assign.is_none());
    assert_eq!(t.c.page(), Page::Records);
    // →: all records. For an assigned record, "Unassign" is at the very end of the list
    t.key("→");
    assert_eq!(t.c.view().records.len(), 3);
    t.key("End");
    assert_eq!(t.record_at(), Some(2));
    t.key("Enter");
    let a = t.c.view().assign.unwrap();
    assert_eq!(a.rows.iter().map(|r| (r.title.as_str(), r.unassign)).collect::<Vec<_>>(), vec![("가", false), ("나", false), ("할당 해제", true)]);
    assert_eq!(t.picked().as_deref(), Some("나"), "starts at the task it is assigned to now");
    t.keys(&["End", "Enter"]);
    assert_eq!(t.c.view().unassigned_count, 2);
    assert_eq!(t.record_at(), Some(2), "in the full list the row stays, so the cursor stays too");
    // Delete: delete the record, Ctrl+Z to undo
    assert_eq!(t.key("Delete"), KeyOutcome::Refocus);
    let v = t.c.view();
    assert_eq!((v.records.len(), v.undo.is_some()), (2, true));
    assert_eq!(t.record_at(), Some(1));
    t.key("Ctrl+Z");
    assert_eq!(t.c.view().records.len(), 3);
    // Esc: back to the Tasks screen
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn records_with_vim_keys_and_empty_lists() {
    let mut t = T::vim();
    // With no records and no tasks: keys break nothing
    t.key("l");
    assert_eq!((t.c.page(), t.record_at()), (Page::Records, None));
    assert_eq!(t.key("j"), KeyOutcome::Handled);
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored);
    t.keys(&["d", "d"]);
    t.key("h");
    t.focuses(2);
    t.key("l");
    // With no tasks at all, the chooser list is empty and Enter only closes it
    t.key("Enter");
    assert_eq!(t.c.view().assign.map(|a| a.rows.len()), Some(0));
    t.key("Enter");
    assert!(t.c.view().assign.is_none());
    assert_eq!(t.c.view().unassigned_count, 2);
    t.c.handle(Cmd::AddTask("가".into()));
    // j k gg G, Enter, dd, u
    t.key("j");
    assert_eq!(t.record_at(), Some(1));
    t.key("k");
    assert_eq!(t.record_at(), Some(0));
    t.key("Shift+G");
    assert_eq!(t.record_at(), Some(1));
    t.keys(&["g", "g"]);
    assert_eq!(t.record_at(), Some(0));
    t.keys(&["Enter", "Enter"]);
    assert_eq!(t.c.view().unassigned_count, 1);
    t.keys(&["d", "d"]);
    assert_eq!(t.c.view().records.len(), 0);
    t.key("u");
    assert_eq!((t.c.view().records.len(), t.record_at()), (1, Some(0)));
    // A chooser opened with the mouse is used with the same keys
    let id = t.c.view().records[0].id;
    t.c.handle(Cmd::AssignOpen(id));
    t.key("Enter");
    assert_eq!(t.c.view().unassigned_count, 0);
}

// ---------------- Confirmation prompt ----------------

#[test]
fn confirm_buttons_are_chosen_with_keys() {
    let mut t = T::new();
    t.add("가");
    t.key("Space");
    t.key("Ctrl+R");
    let v = t.c.view();
    assert!(v.confirm.is_some());
    assert!(!v.confirm_discard, "the prompt starts on the safe side (Keep going)");
    // Left/right and Tab: move between the two buttons
    assert_eq!(t.key("→"), KeyOutcome::Handled);
    assert!(t.c.view().confirm_discard);
    t.key("←");
    assert!(!t.c.view().confirm_discard);
    t.key("Tab");
    assert!(t.c.view().confirm_discard);
    t.key("Shift+Tab");
    assert!(!t.c.view().confirm_discard);
    // Until the prompt is answered, other keys do not cut in
    for k in ["1", "3", "↓", "Ctrl+U", "Ctrl+,", "F1", "Ctrl+N", "Delete"] {
        assert_eq!(t.key(k), KeyOutcome::Handled, "{}", k);
    }
    let v = t.c.view();
    assert_eq!((v.confirm.is_some(), v.page, v.help.is_some(), v.mode, v.status), (true, Page::Tasks, false, Mode::Focus, Status::Running));
    assert_eq!(t.cursor_title(), None);
    // Enter · Space: the chosen button. Keep going discards nothing
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    t.key("Ctrl+R");
    t.key("Space");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    // → Enter: Discard
    t.keys(&["Ctrl+R", "→", "Enter"]);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Ready));
    // Asking again starts from Keep going again. Letter keys: n Keep going, y Discard
    t.key("Space");
    t.key("3");
    assert!(t.c.view().confirm.is_some() && !t.c.view().confirm_discard);
    t.key("n");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().mode, t.c.view().status), (false, Mode::Focus, Status::Running));
    t.keys(&["3", "y"]);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().mode), (false, Mode::LongBreak));
    // With Hangul input on, y (ㅛ) and n (ㅜ) also work by the key in the same position
    t.keys(&["1", "Space", "Ctrl+R"]);
    t.c.key(&KeyInput { text: "ㅜ".into(), ..Default::default() });
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    t.key("Ctrl+R");
    t.c.key(&KeyInput { text: "ㅛ".into(), ..Default::default() });
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Ready));
    // While Vim is off, h l do not move between the buttons. They do when it is on
    t.keys(&["Space", "Ctrl+R", "l"]);
    assert!(!t.c.view().confirm_discard);
    t.key("Esc");
    t.c.handle(Cmd::SetVim(true));
    t.keys(&["r", "l"]);
    assert!(t.c.view().confirm_discard);
    t.key("h");
    assert!(!t.c.view().confirm_discard);
    t.key("Esc");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running), "Esc always means Keep going");
}

// ---------------- Settings ----------------

#[test]
fn settings_can_be_changed_with_keys_only() {
    use SettingRow::*;
    let mut t = T::new();
    t.key("Ctrl+,");
    assert_eq!(t.row(), FocusLen);
    // ↓ passes through every row in order (settings this run cannot manage are absent: Do not disturb, start with Windows, Discord,
    // update notice; and the combination of the key that works everywhere, because that key is off)
    let mut seen = vec![t.row()];
    loop {
        assert_eq!(t.key("↓"), KeyOutcome::Refocus);
        if t.row() == *seen.last().unwrap() {
            break;
        }
        seen.push(t.row());
    }
    assert_eq!(
        seen,
        vec![
            FocusLen, ShortLen, LongLen, Interval, AutoBreaks, AutoFocus, Theme, Lang, Vim, Hotkey, CloseQuits, Float, FloatAuto, SoundOn, Volume,
            FocusVoice, BreakVoice, Click, ColorTarget, ColorPreset, ColorValue, ColorReset, About
        ]
    );
    t.key("Home");
    assert_eq!(t.row(), FocusLen);
    t.key("End");
    assert_eq!(t.row(), About);
    // Numbers: ←→ and − +
    t.goto(FocusLen);
    t.keys(&["→", "→", "←"]);
    assert_eq!(t.c.view().settings.focus_ms, 26 * MIN);
    t.keys(&["-", "-", "+"]);
    assert_eq!(t.c.view().settings.focus_ms, 25 * MIN);
    t.goto(Interval);
    t.key("←");
    assert_eq!(t.c.view().settings.long_break_interval, 3);
    // On/off: Enter · Space flip it, ← turns it off, → turns it on
    t.goto(AutoBreaks);
    t.key("Enter");
    assert!(t.c.view().settings.auto_start_breaks);
    t.key("Space");
    assert!(!t.c.view().settings.auto_start_breaks);
    assert_eq!(t.c.view().status, Status::Ready, "Space on the Settings screen does not start the timer");
    t.keys(&["→", "→"]);
    assert!(t.c.view().settings.auto_start_breaks);
    t.key("←");
    assert!(!t.c.view().settings.auto_start_breaks);
    // Lists: theme (stops at the end), language (wraps around)
    t.goto(Theme);
    t.key("→");
    assert_eq!(t.c.prefs().theme, ThemePref::Light);
    t.keys(&["→", "→"]);
    assert_eq!(t.c.prefs().theme, ThemePref::Dark);
    t.keys(&["←", "←", "←"]);
    assert_eq!(t.c.prefs().theme, ThemePref::System);
    t.goto(Lang);
    t.key("→");
    assert_eq!(t.c.prefs().lang, Some(takt_core::Lang::Ko));
    t.key("←");
    assert_eq!(t.c.prefs().lang, None);
    // With Vim on, j k h l work in Settings too
    t.goto(Vim);
    t.key("Enter");
    assert!(t.c.prefs().vim);
    t.key("j");
    assert_eq!(t.row(), Hotkey);
    t.key("j");
    assert_eq!(t.row(), CloseQuits);
    t.key("l");
    assert_eq!(t.c.prefs().close, CloseAction::Quit);
    t.key("h");
    assert_eq!(t.c.prefs().close, CloseAction::Tray);
    t.keys(&["k", "k"]);
    t.key("h");
    assert!(!t.c.prefs().vim);
    assert_eq!(t.key("j"), KeyOutcome::Ignored);
    t.goto(Float);
    t.key("Enter");
    assert!(t.c.float_visible());
    t.key("←");
    assert!(!t.c.float_visible());
    // Sound: volume, voice (a change plays it at once), Enter is Play
    t.goto(Volume);
    t.key("←");
    assert_eq!(t.c.prefs().volume, 60);
    t.goto(FocusVoice);
    let before = t.c.prefs().focus_voice;
    t.c.take_sound();
    t.key("→");
    assert_ne!(t.c.prefs().focus_voice, before);
    assert_eq!(t.c.take_sound().map(|s| s.cue), Some(SoundCue::FocusDone));
    t.key("Enter");
    assert_eq!(t.c.take_sound().map(|s| (s.cue, s.voice)), Some((SoundCue::FocusDone, t.c.prefs().focus_voice)));
    // Color: choose the target → choose a swatch → Enter
    t.goto(ColorTarget);
    t.keys(&["→", "→"]);
    assert_eq!(t.c.view().setting.unwrap().color_target, Target::LongBreak);
    t.key("↓");
    t.keys(&["→", "→", "→", "←"]);
    assert_eq!(t.c.view().setting.unwrap().preset, 2);
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), None, "moving alone changes nothing");
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), Some(PRESETS[2].1));
    // Color code row: two buttons (enter a code, reset only this color to the default)
    t.key("↓");
    assert_eq!(t.row(), ColorValue);
    assert_eq!(t.key("Enter"), KeyOutcome::FocusColor, "Enter goes into the color code field");
    t.key("→");
    assert_eq!(t.c.view().setting.unwrap().button, 1);
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), None);
    t.c.handle(Cmd::SetColorText { target: Target::Accent, text: "#336699".into() });
    t.goto(ColorReset);
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::Accent), None);
    // Timer keys are not handled on the Settings screen (so that the covered timer does not change unnoticed)
    for k in ["1", "2", "3", "Ctrl+R"] {
        assert_eq!(t.key(k), KeyOutcome::Ignored, "{}", k);
    }
    assert_eq!(t.c.view().mode, Mode::Focus);
    // To the About screen, back with Esc
    t.goto(About);
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    assert_eq!(t.c.page(), Page::About);
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
    // Opening it again lands on the row viewed last
    t.key("Ctrl+,");
    assert_eq!(t.row(), About);
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn settings_rows_follow_what_this_run_can_change() {
    use SettingRow::*;
    let mut t = T::new();
    t.c.set_discord_known(true);
    t.c.set_dnd_known(true);
    t.c.enable_updates(0);
    t.key("Ctrl+,");
    let mut seen = vec![t.row()];
    for _ in 0..40 {
        t.key("↓");
        if t.row() != *seen.last().unwrap() {
            seen.push(t.row());
        }
    }
    assert!(seen.windows(2).any(|w| w == [FloatAuto, Discord]), "{:?}", seen);
    assert!(seen.windows(3).any(|w| w == [AutoFocus, Dnd, Theme]), "{:?}", seen);
    t.goto(Dnd);
    t.key("Enter");
    assert!(t.c.prefs().dnd_on);
    t.key("←");
    assert!(!t.c.prefs().dnd_on);
    assert!(seen.ends_with(&[ColorReset, UpdateCheck, UpdateNow, About]), "{:?}", seen);
    assert!(!seen.contains(&Autostart) && !seen.contains(&UpdateFound));
    t.goto(Discord);
    t.key("Enter");
    assert!(t.c.prefs().discord_on);
    t.goto(UpdateCheck);
    t.key("←");
    assert!(!t.c.prefs().update_on);
    t.key("→");
    assert!(t.c.prefs().update_on);
    t.goto(UpdateNow);
    t.key("Enter");
    assert_eq!(t.c.view().update.unwrap().manual, Manual::Checking);
    // With an update notice, its row is at the very top: two buttons (Open release page, Skip this version)
    t.c.update_finished(Release::parse("v99.0.0"));
    assert!(t.c.view().update.unwrap().found.is_some());
    t.key("Home");
    assert_eq!(t.row(), UpdateFound);
    assert_eq!(t.key("Enter"), KeyOutcome::OpenRelease);
    t.key("→");
    assert_eq!(t.c.view().setting.unwrap().button, 1);
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus, "the row disappears, so keyboard focus moves");
    assert!(t.c.view().update.unwrap().found.is_none(), "skipped");
    assert_eq!(t.row(), FocusLen, "when that row disappears the cursor goes to the next row");
}

// ---------------- The "Show completed tasks" button in the task list, scrolling long screens ----------------

#[test]
fn done_tasks_button_is_reachable_with_arrows() {
    let mut t = T::new();
    t.add("가");
    t.add("나");
    t.key("↓");
    t.key("Ctrl+Enter"); // the first task is completed, the cursor is on the second
    assert_eq!(t.cursor_title().as_deref(), Some("나"));
    t.key("↓");
    assert!(t.c.view().done_toggle_cursor, "below the last task is the button that expands the completed tasks");
    assert_eq!(t.cursor_title(), None);
    // On the button, task keys do nothing
    for k in ["Delete", "F2", "Ctrl+Enter", "Alt+↑"] {
        assert_eq!(t.key(k), KeyOutcome::Ignored, "{}", k);
    }
    t.key("Enter");
    assert!(t.c.view().show_done && t.c.view().done_toggle_cursor);
    t.keys(&["↓", "↓"]);
    assert_eq!(t.cursor_title().as_deref(), Some("가"));
    t.key("End");
    assert_eq!(t.cursor_title().as_deref(), Some("가"));
    t.key("↑");
    assert!(t.c.view().done_toggle_cursor);
    t.key("Enter");
    assert!(!t.c.view().show_done);
    t.key("End");
    assert_eq!(t.cursor_title().as_deref(), Some("나"), "End is the last task (not the button)");
    // After a delete the cursor goes to a remaining task, not the button (no cursor if there is none)
    t.key("Delete");
    assert!(!t.c.view().done_toggle_cursor);
    assert_eq!(t.cursor_title(), None);
}

#[test]
fn long_pages_scroll_with_keys() {
    let mut t = T::vim();
    t.key("F1");
    assert_eq!(t.key("↓"), KeyOutcome::Scroll(1));
    assert_eq!(t.key("k"), KeyOutcome::Scroll(-1));
    assert_eq!(t.key("End"), KeyOutcome::Scroll(10_000));
    t.keys(&["g", "g"]);
    assert_eq!(t.key("Space"), KeyOutcome::Handled);
    assert_eq!(t.c.view().status, Status::Ready);
    t.key("Esc");
    assert!(t.c.view().help.is_none());
    t.c.handle(Cmd::Page(Page::About));
    assert_eq!(t.key("j"), KeyOutcome::Scroll(1));
    assert_eq!(t.key("Home"), KeyOutcome::Scroll(-10_000));
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored, "buttons are reached with Tab and then pressed");
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn the_key_for_every_program_is_chosen_with_keys_only() {
    use SettingRow::*;
    let default = Combo::default();
    let mut t = T::new();
    assert_eq!(t.c.hotkey_want(), None, "off by default");
    t.key("Ctrl+,");
    t.goto(Hotkey);
    t.key("Enter");
    assert_eq!(t.c.hotkey_want(), Some(default));
    t.key("↓");
    assert_eq!(t.row(), HotkeyKeys, "the combination appears below");
    // Choosing: the old one is let go so that it can be pressed too, and other keys do nothing
    t.key("Enter");
    assert!(t.c.view().hotkey_choosing);
    assert_eq!(t.c.hotkey_want(), None);
    t.keys(&["↓", "1", "Ctrl+R", "Space"]);
    assert_eq!((t.row(), t.c.view().hotkey_choosing, t.c.view().status), (HotkeyKeys, true, Status::Ready));
    t.key("Esc");
    assert_eq!((t.c.page(), t.c.hotkey_want()), (Page::Settings, Some(default)), "Esc only stops choosing");
    t.key("Enter");
    let new = Combo::parse("Ctrl+Alt+P").unwrap();
    t.c.handle(Cmd::SetHotkey(new)); // the window sends this when the keys are pressed
    assert_eq!((t.c.hotkey_want(), t.c.view().hotkey_choosing), (Some(new), false));
    // Leaving in any other way stops choosing as well
    for leave in [Cmd::Page(Page::Tasks), Cmd::SettingCursor(Vim), Cmd::ChooseHotkey(false), Cmd::Help(true)] {
        t.c.handle(Cmd::Page(Page::Settings));
        t.c.handle(Cmd::ChooseHotkey(true));
        assert!(t.c.view().hotkey_choosing);
        t.c.handle(leave.clone());
        assert!(!t.c.view().hotkey_choosing, "{:?}", leave);
        t.c.handle(Cmd::Help(false));
    }
    // It is in the list of keys, and only while it is on
    let listed = |t: &mut T| {
        t.c.handle(Cmd::Help(true));
        let rows = t.c.view().help.unwrap();
        t.c.handle(Cmd::Help(false));
        rows.iter().any(|r| r.standard == "Ctrl+Alt+P")
    };
    assert!(listed(&mut t));
    t.c.set_hotkey_failed(true);
    assert!(t.c.view().hotkey_failed);
    t.c.handle(Cmd::Page(Page::Settings));
    t.goto(Hotkey);
    t.key("←");
    assert_eq!((t.c.hotkey_want(), t.c.view().hotkey_failed), (None, false));
    assert!(!listed(&mut t));
    assert!(!t.c.prefs().hotkey_on && t.c.prefs().hotkey == new, "the combination is kept for next time");
}
