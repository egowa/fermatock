//! 5단계 시험: 키맵(표준·Vim·한글 입력 상태), 키보드만으로 주요 흐름(AC-15), 입력 칸 Esc(AC-16·01 문서 3.4절),
//! 키 도움말(5-3), 화면 설정 저장, 테마(AC-17의 설정 부분), 알림음 한 번(AC-18), 닫으면 종료.
//! Slint 없이 controller + keymap만 돌린다(가상 시계와 임시 저장 파일).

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

    /// Vim 키를 켠 상태.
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

    /// 키 하나(물리 키는 글자 키면 그 자리).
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

/// "Ctrl+R", "Shift+J", "j", "Space", "Enter", "Esc", "↓", "Alt+↑", "F2", "Delete", "?", "," 같은 이름 → 화면이 주는 키.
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
                // Ctrl과 함께면 Windows가 제어 문자를 주는 경우가 있다: 물리 키로 알아내야 한다.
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

// ---------------- 키맵 표(5-3, P-10) ----------------

#[test]
fn p10_keymap_has_no_conflicts_and_every_action_has_both_keys() {
    assert!(keymap::conflicts().is_empty(), "충돌: {:?}", keymap::conflicts());
    for b in BINDINGS.iter().filter(|b| b.action.is_some()) {
        assert!(!b.standard.is_empty(), "{:?}: 표준 키 없음(Vim을 모르는 사용자도 써야 함, PRD 원칙 5)", b.action);
        assert!(!b.vim.is_empty(), "{:?}: Vim 키 없음", b.action);
    }
    // 표에 적힌 키는 모두 실제로 그 동작을 부른다(표와 처리가 같은 자료)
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
    let rows = keymap::help_rows();
    let text: String = rows.iter().map(|r| format!("{} {} {}\n", r.label, r.standard, r.vim)).collect();
    for b in BINDINGS {
        for k in b.standard.iter().chain(b.vim.iter()) {
            assert!(text.contains(k), "도움말에 {} 없음", k);
        }
    }
    // 묶음 이름은 묶음의 첫 줄에만
    let groups: Vec<&str> = rows.iter().filter(|r| !r.group.is_empty()).map(|r| r.group.as_str()).collect();
    assert_eq!(groups, vec!["타이머", "이동", "할 일", "기록", "설정", "확인 질문", "화면", "입력 칸 · 단추"]);
    // 모드 셋은 한 줄로 합쳐 보인다
    let mode = rows.iter().find(|r| r.label.starts_with("모드")).unwrap();
    assert_eq!((mode.standard.as_str(), mode.vim.as_str()), ("1 / 2 / 3", "1 / 2 / 3"));
    let area = rows.iter().find(|r| r.label.starts_with("영역")).unwrap();
    assert_eq!((area.standard.as_str(), area.vim.as_str()), ("← / →", "h / l"));
}

