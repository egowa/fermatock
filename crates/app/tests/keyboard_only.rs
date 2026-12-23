//! 키보드만으로 쓰기: 화면마다 "마우스 없이 이 일을 끝낼 수 있다"를 controller와 keymap으로 본다(Slint 없이, 가상 시계와 임시 저장 파일).
//! 규칙은 docs/15-keyboard-only.md. 실제 창에서의 포커스와 입력 칸은 tools/test_keyboard.py가 본다.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use takt_app::colors::{Target, PRESETS};
use takt_app::controller::SettingRow;
use takt_app::keymap::KeyInput;
use takt_app::prefs::{CloseAction, ThemePref};
use takt_app::update::{Manual, Release};
use takt_app::{Cmd, Controller, KeyOutcome, Page};
use takt_core::{Mode, Now, SoundCue, Status};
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

    /// 집중을 끝까지 `n`번(기록 n개, 모두 미할당). 끝나면 집중 모드의 준비 상태다.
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

    /// 커서가 있는 기록이 목록의 몇째 줄인지.
    fn record_at(&mut self) -> Option<usize> {
        self.c.view().records.iter().position(|r| r.cursor)
    }

    fn picked(&mut self) -> Option<String> {
        self.c.view().assign.and_then(|a| a.rows.into_iter().find(|r| r.picked).map(|r| r.title))
    }

    fn row(&mut self) -> SettingRow {
        self.c.view().setting.expect("설정 화면").row
    }

    /// 설정 화면에서 그 줄까지 키로 간다.
    fn goto(&mut self, row: SettingRow) {
        self.key("Home");
        for _ in 0..40 {
            if self.row() == row {
                return;
            }
            self.key("↓");
        }
        panic!("{:?} 줄에 가지 못함", row);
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

// ---------------- 좌우는 영역, 숫자는 모드 ----------------

#[test]
fn arrows_move_between_areas_and_digits_pick_the_mode() {
    let mut t = T::new(); // Vim은 꺼져 있다: 표준 키만으로
    t.focuses(1);
    // 숫자 1 2 3: 집중, 짧은 휴식, 긴 휴식
    t.key("2");
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("3");
    assert_eq!(t.c.view().mode, Mode::LongBreak);
    t.key("1");
    assert_eq!(t.c.view().mode, Mode::Focus);
    assert_eq!(t.key("1"), KeyOutcome::Handled, "지금 모드를 다시 누르면 그대로");
    // 좌우: 할 일 → 미할당 → 전체 기록. 끝에서 멈추고 모드는 건드리지 않는다
    let area = |t: &mut T| (t.c.page(), t.c.view().unassigned_only);
    assert_eq!(t.key("←"), KeyOutcome::Handled);
    assert_eq!(t.c.page(), Page::Tasks);
    assert_eq!(t.key("→"), KeyOutcome::Refocus);
    assert_eq!(area(&mut t), (Page::Records, true));
    t.key("→");
    assert_eq!(area(&mut t), (Page::Records, false));
    assert_eq!(t.key("→"), KeyOutcome::Handled);
    assert_eq!(area(&mut t), (Page::Records, false));
    // 기록 화면에서도 타이머 키는 그대로다(타이머가 보인다)
    t.key("2");
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Space");
    t.key("←");
    assert_eq!(area(&mut t), (Page::Records, true));
    t.key("←");
    assert_eq!(t.c.page(), Page::Tasks);
    assert_eq!(t.c.view().mode, Mode::ShortBreak, "좌우는 모드를 바꾸지 않는다");
    // 기록 화면을 여는 키는 마지막에 보던 영역으로
    t.key("Ctrl+U");
    assert_eq!(area(&mut t), (Page::Records, true));
    assert_eq!(t.record_at(), Some(0), "들어서면 첫 기록에 커서가 있다");
    // Vim: h l
    t.c.handle(Cmd::SetVim(true));
    t.key("l");
    assert_eq!(area(&mut t), (Page::Records, false));
    t.keys(&["h", "h"]);
    assert_eq!(t.c.page(), Page::Tasks);
}

// ---------------- 기록: 미할당 기록을 할 일에 붙이기 ----------------

#[test]
fn unassigned_records_can_be_assigned_with_keys_only() {
    let mut t = T::new();
    t.add("가");
    t.add("나");
    t.focuses(3);
    // →: 미할당 영역. 첫 기록에 커서
    t.key("→");
    let v = t.c.view();
    assert_eq!((v.page, v.unassigned_only, v.records.len(), v.unassigned_count), (Page::Records, true, 3, 3));
    assert_eq!(t.record_at(), Some(0));
    t.key("↓");
    assert_eq!(t.record_at(), Some(1));
    let second = t.c.view().records[1].id;
    // Enter: 붙일 할 일 고르기. 첫 할 일에서 시작
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    let a = t.c.view().assign.expect("고르기 목록");
    assert_eq!(a.record, second);
    assert_eq!(a.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["가", "나"]);
    assert_eq!(t.picked().as_deref(), Some("가"));
    // 고르는 동안 다른 키는 듣지 않는다
    t.keys(&["Space", "→", "2", "Ctrl+,"]);
    let v = t.c.view();
    assert_eq!((v.status, v.mode, v.page, v.unassigned_only), (Status::Ready, Mode::Focus, Page::Records, true));
    assert!(v.assign.is_some());
    // ↓ ↑로 고르고(끝에서 멈춤) Enter로 붙인다
    t.keys(&["↓", "↓"]);
    assert_eq!(t.picked().as_deref(), Some("나"));
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    let v = t.c.view();
    assert!(v.assign.is_none());
    assert_eq!((v.unassigned_count, v.records.len()), (2, 2), "붙인 기록은 미할당 목록에서 빠진다");
    assert_eq!(v.tasks.iter().find(|x| x.title == "나").unwrap().count, 1);
    assert_eq!(t.record_at(), Some(1), "커서는 다음 기록으로");
    // 다시 Enter: 방금 붙인 할 일에서 시작한다(같은 할 일에 잇달아 붙이기)
    t.key("Enter");
    assert_eq!(t.picked().as_deref(), Some("나"));
    t.key("Home");
    assert_eq!(t.picked().as_deref(), Some("가"));
    t.key("End");
    assert_eq!(t.picked().as_deref(), Some("나"));
    t.key("Enter");
    assert_eq!(t.c.view().tasks.iter().find(|x| x.title == "나").unwrap().count, 2);
    assert_eq!((t.c.view().unassigned_count, t.record_at()), (1, Some(0)), "마지막 줄을 붙이면 커서는 앞 줄로");
    // Esc: 고르기만 닫는다(화면은 그대로)
    t.key("Enter");
    assert_eq!(t.key("Esc"), KeyOutcome::Refocus);
    assert!(t.c.view().assign.is_none());
    assert_eq!(t.c.page(), Page::Records);
    // →: 전체 기록. 붙어 있는 기록은 목록 맨 끝에 "할당 해제"
    t.key("→");
    assert_eq!(t.c.view().records.len(), 3);
    t.key("End");
    assert_eq!(t.record_at(), Some(2));
    t.key("Enter");
    let a = t.c.view().assign.unwrap();
    assert_eq!(a.rows.iter().map(|r| (r.title.as_str(), r.unassign)).collect::<Vec<_>>(), vec![("가", false), ("나", false), ("할당 해제", true)]);
    assert_eq!(t.picked().as_deref(), Some("나"), "지금 붙어 있는 할 일에서 시작");
    t.keys(&["End", "Enter"]);
    assert_eq!(t.c.view().unassigned_count, 2);
    assert_eq!(t.record_at(), Some(2), "전체 목록에서는 줄이 남으므로 커서도 그대로");
    // Delete: 기록 지우기, Ctrl+Z로 되돌리기
    assert_eq!(t.key("Delete"), KeyOutcome::Refocus);
    let v = t.c.view();
    assert_eq!((v.records.len(), v.undo.is_some()), (2, true));
    assert_eq!(t.record_at(), Some(1));
    t.key("Ctrl+Z");
    assert_eq!(t.c.view().records.len(), 3);
    // Esc: 할 일 화면으로
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn records_with_vim_keys_and_empty_lists() {
    let mut t = T::vim();
    // 기록도 할 일도 없을 때: 키가 아무것도 망가뜨리지 않는다
    t.key("l");
    assert_eq!((t.c.page(), t.record_at()), (Page::Records, None));
    assert_eq!(t.key("j"), KeyOutcome::Handled);
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored);
    t.keys(&["d", "d"]);
    t.key("h");
    t.focuses(2);
    t.key("l");
    // 할 일이 하나도 없으면 고르기 목록은 비어 있고 Enter는 닫기만 한다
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
    // 마우스로 연 고르기 목록도 같은 키로 고른다
    let id = t.c.view().records[0].id;
    t.c.handle(Cmd::AssignOpen(id));
    t.key("Enter");
    assert_eq!(t.c.view().unassigned_count, 0);
}

// ---------------- 확인 질문 ----------------

#[test]
fn confirm_buttons_are_chosen_with_keys() {
    let mut t = T::new();
    t.add("가");
    t.key("Space");
    t.key("Ctrl+R");
    let v = t.c.view();
    assert!(v.confirm.is_some());
    assert!(!v.confirm_discard, "물을 때는 안전한 쪽(계속하기)");
    // 좌우와 Tab: 두 단추 사이를 오간다
    assert_eq!(t.key("→"), KeyOutcome::Handled);
    assert!(t.c.view().confirm_discard);
    t.key("←");
    assert!(!t.c.view().confirm_discard);
    t.key("Tab");
    assert!(t.c.view().confirm_discard);
    t.key("Shift+Tab");
    assert!(!t.c.view().confirm_discard);
    // 질문에 답하기 전에는 다른 키가 끼어들지 않는다
    for k in ["1", "3", "↓", "Ctrl+U", "Ctrl+,", "F1", "Ctrl+N", "Delete"] {
        assert_eq!(t.key(k), KeyOutcome::Handled, "{}", k);
    }
    let v = t.c.view();
    assert_eq!((v.confirm.is_some(), v.page, v.help.is_some(), v.mode, v.status), (true, Page::Tasks, false, Mode::Focus, Status::Running));
    assert_eq!(t.cursor_title(), None);
    // Enter·Space: 고른 단추. 계속하기면 버리지 않는다
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    t.key("Ctrl+R");
    t.key("Space");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    // → Enter: 버리기
    t.keys(&["Ctrl+R", "→", "Enter"]);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Ready));
    // 다시 물으면 다시 계속하기부터. 글자 키: n 계속하기, y 버리기
    t.key("Space");
    t.key("3");
    assert!(t.c.view().confirm.is_some() && !t.c.view().confirm_discard);
    t.key("n");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().mode, t.c.view().status), (false, Mode::Focus, Status::Running));
    t.keys(&["3", "y"]);
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().mode), (false, Mode::LongBreak));
    // 한글 입력 상태의 y(ㅛ) n(ㅜ)도 같은 자리의 키로
    t.keys(&["1", "Space", "Ctrl+R"]);
    t.c.key(&KeyInput { text: "ㅜ".into(), ..Default::default() });
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running));
    t.key("Ctrl+R");
    t.c.key(&KeyInput { text: "ㅛ".into(), ..Default::default() });
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Ready));
    // Vim을 끈 동안 h l은 단추를 옮기지 않는다. 켜면 옮긴다
    t.keys(&["Space", "Ctrl+R", "l"]);
    assert!(!t.c.view().confirm_discard);
    t.key("Esc");
    t.c.handle(Cmd::SetVim(true));
    t.keys(&["r", "l"]);
    assert!(t.c.view().confirm_discard);
    t.key("h");
    assert!(!t.c.view().confirm_discard);
    t.key("Esc");
    assert_eq!((t.c.view().confirm.is_some(), t.c.view().status), (false, Status::Running), "Esc는 언제나 계속하기");
}