#[test]
fn p08_chord_uses_physical_key_then_hangul_jamo() {
    let k = |text: &str, shift: bool, physical: Option<char>| KeyInput { text: text.into(), shift, physical, ..Default::default() };
    assert_eq!(chord(&k("j", false, Some('j'))).as_deref(), Some("j"));
    // 한글 입력 상태: 글자는 자모, 물리 키는 J 자리
    assert_eq!(chord(&k("ㅓ", false, Some('j'))).as_deref(), Some("j"));
    // 물리 키를 모를 때도 두벌식 자리로
    assert_eq!(chord(&k("ㅓ", false, None)).as_deref(), Some("j"));
    assert_eq!(chord(&k("ㅇ", false, None)).as_deref(), Some("d"));
    assert_eq!(chord(&k("ㅑ", false, None)).as_deref(), Some("i"));
    assert_eq!(chord(&k("ㅐ", false, None)).as_deref(), Some("o"));
    assert_eq!(chord(&k("ㄱ", false, None)).as_deref(), Some("r"));
    assert_eq!(chord(&k("ㅌ", false, None)).as_deref(), Some("x"));
    // Shift: 대문자 표기. 쌍자음 자리도 Shift
    assert_eq!(chord(&k("ㅓ", true, Some('j'))).as_deref(), Some("Shift+J"));
    assert_eq!(chord(&k("G", true, Some('g'))).as_deref(), Some("Shift+G"));
    assert_eq!(chord(&k("ㄲ", false, None)).as_deref(), Some("Shift+R"));
    // Ctrl + 글자: 제어 문자가 와도 물리 키로
    assert_eq!(
        chord(&KeyInput { text: "\u{12}".into(), ctrl: true, physical: Some('r'), ..Default::default() }).as_deref(),
        Some("Ctrl+R")
    );
    assert_eq!(chord(&KeyInput { text: "n".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+N"));
    // 기호와 특수 키
    assert_eq!(chord(&k("?", true, None)).as_deref(), Some("?"));
    assert_eq!(chord(&k("=", false, None)).as_deref(), Some("+"));
    assert_eq!(chord(&k("+", true, None)).as_deref(), Some("+"));
    assert_eq!(chord(&KeyInput { text: ",".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+,"));
    assert_eq!(chord(&KeyInput { text: "\n".into(), ctrl: true, ..Default::default() }).as_deref(), Some("Ctrl+Enter"));
    assert_eq!(chord(&KeyInput { text: "\u{F700}".into(), alt: true, ..Default::default() }).as_deref(), Some("Alt+↑"));
    assert_eq!(chord(&k("\u{1b}", false, None)).as_deref(), Some("Esc"));
    assert_eq!(chord(&k("\u{F705}", false, None)).as_deref(), Some("F2"));
    // 수식키만, 여러 글자(입력기 확정)는 단축키가 아니다
    assert_eq!(chord(&k("\u{10}", true, None)), None);
    assert_eq!(chord(&k("한글", false, None)), None);
    assert_eq!(chord(&k("", false, None)), None);
}

#[test]
fn p10_two_key_sequences_need_both_keys_within_one_second() {
    let mut m = Keymap::new();
    assert_eq!(m.press("d", true, 0), Press::Pending);
    assert_eq!(m.press("d", true, 900), Press::Action(KeyAction::DeleteTask));
    // 너무 늦으면 다시 첫 글자로
    assert_eq!(m.press("d", true, 2000), Press::Pending);
    assert_eq!(m.press("d", true, 3500), Press::Pending);
    // 다른 키가 끼면 첫 글자는 버리고 그 키를 처리
    assert_eq!(m.press("j", true, 3600), Press::Action(KeyAction::CursorDown));
    assert_eq!(m.press("g", true, 4000), Press::Pending);
    assert_eq!(m.press("g", true, 4100), Press::Action(KeyAction::CursorFirst));
    // Vim을 끄면 글자 키는 아무것도 하지 않고 표준 키만
    assert_eq!(m.press("d", false, 5000), Press::Unhandled);
    assert_eq!(m.press("j", false, 5100), Press::Unhandled);
    assert_eq!(m.press("Delete", false, 5200), Press::Action(KeyAction::DeleteTask));
    assert_eq!(m.press("Space", false, 5300), Press::Action(KeyAction::Toggle));
}

// ---------------- AC-15: 키보드만으로 주요 흐름 ----------------

#[test]
fn ac15_standard_keys_only_flow() {
    let mut t = T::new(); // 기본이 표준 키다
    // 시작 · 정지
    assert_eq!(t.key("Space"), KeyOutcome::Handled);
    assert_eq!(t.c.view().status, Status::Running);
    t.key("Space");
    assert_eq!(t.c.view().status, Status::Paused);
    // 추가: Ctrl+N → 추가 칸(화면이 입력을 받는다) → Enter = AddTask
    assert_eq!(t.key("Ctrl+N"), KeyOutcome::FocusAdd);
    t.add("보고서");
    t.add("메일");
    t.add("발표");
    // 선택: ↓ → Enter
    assert_eq!(t.key("↓"), KeyOutcome::Refocus);
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    t.key("↓");
    t.key("Enter");
    let v = t.c.view();
    assert!(v.tasks.iter().find(|r| r.title == "메일").unwrap().selected);
    assert_eq!(v.session_target, "이번 세션 → 메일");
    // 수정: F2 → 수정 칸 → 저장
    assert_eq!(t.key("F2"), KeyOutcome::FocusEdit);
    assert_eq!(t.c.view().editing.as_ref().map(|e| e.1.as_str()), Some("메일"));
    t.c.handle(Cmd::SaveEdit { title: "메일 답장".into() });
    assert_eq!(t.titles(), vec!["보고서", "메일 답장", "발표"]);
    // 순서: Alt+↑
    t.key("Alt+↑");
    assert_eq!(t.titles(), vec!["메일 답장", "보고서", "발표"]);
    assert_eq!(t.cursor_title().as_deref(), Some("메일 답장"), "커서는 옮긴 할 일을 따라간다");
    // 완료: Ctrl+Enter → 완료 목록으로, 커서는 다음 줄
    t.key("Ctrl+Enter");
    assert_eq!(t.titles(), vec!["보고서", "발표"]);
    assert_eq!(t.c.view().done_tasks.len(), 1);
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    // 삭제: Delete → 실행 취소 Ctrl+Z
    t.key("Delete");
    assert_eq!(t.titles(), vec!["발표"]);
    assert!(t.c.view().undo.is_some());
    assert_eq!(t.cursor_title().as_deref(), Some("발표"));
    t.key("Ctrl+Z");
    assert_eq!(t.titles(), vec!["보고서", "발표"]);
    // 처음·마지막
    t.key("End");
    assert_eq!(t.cursor_title().as_deref(), Some("발표"));
    t.key("Home");
    assert_eq!(t.cursor_title().as_deref(), Some("보고서"));
    // 초기화: 진행 중 집중이면 확인 → Esc는 "계속하기"(버리지 않음)
    t.key("Space");
    t.key("Ctrl+R");
    assert!(t.c.view().confirm.is_some());
    t.key("Esc");
    assert!(t.c.view().confirm.is_none());
    assert_eq!(t.c.view().status, Status::Running, "Esc는 버리지 않는다");
    // 화면: Ctrl+U 기록, Ctrl+, 설정, Esc로 돌아옴
    t.key("Ctrl+U");
    assert_eq!(t.c.page(), Page::Records);
    t.key("Ctrl+,");
    assert_eq!(t.c.page(), Page::Settings);
    t.key("Esc");
    assert_eq!(t.c.page(), Page::Tasks);
}

#[test]
fn ac15_vim_keys_flow() {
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
    t.c.handle(Cmd::EscapeInput { editing: true, text: "둘째".into() }); // Vim: Esc = 저장하고 나가기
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
    // 모드: 1 2 3. 일시정지한 집중을 두고 바꾸면 먼저 묻는다(P-03)
    t.key("2");
    assert!(t.c.view().confirm.is_some());
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.c.view().mode, Mode::ShortBreak);
    t.key("3");
    assert_eq!(t.c.view().mode, Mode::LongBreak);
    t.key("1");
    assert_eq!(t.c.view().mode, Mode::Focus);
    // 이번 세션 길이: - +
    t.keys(&["-", "-", "-"]);
    assert_eq!(t.c.view().remaining_ms, 22 * MIN);
    t.key("+");
    assert_eq!(t.c.view().remaining_ms, 23 * MIN);
    // r: 준비 상태면 확인 없이, 진행 중 집중이면 확인
    t.key("Space");
    t.key("r");
    assert!(t.c.view().confirm.is_some());
    t.key("Esc");
    assert_eq!(t.c.view().status, Status::Running);
    // 화면: Shift+U, ",", 다시 누르면 할 일로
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
    // 한글 입력기가 켜진 채(글자는 자모, 물리 키는 모름 = 가장 나쁜 경우)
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
fn ac16_typing_context_is_not_routed_and_escape_rules() {
    // 입력 칸 안의 글자는 화면이 controller로 넘기지 않는다(main.slint: typing이면 Esc만). 여기서는 Esc 규칙을 본다.
    let mut t = T::vim();
    let id = t.add("원래");
    // Vim: 수정 중 Esc = 저장(01 문서 3.4절)
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "바꿈".into() });
    assert_eq!(t.titles(), vec!["바꿈"]);
    // Vim: 수정 중 빈 제목으로 Esc = 바꾸지 않고 나감
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "  ".into() });
    assert_eq!(t.titles(), vec!["바꿈"]);
    assert!(t.c.view().editing.is_none());
    // Vim: 추가 칸에서 Esc = 글자가 있으면 추가, 없으면 그냥 나감
    t.c.handle(Cmd::EscapeInput { editing: false, text: "새 일".into() });
    t.c.handle(Cmd::EscapeInput { editing: false, text: "".into() });
    assert_eq!(t.titles(), vec!["바꿈", "새 일"]);
    // 표준: 수정 중 Esc = 취소, 추가 칸 Esc = 추가하지 않음
    t.c.handle(Cmd::SetVim(false));
    t.c.handle(Cmd::BeginEdit(id));
    t.c.handle(Cmd::EscapeInput { editing: true, text: "취소될 제목".into() });
    t.c.handle(Cmd::EscapeInput { editing: false, text: "안 들어감".into() });
    assert_eq!(t.titles(), vec!["바꿈", "새 일"]);
    assert!(t.c.view().editing.is_none());
    // j, k, r, d, o가 글자로 들어가는 것: 제목에 그대로 저장된다(키맵은 입력 칸 글자를 보지 않는다)
    t.c.handle(Cmd::AddTask("jkrdo".into()));
    assert_eq!(t.titles(), vec!["바꿈", "새 일", "jkrdo"]);
    assert_eq!(t.c.view().status, Status::Ready);
}

#[test]
fn p09_escape_chain_help_confirm_page_selection_cursor() {
    let mut t = T::vim();
    let a = t.add("가");
    t.c.handle(Cmd::ClickTask(a)); // 선택 + 커서
    t.key("Space");
    t.key("?");
    assert!(t.c.view().help.is_some());
    // 도움말을 보는 동안 다른 키는 아무것도 하지 않는다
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
    assert!(!t.c.view().tasks[0].selected, "선택 풀기");
    assert!(t.c.view().tasks[0].cursor);
    t.key("Esc");
    assert!(!t.c.view().tasks[0].cursor, "커서 숨기기");
    assert_eq!(t.key("Esc"), KeyOutcome::Ignored);
    assert_eq!(t.c.view().status, Status::Running, "Esc 사슬은 타이머를 건드리지 않는다");
    // F1도 도움말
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
    assert_eq!(t.key("j"), KeyOutcome::Refocus, "설정 화면에서 j는 설정 줄을 옮긴다");
    assert_eq!(t.cursor_title(), None, "할 일 커서는 그대로");
    assert_eq!(t.key("Delete"), KeyOutcome::Ignored);
    t.key("Esc");
    // 커서 없이 Enter·삭제는 아무것도 하지 않는다
    assert_eq!(t.key("Enter"), KeyOutcome::Ignored);
    t.keys(&["d", "d"]);
    assert_eq!(t.titles(), vec!["가", "나"]);
    // 완료 목록을 펼치면 커서가 완료 줄로도 간다
    t.key("j");
    t.key("x");
    t.c.handle(Cmd::ShowDone(true));
    t.keys(&["j", "j", "j"]);
    assert_eq!(t.cursor_title().as_deref(), Some("가"));
    t.key("x"); // 완료 취소
    assert_eq!(t.titles(), vec!["가", "나"]);
}

// ---------------- 화면 설정·테마·닫기 ----------------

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
    // 음량은 0~100, 10% 칸
    for _ in 0..20 {
        t.c.handle(Cmd::Volume(1));
    }
    assert_eq!(t.c.prefs().volume, 100);
    for _ in 0..20 {
        t.c.handle(Cmd::Volume(-1));
    }
    assert_eq!(t.c.prefs().volume, 0);
    // 타이머 설정·상태는 건드리지 않는다
    assert_eq!(t.c.view().settings, takt_core::Settings::default());
}

#[test]
fn d05_vim_is_off_in_new_files_and_unchanged_in_existing_ones() {
    // 새로 설치: 꺼짐. 글자 키는 아무것도 하지 않고 표준 키는 된다. 다시 열어도 그대로
    let mut t = T::new().reopen();
    assert!(!t.c.prefs().vim);
    t.add("가");
    assert_eq!(t.key("j"), KeyOutcome::Ignored);
    assert_eq!(t.key("o"), KeyOutcome::Ignored);
    assert_eq!(t.key("Ctrl+N"), KeyOutcome::FocusAdd);
    // 켜거나 끈 것은 저장된 대로
    let mut t = T::vim().reopen();
    assert!(t.c.prefs().vim);
    t.c.handle(Cmd::SetVim(false));
    let mut t = t.reopen();
    assert!(!t.c.prefs().vim);
    // 기본이 켜짐이던 때 만들었고 설정을 한 번도 바꾸지 않은 파일(값이 없음): 켜진 채로, 다른 설정을 바꿔도 그대로
    t.c.service().store().conn().execute("DELETE FROM settings WHERE key = 'ui.vim'", []).unwrap();
    let mut t = t.reopen();
    assert!(t.c.prefs().vim);
    t.c.handle(Cmd::SetTheme(ThemePref::Dark));
    let t = t.reopen();
    assert!(t.c.prefs().vim);
}

#[test]
fn ac17_theme_choice_and_state_is_kept() {
    assert!(ThemePref::Dark.is_dark(false));
    assert!(!ThemePref::Light.is_dark(true));
    assert!(ThemePref::System.is_dark(true));
    assert!(!ThemePref::System.is_dark(false));
    // 테마를 바꿔도 진행 중 세션·할 일·선택은 그대로(AC-17 "상태 보존")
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
    assert_eq!(t.c.close_requested(), CloseOutcome::ShowHint, "첫 닫기는 안내(P-31)");
    assert_eq!(t.c.close_requested(), CloseOutcome::Hide);
    t.c.handle(Cmd::SetCloseAction(CloseAction::Quit));
    assert_eq!(t.c.close_requested(), CloseOutcome::Quit);
}

// ---------------- AC-18: 알림음 ----------------

fn quick(t: &mut T) {
    // 1분 집중, 1분 짧은 휴식
    t.c.handle(Cmd::SettingLength { mode: Mode::Focus, delta_min: -24 });
    t.c.handle(Cmd::SettingLength { mode: Mode::ShortBreak, delta_min: -4 });
}

#[test]
fn ac18_each_completion_plays_its_sound_once() {
    let mut t = T::new();
    quick(&mut t);
    t.c.handle(Cmd::SetVoice { cue: SoundCue::FocusDone, voice: Voice::Wood });
    t.c.handle(Cmd::SetVoice { cue: SoundCue::BreakDone, voice: Voice::Glass });
    let _ = t.c.take_sound(); // 고를 때 들려준 소리는 버린다
    t.c.handle(Cmd::Toggle);
    t.pass(30_000);
    assert_eq!(t.c.take_sound(), None, "진행 중에는 소리 없음(틱톡 없음)");
    t.pass(30_000);
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: Voice::Wood, cue: SoundCue::FocusDone, volume: 70 }));
    assert_eq!(t.c.take_sound(), None, "한 번만");
    t.pass(5_000);
    assert_eq!(t.c.take_sound(), None);
    // 휴식 완료
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: Voice::Glass, cue: SoundCue::BreakDone, volume: 70 }));
    assert_eq!(t.c.take_sound(), None);
}

#[test]
fn ac18_no_sound_when_off_or_volume_zero_and_one_per_catch_up() {
    let mut t = T::new();
    quick(&mut t);
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), None, "소리 끔");
    t.c.handle(Cmd::SetSoundOn(true));
    for _ in 0..10 {
        t.c.handle(Cmd::Volume(-1));
    }
    t.c.handle(Cmd::SwitchMode(Mode::Focus));
    t.c.handle(Cmd::Toggle);
    t.pass(60_000);
    assert_eq!(t.c.take_sound(), None, "음량 0");
    // 자동 시작으로 집중·휴식이 한 번에 밀려 끝나도(창이 숨어 늦게 깨어남) 소리는 하나(마지막 것)
    t.c.handle(Cmd::Volume(5));
    t.c.handle(Cmd::SettingAutoBreaks(true));
    t.c.handle(Cmd::SwitchMode(Mode::Focus));
    t.c.handle(Cmd::Toggle);
    t.clock.advance(150_000);
    let events = t.c.tick();
    let completions = events.iter().filter(|e| matches!(e, takt_service::Event::Completed { .. })).count();
    assert_eq!(completions, 2, "집중과 자동 시작된 휴식이 함께 끝남");
    assert_eq!(t.c.take_sound().map(|s| s.cue), Some(SoundCue::BreakDone));
    assert_eq!(t.c.take_sound(), None);
}