// ---------------- 설정 ----------------

#[test]
fn settings_can_be_changed_with_keys_only() {
    use SettingRow::*;
    let mut t = T::new();
    t.key("Ctrl+,");
    assert_eq!(t.row(), FocusLen);
    // ↓로 모든 줄을 차례로 지난다(이 실행에서 다룰 수 없는 설정은 없다: 자동 실행, Discord, 새 버전)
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
            FocusLen, ShortLen, LongLen, Interval, AutoBreaks, AutoFocus, Theme, Lang, Vim, CloseQuits, Float, FloatAuto, SoundOn, Volume, FocusVoice,
            BreakVoice, Click, ColorTarget, ColorPreset, ColorValue, ColorReset, About
        ]
    );
    t.key("Home");
    assert_eq!(t.row(), FocusLen);
    t.key("End");
    assert_eq!(t.row(), About);
    // 숫자: ←→와 − +
    t.goto(FocusLen);
    t.keys(&["→", "→", "←"]);
    assert_eq!(t.c.view().settings.focus_ms, 26 * MIN);
    t.keys(&["-", "-", "+"]);
    assert_eq!(t.c.view().settings.focus_ms, 25 * MIN);
    t.goto(Interval);
    t.key("←");
    assert_eq!(t.c.view().settings.long_break_interval, 3);
    // 켜고 끄기: Enter·Space는 뒤집고, ←는 끄기, →는 켜기
    t.goto(AutoBreaks);
    t.key("Enter");
    assert!(t.c.view().settings.auto_start_breaks);
    t.key("Space");
    assert!(!t.c.view().settings.auto_start_breaks);
    assert_eq!(t.c.view().status, Status::Ready, "설정 화면의 Space는 타이머를 시작하지 않는다");
    t.keys(&["→", "→"]);
    assert!(t.c.view().settings.auto_start_breaks);
    t.key("←");
    assert!(!t.c.view().settings.auto_start_breaks);
    // 목록: 테마(끝에서 멈춤), 언어(돈다)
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
    // Vim을 켜면 설정에서도 j k h l
    t.goto(Vim);
    t.key("Enter");
    assert!(t.c.prefs().vim);
    t.key("j");
    assert_eq!(t.row(), CloseQuits);
    t.key("l");
    assert_eq!(t.c.prefs().close, CloseAction::Quit);
    t.key("h");
    assert_eq!(t.c.prefs().close, CloseAction::Tray);
    t.key("k");
    t.key("h");
    assert!(!t.c.prefs().vim);
    assert_eq!(t.key("j"), KeyOutcome::Ignored);
    t.goto(Float);
    t.key("Enter");
    assert!(t.c.float_visible());
    t.key("←");
    assert!(!t.c.float_visible());
    // 소리: 음량, 음색(바꾸면 바로 들려준다), Enter는 들어 보기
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
    // 색: 대상 고르기 → 견본 고르기 → Enter
    t.goto(ColorTarget);
    t.keys(&["→", "→"]);
    assert_eq!(t.c.view().setting.unwrap().color_target, Target::LongBreak);
    t.key("↓");
    t.keys(&["→", "→", "→", "←"]);
    assert_eq!(t.c.view().setting.unwrap().preset, 2);
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), None, "옮기기만 해서는 바뀌지 않는다");
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), Some(PRESETS[2].1));
    // 색 값 줄: 단추 둘(값 적기, 이 색만 기본으로)
    t.key("↓");
    assert_eq!(t.row(), ColorValue);
    assert_eq!(t.key("Enter"), KeyOutcome::FocusColor, "Enter로 색 값 칸에 들어간다");
    t.key("→");
    assert_eq!(t.c.view().setting.unwrap().button, 1);
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::LongBreak), None);
    t.c.handle(Cmd::SetColorText { target: Target::Accent, text: "#336699".into() });
    t.goto(ColorReset);
    t.key("Enter");
    assert_eq!(t.c.prefs().colors.get(Target::Accent), None);
    // 타이머 키는 설정 화면에서 듣지 않는다(가려진 타이머가 모르는 사이에 바뀌지 않게)
    for k in ["1", "2", "3", "Ctrl+R"] {
        assert_eq!(t.key(k), KeyOutcome::Ignored, "{}", k);
    }
    assert_eq!(t.c.view().mode, Mode::Focus);
    // 정보 화면으로, Esc로 돌아오기
    t.goto(About);
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus);
    assert_eq!(t.c.page(), Page::About);
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
    // 다시 열면 보던 줄에 있다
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
    // 새 버전 알림이 있으면 맨 위에 그 줄: 단추 둘(릴리스 페이지 열기, 건너뛰기)
    t.c.update_finished(Release::parse("v99.0.0"));
    assert!(t.c.view().update.unwrap().found.is_some());
    t.key("Home");
    assert_eq!(t.row(), UpdateFound);
    assert_eq!(t.key("Enter"), KeyOutcome::OpenRelease);
    t.key("→");
    assert_eq!(t.c.view().setting.unwrap().button, 1);
    assert_eq!(t.key("Enter"), KeyOutcome::Refocus, "줄이 사라지므로 포커스를 옮긴다");
    assert!(t.c.view().update.unwrap().found.is_none(), "건너뛰었다");
    assert_eq!(t.row(), FocusLen, "그 줄이 사라지면 커서는 다음 줄로");
}

// ---------------- 할 일 목록의 "완료한 할 일 보기" 단추, 긴 화면 넘기기 ----------------

#[test]
fn done_tasks_button_is_reachable_with_arrows() {
    let mut t = T::new();
    t.add("가");
    t.add("나");
    t.key("↓");
    t.key("Ctrl+Enter"); // 가 완료, 커서는 나
    assert_eq!(t.cursor_title().as_deref(), Some("나"));
    t.key("↓");
    assert!(t.c.view().done_toggle_cursor, "마지막 할 일 아래는 완료한 할 일을 펼치는 단추");
    assert_eq!(t.cursor_title(), None);
    // 단추 자리에서는 할 일용 키가 아무것도 하지 않는다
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
    assert_eq!(t.cursor_title().as_deref(), Some("나"), "End는 마지막 할 일(단추가 아니라)");
    // 지우면 커서는 단추가 아니라 남은 할 일로(없으면 커서 없음)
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
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored, "단추는 Tab으로 가서 누른다");
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}