#[test]
fn ac18_preview_plays_chosen_voice_even_when_off() {
    let mut t = T::new();
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::PreviewSound(SoundCue::BreakDone));
    let p = t.c.prefs().clone();
    assert_eq!(t.c.take_sound(), Some(SoundRequest { voice: p.break_voice, cue: SoundCue::BreakDone, volume: p.volume }));
    t.c.handle(Cmd::SetVoice { cue: SoundCue::FocusDone, voice: Voice::Beep });
    assert_eq!(t.c.take_sound().map(|s| (s.voice, s.cue)), Some((Voice::Beep, SoundCue::FocusDone)), "고르면 바로 들려준다");
}

// ---------------- 시작·초기화 단추 클릭음 ----------------

#[test]
fn click_on_start_and_reset_buttons_by_mouse_and_key() {
    let mut t = T::vim();
    assert!(t.c.prefs().click_on, "기본 켜짐");
    // 마우스로 시작 단추
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), Some(ClickRequest { key: ClickKey::Start, volume: 70 }));
    assert_eq!(t.c.take_click(), None, "한 번만");
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start));
    assert_eq!(t.c.view().status, Status::Running, "Toggle과 같은 동작");
    // 키: Space(시작·일시정지), Ctrl+R·r(초기화). 진행 중 집중 초기화는 확인 질문이 떠도 소리는 난다.
    t.key("Space");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Start));
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start), "키로 누르면 화면이 단추를 눌린 모양으로");
    assert_eq!(t.c.view().status, Status::Paused);
    t.key("Ctrl+R");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Reset));
    assert!(t.c.view().confirm.is_some(), "진행 중 집중을 버릴 때는 확인 질문(D-16) 그대로");
    t.c.handle(Cmd::ConfirmYes);
    assert_eq!(t.c.take_click(), None, "확인 단추는 조용함");
    t.key("r");
    assert_eq!(t.c.take_click().map(|c| c.key), Some(ClickKey::Reset));
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Reset));
    // 트레이 메뉴 시작(Toggle)과 다른 단추는 조용하다
    t.c.handle(Cmd::Toggle);
    assert_eq!(t.c.take_click(), None, "트레이 메뉴는 단추를 누른 것이 아님");
    assert_eq!(t.c.take_pressed(), None);
    t.c.handle(Cmd::Toggle);
    let a = t.add("가");
    t.c.handle(Cmd::SetDone(a, true));
    t.c.handle(Cmd::SwitchMode(Mode::ShortBreak));
    assert_eq!(t.c.take_click(), None, "할 일·모드 탭은 조용함");
}

#[test]
fn click_off_or_volume_zero_is_silent_but_button_still_works() {
    let mut t = T::new();
    t.c.handle(Cmd::SetClickOn(false));
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), None, "클릭음 끔");
    assert_eq!(t.c.take_pressed(), Some(ClickKey::Start), "눌린 모양은 소리 설정과 무관");
    assert_eq!(t.c.view().status, Status::Running);
    // 알림음을 꺼도 클릭음은 따로(음량은 같이 씀)
    t.c.handle(Cmd::SetClickOn(true));
    t.c.handle(Cmd::SetSoundOn(false));
    t.c.handle(Cmd::Volume(-2));
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), Some(ClickRequest { key: ClickKey::Start, volume: 50 }));
    for _ in 0..10 {
        t.c.handle(Cmd::Volume(-1));
    }
    t.c.handle(Cmd::Press(ClickKey::Start));
    assert_eq!(t.c.take_click(), None, "음량 0");
    // 저장되고 다시 열어도 그대로
    t.c.handle(Cmd::SetClickOn(false));
    let t = t.reopen();
    assert!(!t.c.prefs().click_on);
}

// ---------------- 6단계 ----------------

#[test]
fn stage6_float_and_palette_keys() {
    let mut t = T::vim();
    for k in ["Ctrl+Shift+F", "f"] {
        let before = t.c.float_visible();
        assert_eq!(t.key(k), KeyOutcome::Handled, "{}", k);
        assert_ne!(t.c.float_visible(), before, "{}", k);
    }
    for k in ["Ctrl+Shift+P", ":"] {
        assert_eq!(t.key(k), KeyOutcome::FocusPalette, "{}", k);
        assert!(t.c.palette_open());
        // 열려 있는 동안 입력 칸 밖으로 샌 키는 타이머를 건드리지 않는다
        t.key("Space");
        assert_eq!(t.c.view().status, Status::Ready);
        t.key("Esc");
        assert!(!t.c.palette_open(), "Esc로 닫힌다");
    }
    // Vim을 끄면 표준 키만
    t.c.handle(Cmd::SetVim(false));
    assert_eq!(t.key(":"), KeyOutcome::Ignored);
    assert_eq!(t.key("f"), KeyOutcome::Ignored);
    assert_eq!(t.key("Ctrl+Shift+P"), KeyOutcome::FocusPalette);
}
