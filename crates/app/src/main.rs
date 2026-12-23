#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 앱 실행 파일: Slint 화면 + 트레이를 controller에 연결한다.
//!
//! - 동작은 모두 [`Cmd`] 하나로 controller에 간다(마우스, 최소 키, 트레이, 두 번째 실행, 절전·종료 통지).
//! - 남은 시간 계산은 화면에 없다. 창이 보이고 진행 중일 때만 초마다 깨어난다. 창이 숨으면 완료·checkpoint(30초)
//!   때만 깨어난다(03 문서 1.2절).
//! - 한글 조합 유실 우회(Slint #10861)를 넣는다(04 문서 6절). Slint 버전은 1.19.1 고정.
//!
//! - 5단계: 입력 칸 밖의 키는 `Ui.key` → [`Controller::key`](keymap 표). 물리 키 자리는 winit 창 이벤트에서 먼저 받아 둔다
//!   (한글 입력 상태 대응, P-08). 테마(시스템·라이트·다크)와 창 제목 표시줄, 알림음 재생, "닫으면 종료".
//! - 6단계: 플로팅 창(`FloatWindow`)은 처음 켤 때 만든다. 보이기·숨기기·옮기기는 앱 상태를 빌리지 않은 채 한다
//!   ([`sync_float`]): Windows가 그 자리에서 창 메시지를 처리하며 Slint 콜백을 부를 수 있다. 색은 `takt_app::colors`가
//!   정해 두 창의 `Theme`에 넣는다. 명령어 팔레트의 글자는 controller가 갖고 입력 칸과 맞춘다.
//!
//! 인자: `--data <폴더>`(기본 `%APPDATA%\<APP_ID>`), `--tray`(창 없이 트레이로 시작),
//! `--cmd <show|hide|toggle|float|about|quit>`(이미 떠 있는 앱에 명령만 보냄. 두 번째 실행은 인자가 없으면 show).
//! 설치·제거 프로그램용(7단계): `--quit-wait`(떠 있는 앱을 정상 종료시키고 끝날 때까지 기다림. 끝났거나 없으면 0, 못 끝내면 1),
//! `--forget-autostart`(이 실행 파일로 된 자동 실행 등록만 지움), `--take-autostart`(옛 이름의 자동 실행 등록을 이 실행 파일로 옮김).
//! 앱 이름이 바뀐 뒤 처음 켜면 옛 이름의 앱을 끝내고 그 데이터 폴더를 복사해 이어 쓴다(docs/14-rename.md). 떠 있는 동안에는 옛 이름의
//! 단일 실행 표식도 쥐고 있어, 옛 앱을 켜면 이 창이 나온다. `--data`를 준 실행은 옛 폴더를 보지 않는다.
//! 화면 그림·시연용(저장하지 않음): `--theme <light|dark|system>`(`--dark`는 `--theme dark`), `--lang <ko|en|ja|zh-CN|zh-TW>`, `--demo`(새 저장 파일에
//! 예시 할 일·기록), `--page <0|1|2|3>`, `--help-screen`(키 도움말을 연 채로), `--cursor`(첫 할 일에 키보드 커서),
//! `--palette <글자>`(명령어 팔레트를 연 채로).
//! 시험용: 환경 변수 `TAKT_PROBE=<파일>`이면 화면을 그릴 때마다 상태를 JSON으로 쓴다(`TAKT_PROBE_POLL=1`이면 0.1초마다도).
//! `TAKT_AUTOSTART_KEY=<HKCU 아래 키>`이면 자동 실행을 진짜 Run 키 대신 그 키에 쓴다(`--data`를 준 실행은 이것이 없으면
//! 자동 실행 설정을 보이지 않는다: 시험이 사용자의 자동 실행을 건드리지 않게).
//! 새 버전 확인은 `--data`를 준 실행에서는 하지 않는다. 가짜 서버로 하는 시험은 `update-test`를 켜고 빌드한 실행 파일로만 한다(docs/13).
//! `TAKT_LANG`은 `--lang`과 같다(시험 도구가 화면 글자를 한국어로 견주므로 시험할 때 켠다).
//! `TAKT_VIM=1`이면 `--data`를 준 실행에서 Vim 키를 켠다(기본은 꺼짐. 글자 키로 시험하는 도구가 켠다).
//! `TAKT_SILENT=1`이면 알림음을 세기만 하고 울리지 않는다.

slint::include_modules!();

mod fonts;
mod ime;
mod paint;

use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use takt_app::colors::{self, Rgb, Target};
use takt_app::controller::{RecordView, SettingRow, TaskRow, TimerView, View};
use takt_app::float::{self, FloatPlace};
use takt_app::import;
use takt_app::keymap::KeyInput;
use takt_app::presence;
use takt_app::prefs::{CloseAction, ThemePref};
use takt_app::text;
use takt_app::update::{self, Manual, Next};
use takt_app::{CloseOutcome, Cmd, Controller, KeyOutcome, Page};
use takt_core::lang::{self, pick, Lang};
use takt_core::{Mode, SoundCue, Status, APP_NAME};
use takt_platform::autostart::Autostart;
use takt_platform::discord::Presence;
use takt_platform::floating;
use takt_platform::https::Site;
use takt_platform::sound::ClickKey;
use takt_platform::SystemClock;
use takt_service::{Event, Options};

struct App {
    ctl: Controller<SystemClock>,
    main: MainWindow,
    tray: Tray,
    tick: Timer,
    last: Option<View>,
    last_timer: Option<TimerView>,
    probe: Option<PathBuf>,
    startup_ms: f64,
    quitting: bool,
    /// 할 일 목록 모델. 줄을 그 자리에서 고쳐 줄 요소(와 그 포커스)를 살려 둔다.
    tasks_model: Rc<VecModel<TaskItem>>,
    done_model: Rc<VecModel<TaskItem>>,
    records_model: Rc<VecModel<RecordItem>>,
    /// 실행 인자로 정한 테마(그림용, 저장하지 않음).
    theme_override: Option<ThemePref>,
    /// 실행 인자로 정한 언어(그림용, 저장하지 않음).
    lang_override: Option<Lang>,
    /// 창들에 넣은 언어(같으면 다시 하지 않음).
    applied_lang: Option<Lang>,
    /// 마지막으로 정한 다크 여부와 제목 표시줄 설정(같으면 다시 하지 않음).
    applied_theme: Option<(bool, ThemePref)>,
    /// 사라지는 단추(안내 줄 등)의 모양: 바뀌면 그 단추에 있던 키보드 포커스를 되돌린다.
    transient_sig: (bool, bool, bool, bool, bool),
    /// 시험용: 울린 알림음 수와 마지막 소리.
    sounds_played: u32,
    last_sound: String,
    /// 시험용: 울린 단추 클릭음 수와 마지막 단추.
    clicks_played: u32,
    last_click: String,
    /// 플로팅 창(처음 켤 때 만든다).
    float: Option<FloatWindow>,
    /// 플로팅 창의 창 핸들(플로팅 처리까지 끝난 뒤).
    float_hwnd: Option<isize>,
    float_shown: bool,
    /// 메인 창이 최소화돼 있는지, 닫혀 트레이에 있는지(`--tray`로 시작한 것은 아니다).
    minimized: bool,
    closed_to_tray: bool,
    /// Discord 활동 상태. 이 실행에서 다룰 수 없으면 `None`(설정도 보이지 않는다).
    discord: Option<Presence>,
    /// 새 버전을 물을 서버. 이 실행이 묻지 않으면 `None`(설정도 보이지 않는다).
    update_site: Option<Site>,
    update_timer: Timer,
    /// 묻고 있는 스레드에게 그만두라고 알린다.
    update_stop: Arc<AtomicBool>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// 방금 눌린 키의 물리 자리(영문 글자). winit 창 이벤트가 Slint보다 먼저 받아 둔다(P-08).
    static PHYS: Cell<Option<char>> = const { Cell::new(None) };
    /// 제목 표시줄 테마를 맞췄는지(아니면 다음 창 이벤트 때 다시).
    static THEME_DONE: Cell<bool> = const { Cell::new(false) };
}

/// winit 물리 키 → 영문 소문자(A~Z 자리만).
fn physical_letter(code: &slint::winit_030::winit::keyboard::PhysicalKey) -> Option<char> {
    use slint::winit_030::winit::keyboard::PhysicalKey;
    let PhysicalKey::Code(c) = code else { return None };
    let name = format!("{:?}", c);
    let l = name.strip_prefix("Key")?;
    let mut it = l.chars();
    let ch = it.next()?;
    (it.next().is_none() && ch.is_ascii_uppercase()).then(|| ch.to_ascii_lowercase())
}

/// 모델을 새 줄들에 맞춘다. 같은 자리의 줄은 그 자리에서 고친다(줄 요소를 다시 만들지 않음).
/// 줄 하나가 들어오거나 빠진 것이면 그 자리에 넣고 빼서, 새 줄만 새로 만들어지고(나타나는 움직임) 다른 줄 요소와
/// 그 포커스는 그대로 둔다.
fn sync_model<T: Clone + PartialEq + 'static>(m: &VecModel<T>, rows: Vec<T>, id: impl Fn(&T) -> i32) {
    let cur: Vec<i32> = m.iter().map(|r| id(&r)).collect();
    let new: Vec<i32> = rows.iter().map(&id).collect();
    let first_diff = |a: &[i32], b: &[i32]| a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    if new.len() == cur.len() + 1 {
        let k = first_diff(&cur, &new);
        if cur[k..] == new[k + 1..] {
            m.insert(k, rows[k].clone());
        }
    } else if new.len() + 1 == cur.len() {
        let k = first_diff(&cur, &new);
        if cur[k + 1..] == new[k..] {
            m.remove(k);
        }
    }
    let n = rows.len();
    while m.row_count() > n {
        m.remove(m.row_count() - 1);
    }
    for (i, r) in rows.into_iter().enumerate() {
        if i < m.row_count() {
            if m.row_data(i).as_ref() != Some(&r) {
                m.set_row_data(i, r);
            }
        } else {
            m.push(r);
        }
    }
}

/// probe의 `keys`: 키보드 커서가 선 자리들(기록, 고르는 목록, 설정, 확인 질문)과 키로 바꾼 설정 값 둘.
fn keys_json(v: &View) -> String {
    format!(
        "{{\"focus_min\":{},\"auto_breaks\":{},\"record_cursor\":{},\"done_cursor\":{},\"unassigned_only\":{},\"assign\":{},\"setting\":{},\"confirm_discard\":{}}}",
        v.settings.focus_ms / 60_000,
        v.settings.auto_start_breaks,
        v.records.iter().find(|r| r.cursor).map(|r| r.id).unwrap_or(-1),
        v.done_toggle_cursor,
        v.unassigned_only,
        match &v.assign {
            Some(a) => format!(
                "{{\"record\":{},\"pick\":{},\"rows\":{}}}",
                a.record,
                a.rows.iter().position(|r| r.picked).map_or(-1, |i| i as i64),
                json_list(a.rows.iter().map(|r| json_str(&r.title)))
            ),
            None => "null".into(),
        },
        match v.setting {
            Some(st) => format!(
                "{{\"row\":\"{:?}\",\"button\":{},\"target\":{},\"preset\":{}}}",
                st.row,
                st.button,
                Target::ALL.iter().position(|t| *t == st.color_target).unwrap_or(0),
                st.preset
            ),
            None => "null".into(),
        },
        v.confirm_discard,
    )
}

/// 목록에서 줄 하나만 빠졌으면 그 자리와 줄.
fn leaving_row<'a>(old: &'a [TaskRow], new: &[TaskRow]) -> Option<(usize, &'a TaskRow)> {
    if new.len() + 1 != old.len() {
        return None;
    }
    let k = old.iter().zip(new).position(|(a, b)| a.id != b.id).unwrap_or(new.len());
    old[k + 1..].iter().map(|t| t.id).eq(new[k..].iter().map(|t| t.id)).then(|| (k, &old[k]))
}

fn theme_index(t: ThemePref) -> i32 {
    match t {
        ThemePref::System => 0,
        ThemePref::Light => 1,
        ThemePref::Dark => 2,
    }
}

fn preset_items() -> Vec<PresetItem> {
    colors::PRESETS.iter().map(|(n, c)| PresetItem { name: s(n.get()), color: slint_color(*c) }).collect()
}

/// 이 창의 고정 문구(`ui/strings.slint`)에 언어와 앱 이름을 넣는다.
fn set_strings(st: Str, l: Lang) {
    st.on_translate(|_, ko, en, a, b| lang::fill(lang::find(lang::current(), &ko, &en), &[&a, &b]).into());
    st.set_font(l.font().into());
    st.set_app(APP_NAME.into());
    st.set_lang(l.index() as i32);
}

/// 설정 화면의 줄: controller의 이름 ↔ 화면의 이름. 한쪽에만 줄을 더하면 여기서 빌드가 멈춘다.
fn srow(r: SettingRow) -> SRow {
    match r {
        SettingRow::UpdateFound => SRow::UpdateFound,
        SettingRow::FocusLen => SRow::FocusLen,
        SettingRow::ShortLen => SRow::ShortLen,
        SettingRow::LongLen => SRow::LongLen,
        SettingRow::Interval => SRow::Interval,
        SettingRow::AutoBreaks => SRow::AutoBreaks,
        SettingRow::AutoFocus => SRow::AutoFocus,
        SettingRow::Theme => SRow::Theme,
        SettingRow::Lang => SRow::Lang,
        SettingRow::Vim => SRow::Vim,
        SettingRow::CloseQuits => SRow::CloseQuits,
        SettingRow::Float => SRow::Floating,
        SettingRow::FloatAuto => SRow::FloatingAuto,
        SettingRow::Autostart => SRow::Autostart,
        SettingRow::Discord => SRow::Discord,
        SettingRow::SoundOn => SRow::SoundOn,
        SettingRow::Volume => SRow::Volume,
        SettingRow::FocusVoice => SRow::FocusVoice,
        SettingRow::BreakVoice => SRow::BreakVoice,
        SettingRow::Click => SRow::Click,
        SettingRow::ColorTarget => SRow::ColorTarget,
        SettingRow::ColorPreset => SRow::ColorPreset,
        SettingRow::ColorValue => SRow::ColorValue,
        SettingRow::ColorReset => SRow::ColorReset,
        SettingRow::UpdateCheck => SRow::UpdateCheck,
        SettingRow::UpdateNow => SRow::UpdateNow,
        SettingRow::About => SRow::About,
    }
}

fn setting_row(r: SRow) -> SettingRow {
    SettingRow::ALL.into_iter().find(|x| srow(*x) == r).unwrap_or_default()
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// 지금 처리가 끝난 뒤에 한다. 창을 띄우는 동안에는 Windows가 창 메시지를 그 자리에서 처리하면서 타이머가 앱 상태를
/// 빌린 채로 불릴 수 있다. 그때 버리지 않고 곧 다시 한다(기동 기록이 가끔 빠지던 원인).
fn later(f: impl Fn(&mut App) + 'static) {
    fn run(f: impl Fn(&mut App) + 'static, wait_ms: u64, left: u32) {
        Timer::single_shot(Duration::from_millis(wait_ms), move || {
            if with_app(&f).is_none() && left > 0 {
                run(f, 5, left - 1);
            }
        });
    }
    run(f, 0, 200);
}

fn mode_index(m: Mode) -> i32 {
    match m {
        Mode::Focus => 0,
        Mode::ShortBreak => 1,
        Mode::LongBreak => 2,
    }
}

fn mode_of(i: i32) -> Mode {
    match i {
        1 => Mode::ShortBreak,
        2 => Mode::LongBreak,
        _ => Mode::Focus,
    }
}

fn page_index(p: Page) -> i32 {
    match p {
        Page::Tasks => 0,
        Page::Records => 1,
        Page::Settings => 2,
        Page::About => 3,
    }
}

fn page_of(i: i32) -> Page {
    match i {
        1 => Page::Records,
        2 => Page::Settings,
        3 => Page::About,
        _ => Page::Tasks,
    }
}

fn task_item(t: &TaskRow) -> TaskItem {
    TaskItem {
        id: t.id as i32,
        title: t.title.as_str().into(),
        done: t.done,
        selected: t.selected,
        progress: t.progress.as_str().into(),
        time: t.time.as_str().into(),
        can_up: t.can_up,
        can_down: t.can_down,
        cursor: t.cursor,
        leaving: false,
    }
}

fn record_item(r: &RecordView) -> RecordItem {
    RecordItem {
        id: r.id as i32,
        when: r.when.as_str().into(),
        length: r.length.as_str().into(),
        task_title: r.task_title.as_str().into(),
        assigned: r.task_id.is_some(),
        cursor: r.cursor,
    }
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn s(v: &str) -> SharedString {
    v.into()
}

fn slint_color(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.0, c.1, c.2)
}

/// Slint 창의 Win32 핸들. 창이 아직 만들어지지 않았으면 `None`.
fn hwnd_of(w: &slint::Window) -> Option<isize> {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    w.with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
        _ => None,
    })
    .flatten()
}

/// 플로팅 창을 controller가 말한 상태(보임·숨김)에 맞춘다. 앱 상태를 빌리지 않은 채 창을 다룬다(맨 위 설명).
///
/// 처음에는 창만 만들어 두고(숨은 채) 이벤트 루프가 실제 창을 만든 다음에 이어서 한다: 보이기 전에 "활성화하지 않음"을
/// 걸고 자리를 잡아야 포커스를 뺏거나 엉뚱한 곳에 번쩍이지 않는다(04 문서 5절).
fn sync_float() {
    enum Do {
        Nothing,
        Wait(slint::Weak<FloatWindow>),
        Show { win: slint::Weak<FloatWindow>, hwnd: Option<isize>, saved: Option<FloatPlace> },
        Hide(slint::Weak<FloatWindow>),
    }
    let step = with_app(|a| {
        let want = a.ctl.float_visible() && !a.quitting;
        if want && a.float.is_none() {
            match FloatWindow::new() {
                Ok(w) => a.adopt_float(w),
                Err(e) => {
                    a.ctl.push_notice(text::float_failed(&e.to_string()));
                    return Do::Nothing;
                }
            }
        }
        let Some(w) = &a.float else { return Do::Nothing };
        if want != a.float_shown {
            if !want {
                a.float_shown = false;
                return Do::Hide(w.as_weak());
            }
            if hwnd_of(w.window()).is_none() {
                return Do::Wait(w.as_weak());
            }
            a.float_shown = true;
            return Do::Show { win: w.as_weak(), hwnd: a.float_hwnd, saved: a.ctl.float_place() };
        }
        Do::Nothing
    });
    let Some(step) = step else {
        // 다른 처리가 앱 상태를 빌린 중이다(위 `later`와 같은 경우). 곧 다시 한다.
        Timer::single_shot(Duration::from_millis(5), sync_float);
        return;
    };
    match step {
        Do::Nothing => {}
        Do::Hide(w) => {
            if let Some(w) = w.upgrade() {
                let _ = w.hide();
            }
        }
        Do::Wait(w) => {
            use slint::winit_030::WinitWindowAccessor;
            let _ = slint::spawn_local(async move {
                let Some(w) = w.upgrade() else { return };
                if w.window().winit_window().await.is_ok() {
                    sync_float();
                }
            });
        }
        Do::Show { win, hwnd, saved } => {
            let Some(w) = win.upgrade() else { return };
            let hwnd = hwnd.or_else(|| hwnd_of(w.window()).filter(|h| floating::make_floating(*h)));
            if let Some(h) = hwnd {
                if let Some((x, y)) = float::place(saved, &floating::monitors()) {
                    floating::move_window(h, x, y);
                }
                paint::float_ready(h);
            }
            let _ = w.show();
            if let Some(h) = hwnd {
                fit_float(h);
            }
            with_app(|a| {
                a.float_hwnd = hwnd;
                a.write_probe();
            });
        }
    }
}

/// 플로팅 창의 바깥 크기를 배율에 맞춘다. winit은 창을 제목 표시줄이 있는 크기로 만든 뒤 테두리만 없애서, 만든 직후에는
/// 창이 그만큼(200%에서 26×71 px) 크다.
fn fit_float(h: isize) {
    let (w, ht) = float::size_at(floating::window_dpi(h));
    if floating::window_rect(h).is_some_and(|r| (r.width(), r.height()) != (w, ht)) {
        floating::resize_window(h, w, ht);
    }
}

/// 끌어서 옮기기: 누른 점이 마우스를 따라오게 창을 옮긴다(논리 px만큼).
fn drag_float(dx: f32, dy: f32) {
    let Some(Some((h, scale))) = with_app(|a| Some((a.float_hwnd?, a.float.as_ref()?.window().scale_factor()))) else { return };
    let Some(r) = floating::window_rect(h) else { return };
    let (px, py) = ((dx * scale).round() as i32, (dy * scale).round() as i32);
    if (px, py) != (0, 0) {
        floating::move_window(h, r.left + px, r.top + py);
    }
}

/// 끌기를 놓음: 화면 밖으로 나갔으면 안으로 들이고 자리를 기억한다. 누르기만 했으면(자리가 그대로면) 쓰지 않는다.
fn drop_float() {
    let Some(Some(h)) = with_app(|a| a.float_hwnd) else { return };
    let Some(r) = floating::window_rect(h) else { return };
    let monitors = floating::monitors();
    let (x, y) = float::pull_in(r, &monitors);
    if (x, y) != (r.left, r.top) {
        floating::move_window(h, x, y);
    }
    let place = FloatPlace::of(floating::Rect::at(x, y, r.width(), r.height()), &monitors);
    with_app(|a| {
        if let Some(p) = place.filter(|p| a.ctl.float_place() != Some(*p)) {
            a.ctl.save_float_place(p);
            a.write_probe();
        }
    });
}

/// 모니터를 꽂거나 뽑았거나 해상도·배율이 바뀜: 저장한 자리를 기준으로 다시 놓는다(그 모니터가 돌아오면 제자리로).
fn replace_float() {
    let Some(Some((h, saved))) = with_app(|a| a.float_hwnd.filter(|_| a.float_shown).map(|h| (h, a.ctl.float_place()))) else { return };
    if let Some((x, y)) = float::place(saved, &floating::monitors()) {
        floating::move_window(h, x, y);
    }
    fit_float(h);
    with_app(|a| a.write_probe());
}

impl App {
    /// 새로 만든 플로팅 창을 앱에 붙인다: 동작 연결, 지금 시간과 색.
    fn adopt_float(&mut self, w: FloatWindow) {
        w.on_open_main(|| window_cmd("show"));
        w.on_drag(drag_float);
        w.on_dropped(drop_float);
        w.set_time(s(&self.ctl.timer_view().time));
        set_strings(w.global::<Str>(), lang::current());
        {
            use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
            w.window().on_winit_window_event(|_, e| {
                if matches!(e, WindowEvent::RedrawRequested) {
                    paint::drawing_float();
                }
                EventResult::Propagate
            });
        }
        paint::attach_float(&w);
        self.float = Some(w);
    }

    fn mode(&self) -> Mode {
        mode_of(self.main.global::<Ui>().get_mode())
    }

    /// 지금 모드·테마·사용자 색을 창들에 칠한다. `smooth`면 서서히([`paint`]).
    fn apply_colors(&self, mode: Mode, smooth: bool) {
        let dark = self.main.global::<Theme>().get_dark();
        paint::set(colors::palette(&self.ctl.prefs().colors, mode, dark), smooth);
    }

    /// 화면 언어: 실행 인자 → 설정 → 시스템. 바뀌었으면 창·트레이의 고정 문구를 바꾼다(값이 든 문구는 다음 refresh가).
    fn apply_lang(&mut self) {
        let l = self.lang_override.or(self.ctl.prefs().lang).unwrap_or_else(takt_platform::system_language);
        lang::set(l);
        if self.applied_lang == Some(l) {
            return;
        }
        self.applied_lang = Some(l);
        fonts::set_fallbacks(l);
        set_strings(self.main.global::<Str>(), l);
        set_strings(self.tray.global::<Str>(), l);
        if let Some(f) = &self.float {
            set_strings(f.global::<Str>(), l);
        }
        self.main.global::<Ui>().set_presets(model(preset_items()));
    }

    /// 메인 창이 자리를 비웠는지(최소화·닫힘) controller에 알린다. 바뀌었으면 다시 그린다.
    fn update_away(&mut self) {
        let before = self.ctl.float_visible();
        self.ctl.set_main_away(self.minimized || self.closed_to_tray);
        if self.ctl.float_visible() != before {
            self.refresh(true);
        }
    }

    /// 최소화·되돌리기는 따로 알려 주는 창 사건이 없어 크기·포커스 사건 뒤에 물어본다.
    fn check_minimized(&mut self) {
        use slint::winit_030::WinitWindowAccessor;
        let now = self.main.window().with_winit_window(|w| w.is_minimized().unwrap_or(false)).unwrap_or(false);
        if now != self.minimized {
            self.minimized = now;
            self.update_away();
        }
    }

    fn visible(&self) -> bool {
        self.main.window().is_visible()
    }

    /// 동작 하나 → controller → 다시 그리기.
    fn cmd(&mut self, cmd: Cmd) {
        let is_add = matches!(cmd, Cmd::AddTask(_)) || matches!(&cmd, Cmd::EscapeInput { editing: false, text } if !text.trim().is_empty() && self.ctl.prefs().vim);
        let prefs_before = self.ctl.prefs().clone();
        let palette_before = self.ctl.palette_open();
        let page_before = self.ctl.page();
        // 기록 화면에서 마우스로 한 일(할 일 고르기 열고 닫기, 할당, 삭제)은 줄을 없애거나 키를 받을 자리를 바꾼다.
        // 설정의 새 버전 줄도 건너뛰면 사라진다.
        let row_moved =
            matches!(cmd, Cmd::AssignOpen(_) | Cmd::AssignChoose(_) | Cmd::AssignClose | Cmd::DeleteRecord(_) | Cmd::RecordFilter { .. } | Cmd::SkipUpdate);
        let is_begin_edit = if let Cmd::BeginEdit(id) = cmd { Some(id) } else { None };
        let is_update = matches!(cmd, Cmd::SetUpdateCheck(_) | Cmd::CheckUpdate | Cmd::RestoreBackup);
        let is_toggle = cmd == Cmd::Toggle || cmd == Cmd::Press(ClickKey::Start);
        let events = self.ctl.handle(cmd);
        // 마우스로 누른 단추는 Slint가 이미 눌린 모양을 보였다.
        self.ctl.take_pressed();
        if is_add && self.ctl.last_ok {
            self.main.set_add_text(SharedString::new());
        }
        if is_toggle {
            self.ctl.completed_unseen = false;
        }
        if self.ctl.prefs().lang != prefs_before.lang {
            self.apply_lang();
        }
        if is_update {
            self.drive_update();
        }
        self.after(events, true);
        if let (Some(_), true) = (is_begin_edit, self.ctl.last_ok) {
            self.begin_edit_ui();
        }
        if self.ctl.prefs() != &prefs_before {
            self.apply_theme();
        }
        // 화면이 바뀌면 포커스도 그 화면으로: 가려진 단추에 남으면 다음 키(Esc 등)가 사라진다(마우스로 설정을 연 경우 등, 7단계에서 고침).
        if (palette_before && !self.ctl.palette_open()) || self.ctl.page() != page_before || row_moved {
            self.main.invoke_focus_normal();
        }
        if self.ctl.take_quit() {
            // 팔레트의 `:quit`: 트레이 메뉴의 종료와 같은 길(이 처리가 끝난 뒤에).
            Timer::single_shot(Duration::ZERO, || window_cmd("quit"));
        }
        // 키로 누른 단추가 사라지는 단추(안내 줄, 팝업의 할 일 등)였으면 포커스를 기본 자리로.
        // 팝업은 닫힐 때 연 단추로 포커스를 돌려주므로(그 줄은 곧 사라질 수 있다) 이 처리가 끝난 뒤에 한다.
        if self.main.global::<FocusTrack>().get_transient() && self.visible() {
            Timer::single_shot(Duration::from_millis(0), || {
                with_app(|a| a.main.invoke_focus_normal());
            });
        }
    }

    /// 새 버전을 물을 때면 묻고, 아니면 그때 다시 본다. 묻는 일은 다른 스레드가 하므로 화면은 기다리지 않는다.
    fn drive_update(&mut self) {
        self.update_timer.stop();
        if !self.ctl.prefs().update_on {
            self.update_stop.store(true, Ordering::Relaxed);
        }
        let Some(site) = &self.update_site else { return };
        match self.ctl.next_update() {
            Next::Idle => {}
            Next::Wait(ms) => {
                // PC 시각이 바뀌거나 오래 잠들어도 맞도록 적어도 한 시간에 한 번은 다시 센다.
                let ms = ms.clamp(1, 3_600_000) as u64;
                self.update_timer.start(TimerMode::SingleShot, Duration::from_millis(ms), || later(|a| a.drive_update()));
            }
            Next::Start => {
                self.update_stop = Arc::default();
                let (site, stop) = (site.clone(), self.update_stop.clone());
                let ask = move || {
                    let got = update::fetch(&site, &|| !stop.load(Ordering::Relaxed));
                    let _ = slint::invoke_from_event_loop(move || later(move |a| a.update_finished(got)));
                };
                if std::thread::Builder::new().name("takt-update".into()).stack_size(512 * 1024).spawn(ask).is_err() {
                    later(|a| a.update_finished(None));
                }
            }
        }
    }

    fn update_finished(&mut self, got: Option<update::Release>) {
        self.ctl.update_finished(got);
        self.drive_update();
        self.refresh(true);
    }

    /// 수정 칸에 제목을 넣고 포커스를 준다.
    fn begin_edit_ui(&mut self) {
        if let Some(v) = &self.last {
            if let Some((_, title, _)) = &v.editing {
                self.main.set_edit_text(title.as_str().into());
                self.main.invoke_focus_edit();
            }
        }
    }

    /// 입력 칸 밖의 키 하나(Normal). 처리했으면 true.
    fn key(&mut self, text: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        let input = KeyInput { text: text.to_string(), ctrl, alt, shift, physical: PHYS.with(|p| p.get()) };
        let help_before = self.ctl.help_open();
        let prefs_before = self.ctl.prefs().clone();
        let on_settings = self.ctl.page() == Page::Settings;
        let (outcome, events) = self.ctl.key(&input);
        if outcome == KeyOutcome::Ignored {
            return false;
        }
        // 설정을 키로 바꿨으면 마우스로 바꿨을 때와 같은 뒷일을 한다(언어, 테마, 새 버전 확인).
        if self.ctl.prefs().lang != prefs_before.lang {
            self.apply_lang();
        }
        if on_settings {
            self.drive_update();
        }
        // 키(Space, Ctrl+R, r)로 시작·초기화를 눌렀으면 그 단추를 잠깐 눌린 모양으로.
        if let Some(k) = self.ctl.take_pressed() {
            let ui = self.main.global::<Ui>();
            match k {
                ClickKey::Start => ui.set_start_flash(ui.get_start_flash() + 1),
                ClickKey::Reset => ui.set_reset_flash(ui.get_reset_flash() + 1),
            }
        }
        self.after(events, true);
        match outcome {
            KeyOutcome::Refocus => self.main.invoke_focus_normal(),
            KeyOutcome::FocusAdd => self.main.invoke_focus_add(),
            KeyOutcome::FocusEdit => self.begin_edit_ui(),
            KeyOutcome::FocusPalette => self.main.invoke_focus_palette(),
            KeyOutcome::FocusColor => self.main.invoke_focus_color(),
            KeyOutcome::OpenRelease => Timer::single_shot(Duration::ZERO, open_release),
            KeyOutcome::Scroll(lines) => self.main.invoke_scroll_by(lines),
            KeyOutcome::Handled | KeyOutcome::Ignored => {}
        }
        // 도움말을 열고 닫을 때는 포커스를 그 화면으로(가려진 단추에 포커스가 남으면 다음 키가 사라진다)
        if self.ctl.help_open() != help_before {
            self.main.invoke_focus_normal();
        }
        if self.ctl.prefs() != &prefs_before {
            self.apply_theme();
        }
        true
    }

    /// 테마: 설정(또는 실행 인자) + Windows 앱 모드 → 색표와 창 제목 표시줄(다크면 어둡게).
    fn apply_theme(&mut self) {
        let pref = self.theme_override.unwrap_or(self.ctl.prefs().theme);
        let dark = pref.is_dark(takt_platform::system_prefers_dark());
        if self.applied_theme == Some((dark, pref)) {
            return;
        }
        self.main.global::<Theme>().set_dark(dark);
        // 카드·글자가 그 자리에서 바뀌므로 바탕도 함께 바로 바꾼다.
        self.apply_colors(self.mode(), false);
        use slint::winit_030::{winit::window::Theme as WTheme, WinitWindowAccessor};
        // 시스템을 따를 때는 winit에 맡긴다(Windows 설정이 바뀌면 제목 표시줄도 따라 바뀐다).
        let wt = match pref {
            ThemePref::System => None,
            _ if dark => Some(WTheme::Dark),
            _ => Some(WTheme::Light),
        };
        let applied = self
            .main
            .window()
            .with_winit_window(|w| {
                w.set_theme(wt);
                // winit은 문서에 없는 방법으로 칠한다. 문서에 있는 DWM 속성도 직접 맞춘다(Windows 11).
                use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(h) = w.window_handle() {
                    if let RawWindowHandle::Win32(h) = h.as_raw() {
                        takt_platform::set_dark_title_bar(h.hwnd.get(), dark);
                    }
                }
            })
            .is_some();
        // 창이 아직 없으면(트레이로 시작) 창을 보일 때 다시 한다.
        self.applied_theme = applied.then_some((dark, pref));
        // 다크 여부를 다시 정했으니 제목 표시줄 모드 색도 다시 칠한다.
        if applied {
            paint::redo_caption();
        }
    }

    /// 울릴 소리가 있으면 울린다(AC-18: 완료 한 번에 한 번). 단추 클릭음도.
    fn play_sound(&mut self) {
        // 시험용 TAKT_SILENT: 세기만 하고 실제로 울리지 않는다(시험이 사용자 PC에서 소리를 내지 않게).
        let silent = std::env::var_os("TAKT_SILENT").is_some();
        let bell = self.ctl.take_sound();
        let click = self.ctl.take_click();
        // 같은 처리에서 둘 다 나오면(누른 순간 마침 완료) 알림음을 남긴다: 한 번에 하나만 울리므로 클릭음이 끊지 않게.
        if let (Some(c), None) = (click, bell) {
            if !silent {
                takt_platform::sound::play_click(c.key, c.volume);
            }
            self.clicks_played += 1;
            self.last_click = if c.key == ClickKey::Start { "start" } else { "reset" }.to_string();
        }
        if let Some(r) = bell {
            if !silent {
                takt_platform::sound::play(r.voice, r.cue, r.volume);
            }
            self.sounds_played += 1;
            self.last_sound = format!("{}:{}", r.voice.id(), if r.cue == SoundCue::FocusDone { "focus" } else { "break" });
        }
    }

    fn after(&mut self, events: Vec<Event>, full: bool) {
        if self.visible() {
            self.ctl.completed_unseen = false;
        }
        self.play_sound();
        let full = full || !events.is_empty();
        self.refresh(full);
    }

    fn tick(&mut self) {
        let events = self.ctl.tick();
        self.after(events, false);
    }

    /// 화면·트레이를 맞추고 다음에 깨어날 때를 정한다. `full`이 아니면 초마다 바뀌는 부분만.
    fn refresh(&mut self, full: bool) {
        let visible = self.visible();
        if visible && self.applied_theme.is_none() {
            self.apply_theme(); // 창(winit)이 늦게 만들어지면 여기서 제목 표시줄을 맞춘다
        }
        if full || self.last.is_none() {
            let v = self.ctl.view();
            self.apply_view(&v);
            // 키로 눌러 포커스가 있던 안내 줄 단추가 사라졌으면 포커스를 기본 자리로(Slint는 사라진 요소에 포커스를 남긴다).
            let sig = (v.confirm.is_some(), v.undo.is_some(), v.notice.is_some(), v.length_note.is_empty(), v.editing.is_some());
            let changed = sig != self.transient_sig;
            self.transient_sig = sig;
            self.last = Some(v);
            if changed && self.main.global::<FocusTrack>().get_transient() && self.visible() {
                self.main.invoke_focus_normal();
            }
        }
        let t = self.ctl.timer_view();
        if self.last_timer.as_ref() != Some(&t) {
            let ui = self.main.global::<Ui>();
            ui.set_time(s(&t.time));
            ui.set_running(t.status == Status::Running);
            self.main.set_win_title(s(&t.title));
            if let Some(f) = &self.float {
                f.set_time(s(&t.time));
            }
            self.tray.set_tip(s(&t.tray_tip));
            self.tray.set_status(s(&t.tray_status));
            self.last_timer = Some(t);
        }
        self.tray.set_done_mark(self.ctl.completed_unseen && !visible);
        let float_visible = self.ctl.float_visible();
        self.schedule(visible || float_visible);
        if float_visible != self.float_shown {
            Timer::single_shot(Duration::ZERO, sync_float);
        }
        if let Some(d) = &mut self.discord {
            // 바뀐 것이 없으면 아무 일도 하지 않는다. 보내는 것은 다른 스레드가 한다.
            d.set(self.ctl.prefs().discord_on, self.ctl.activity());
        }
        self.write_probe();
    }

    fn apply_view(&self, v: &View) {
        let ui = self.main.global::<Ui>();
        let old = self.last.as_ref();
        ui.set_mode(mode_index(v.mode));
        // 보이는 창이 없으면 섞지 않고 바로 둔다.
        self.apply_colors(v.mode, old.is_some() && (self.visible() || self.float_shown));
        ui.set_primary(s(&v.primary));
        ui.set_status_line(s(&v.status_line));
        ui.set_can_adjust(v.can_adjust_length);
        ui.set_length_note(s(&v.length_note));
        let snap_cycle: Vec<&str> = v.cycle.split(" / ").collect();
        ui.set_cycle_count(snap_cycle.first().and_then(|x| x.parse().ok()).unwrap_or(0));
        ui.set_cycle_interval(snap_cycle.get(1).and_then(|x| x.parse().ok()).unwrap_or(4));
        ui.set_next_break(s(&v.next_break));
        ui.set_session_target(s(&v.session_target));
        if old.map(|o| &o.tasks) != Some(&v.tasks) {
            let mut rows: Vec<TaskItem> = v.tasks.iter().map(task_item).collect();
            // 완료·삭제로 한 줄이 빠졌으면 그 줄을 잠깐 남겨 체크가 튀고 접히는 모습을 보인 뒤 뺀다(0.34초).
            // 마우스(체크 상자, ×)와 키(x, Ctrl+Enter, dd, Delete)가 같은 길로 온다.
            if let Some((k, gone)) = old.and_then(|o| leaving_row(&o.tasks, &v.tasks)) {
                if self.main.global::<Theme>().get_motion_ready() && self.visible() {
                    let mut it = task_item(gone);
                    it.leaving = true;
                    it.cursor = false;
                    it.done = v.done_tasks.iter().any(|d| d.id == gone.id);
                    rows.insert(k, it);
                    Timer::single_shot(Duration::from_millis(340), || {
                        with_app(|a| a.settle_tasks());
                    });
                }
            }
            sync_model(&self.tasks_model, rows, |r| r.id);
        }
        if old.map(|o| &o.done_tasks) != Some(&v.done_tasks) {
            sync_model(&self.done_model, v.done_tasks.iter().map(task_item).collect(), |r| r.id);
        }
        let has_cursor = v.done_toggle_cursor || v.tasks.iter().chain(v.show_done.then_some(&v.done_tasks).into_iter().flatten()).any(|t| t.cursor);
        ui.set_has_cursor(has_cursor);
        ui.set_done_cursor(v.done_toggle_cursor);
        ui.set_show_done(v.show_done);
        ui.set_editing(v.editing.is_some());
        ui.set_edit_estimate(text::estimate(v.editing.as_ref().and_then(|e| e.2)).into());
        ui.set_page(page_index(v.page));
        if old.map(|o| &o.records) != Some(&v.records) {
            // 줄 요소를 살려 둔다: 붙이거나 지운 뒤에도 커서 줄의 포커스가 남는다(할 일 목록과 같다).
            sync_model(&self.records_model, v.records.iter().map(record_item).collect(), |r| r.id);
        }
        ui.set_record_has_cursor(v.records.iter().any(|r| r.cursor));
        ui.set_unassigned_only(v.unassigned_only);
        ui.set_unassigned_count(v.unassigned_count as i32);
        ui.set_assign_open(v.assign.is_some());
        if old.map(|o| &o.assign) != Some(&v.assign) {
            let a = v.assign.clone().unwrap_or_default();
            ui.set_assign_title(s(&a.title));
            ui.set_assign_pick(a.rows.iter().position(|r| r.picked).unwrap_or(0) as i32);
            ui.set_assign_rows(model(a.rows.iter().map(|r| AssignItem { title: s(&r.title), picked: r.picked, unassign: r.unassign }).collect()));
        }
        if let Some(st) = v.setting {
            ui.set_s_row(srow(st.row));
            ui.set_s_button(st.button as i32);
            ui.set_color_target(Target::ALL.iter().position(|t| *t == st.color_target).unwrap_or(0) as i32);
            ui.set_preset_pick(st.preset as i32);
        }
        ui.set_confirm_discard(v.confirm_discard);
        if old.map(|o| &o.choices) != Some(&v.choices) {
            ui.set_choices(model(v.choices.iter().map(|c| ChoiceItem { id: c.task_id as i32, title: c.title.as_str().into() }).collect()));
        }
        ui.set_s_focus((v.settings.focus_ms / 60_000) as i32);
        ui.set_s_short((v.settings.short_break_ms / 60_000) as i32);
        ui.set_s_long((v.settings.long_break_ms / 60_000) as i32);
        ui.set_s_interval(v.settings.long_break_interval as i32);
        ui.set_s_auto_breaks(v.settings.auto_start_breaks);
        ui.set_s_auto_focus(v.settings.auto_start_focus);
        ui.set_confirm_text(s(v.confirm.as_deref().unwrap_or("")));
        ui.set_undo_text(s(v.undo.as_deref().unwrap_or("")));
        ui.set_notice_text(s(v.notice.as_deref().unwrap_or("")));
        ui.set_close_hint(self.ctl.has_close_hint());
        ui.set_restore_offer(s(v.restore_offer.as_deref().unwrap_or("")));
        // 5단계: 화면 설정, 키 도움말
        let p = &v.prefs;
        ui.set_theme_pref(theme_index(p.theme));
        ui.set_lang_name(s(p.lang.map(Lang::name).unwrap_or_else(|| pick("시스템", "System"))));
        ui.set_vim(p.vim);
        ui.set_close_quits(p.close == CloseAction::Quit);
        ui.set_sound_on(p.sound_on);
        ui.set_click_on(p.click_on);
        ui.set_volume(p.volume as i32);
        ui.set_focus_voice(s(p.focus_voice.label()));
        ui.set_break_voice(s(p.break_voice.label()));
        // 6단계: 플로팅, 색, 자동 실행, 명령어 팔레트
        ui.set_float_on(v.float_visible);
        ui.set_float_auto(p.float_auto);
        self.tray.set_floating(v.float_visible);
        ui.set_discord_on(p.discord_on);
        ui.set_update_on(p.update_on);
        let u = v.update.unwrap_or_default();
        ui.set_update_found(u.found.map(|r| text::update_found(&r.number())).unwrap_or_default().into());
        ui.set_update_answer(s(text::update_answer(u.manual)));
        ui.set_update_checking(u.manual == Manual::Checking);
        ui.set_autostart_known(v.autostart.is_some() || (v.page != Page::Settings && ui.get_autostart_known()));
        ui.set_autostart_on(v.autostart.unwrap_or(false));
        if v.page == Page::Settings {
            let dark = self.main.global::<Theme>().get_dark();
            let items: Vec<ColorItem> = Target::ALL
                .into_iter()
                .map(|t| ColorItem {
                    shown: slint_color(colors::shown(&p.colors, t, v.mode, dark)),
                    value: s(&colors::value(&p.colors, t, v.mode).hex()),
                    custom: p.colors.get(t).is_some(),
                    adjusted: colors::was_darkened(&p.colors, t),
                })
                .collect();
            if !ui.get_colors().iter().eq(items.iter().cloned()) {
                ui.set_colors(model(items));
            }
        }
        ui.set_palette_open(v.palette.is_some());
        let pal = v.palette.clone().unwrap_or_default();
        if self.main.get_palette_text() != pal.input.as_str() {
            self.main.set_palette_text(s(&pal.input));
            self.main.invoke_place_cursor(3, pal.input.len() as i32);
        }
        ui.set_palette_error(s(&pal.error));
        if old.and_then(|o| o.palette.as_ref()).map(|o| &o.rows) != Some(&pal.rows) {
            ui.set_palette_rows(model(
                pal.rows.iter().map(|r| PaletteItem { usage: s(&r.usage), help: s(&r.help), picked: r.picked }).collect(),
            ));
        }
        ui.set_help_open(v.help.is_some());
        if let Some(rows) = &v.help {
            if old.and_then(|o| o.help.as_ref()) != Some(rows) {
                ui.set_help_rows(model(
                    rows.iter()
                        .map(|r| HelpItem { group: s(&r.group), label: s(&r.label), standard: s(&r.standard), vim: s(&r.vim) })
                        .collect(),
                ));
            }
        }
        self.tray.set_primary(s(&v.primary));
    }

    /// 빠지는 줄을 다 보여 준 뒤 실제 목록에 맞춘다(그 줄 요소를 뺀다).
    fn settle_tasks(&self) {
        if let Some(v) = &self.last {
            sync_model(&self.tasks_model, v.tasks.iter().map(task_item).collect(), |r| r.id);
        }
    }

    /// `visible`: 초마다 바뀌는 숫자가 보이는지(메인 창 또는 플로팅 창).
    fn schedule(&mut self, visible: bool) {
        self.tick.stop();
        if let Some(ms) = self.ctl.next_wake_in_ms(visible) {
            // 초 경계를 살짝 넘겨 깨어나야 숫자가 바뀐 뒤를 그린다.
            self.tick.start(TimerMode::SingleShot, Duration::from_millis(ms as u64 + 3), || {
                with_app(|a| a.tick());
            });
        }
    }

    fn show_main(&mut self, bring_to_front: bool) {
        let _ = self.main.show();
        // 창 제목 표시줄도 테마에 맞춘다(Windows가 그리는 부분). 숨은 사이 Windows 설정이 바뀌었을 수 있어 다시 본다.
        self.applied_theme = None;
        self.apply_theme();
        THEME_DONE.with(|t| t.set(self.applied_theme.is_some()));
        self.main.window().set_minimized(false);
        if bring_to_front {
            use slint::winit_030::WinitWindowAccessor;
            self.main.window().with_winit_window(|w| w.focus_window());
        }
        self.ctl.completed_unseen = false;
        self.minimized = false;
        self.closed_to_tray = false;
        self.ctl.set_main_away(false);
        self.refresh(true);
    }

    fn hide_main(&mut self) {
        let _ = self.main.hide();
        self.main_closed();
    }

    /// 메인 창이 닫혀 트레이로 갔다.
    fn main_closed(&mut self) {
        self.closed_to_tray = true;
        self.ctl.set_main_away(true);
        self.refresh(true);
    }

    fn quit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.tick.stop();
        self.ctl.shutdown(); // AC-10: 일시정지로 저장
        self.close_discord();
        self.write_probe();
        let _ = slint::quit_event_loop();
    }

    /// 끝날 때 Discord의 표시를 지운다. Discord가 답하지 않아도 0.3초까지만 기다린다.
    fn close_discord(&mut self) {
        if let Some(d) = &mut self.discord {
            d.close(Duration::from_millis(300));
        }
    }

    fn write_probe(&self) {
        let Some(path) = &self.probe else { return };
        let v = match &self.last {
            Some(v) => v,
            None => return,
        };
        let t = self.last_timer.as_ref();
        let json = format!(
            "{{\"pid\":{},\"startup_ms\":{:.1},\"mode\":\"{}\",\"status\":\"{}\",\"remaining_ms\":{},\"time\":{},\"page\":{},\"visible\":{},\"tasks\":{},\"done_tasks\":{},\"show_done\":{},\"records\":{},\"unassigned\":{},\"confirm\":{},\"undo\":{},\"notice\":{},\"title\":{},\"tray_tip\":{},\"tray_done\":{},\"editing\":{},\"session_target\":{},\"cycle\":{},\"quitting\":{},\"cursor\":{},\"help\":{},\"dark\":{},\"theme\":\"{}\",\"vim\":{},\"close\":\"{}\",\"sound_on\":{},\"volume\":{},\"focus_voice\":\"{}\",\"break_voice\":\"{}\",\"sounds_played\":{},\"last_sound\":{},\"clicks_played\":{},\"last_click\":{},\"click_on\":{},\"focus\":{},\"typing\":{},\"float\":{},\"palette\":{},\"colors\":{},\"autostart\":{},\"note\":{},\"discord\":{},\"update\":{},\"add_text\":{},\"edit_text\":{},\"preedit\":{},\"keys\":{}}}",
            std::process::id(),
            self.startup_ms,
            v.mode.as_str(),
            t.map(|t| t.status).unwrap_or(v.status).as_str(),
            v.remaining_ms,
            json_str(t.map(|t| t.time.as_str()).unwrap_or(&v.time)),
            page_index(v.page),
            self.visible(),
            json_list(v.tasks.iter().map(|t| format!("{{\"id\":{},\"title\":{},\"selected\":{},\"progress\":{},\"time\":{}}}", t.id, json_str(&t.title), t.selected, json_str(&t.progress), json_str(&t.time)))),
            json_list(v.done_tasks.iter().map(|t| format!("{{\"id\":{},\"title\":{}}}", t.id, json_str(&t.title)))),
            v.show_done,
            json_list(v.records.iter().map(|r| format!("{{\"id\":{},\"task\":{},\"length\":{}}}", r.id, json_str(&r.task_title), json_str(&r.length)))),
            v.unassigned_count,
            json_str(v.confirm.as_deref().unwrap_or("")),
            json_str(v.undo.as_deref().unwrap_or("")),
            json_str(v.notice.as_deref().unwrap_or("")),
            json_str(t.map(|t| t.title.as_str()).unwrap_or("")),
            json_str(t.map(|t| t.tray_tip.as_str()).unwrap_or("")),
            self.ctl.completed_unseen && !self.visible(),
            v.editing.is_some(),
            json_str(&v.session_target),
            json_str(&v.cycle),
            self.quitting,
            v.tasks.iter().chain(v.done_tasks.iter()).find(|t| t.cursor).map(|t| t.id).unwrap_or(-1),
            v.help.is_some(),
            self.main.global::<Theme>().get_dark(),
            v.prefs.theme.id(),
            v.prefs.vim,
            if v.prefs.close == CloseAction::Quit { "quit" } else { "tray" },
            v.prefs.sound_on,
            v.prefs.volume,
            v.prefs.focus_voice.id(),
            v.prefs.break_voice.id(),
            self.sounds_played,
            json_str(&self.last_sound),
            self.clicks_played,
            json_str(&self.last_click),
            v.prefs.click_on,
            json_str(&self.main.global::<FocusTrack>().get_name()),
            self.main.get_typing(),
            self.float_probe(),
            match &v.palette {
                Some(p) => format!(
                    "{{\"input\":{},\"error\":{},\"rows\":{}}}",
                    json_str(&p.input),
                    json_str(&p.error),
                    json_list(p.rows.iter().map(|r| format!("{{\"usage\":{},\"picked\":{}}}", json_str(&r.usage), r.picked)))
                ),
                None => "null".into(),
            },
            {
                let c = paint::target().unwrap_or_else(|| colors::palette(&v.prefs.colors, v.mode, false));
                format!(
                    "{{\"page\":{},\"accent\":{},\"key_ink\":{},\"custom\":{}}}",
                    json_str(&c.page.hex()),
                    json_str(&c.accent.hex()),
                    json_str(&c.key_ink.hex()),
                    json_list(Target::ALL.into_iter().map(|t| json_str(&v.prefs.colors.get(t).map(Rgb::hex).unwrap_or_default())))
                )
            },
            match v.autostart {
                Some(on) => on.to_string(),
                None => "null".into(),
            },
            json_str(&v.length_note),
            match &self.discord {
                Some(d) => format!("{{\"on\":{},\"link\":\"{}\"}}", v.prefs.discord_on, d.link().as_str()),
                None => "null".into(),
            },
            match &v.update {
                Some(u) => format!(
                    "{{\"on\":{},\"found\":{},\"answer\":\"{:?}\"}}",
                    v.prefs.update_on,
                    json_str(&u.found.map(|r| r.number()).unwrap_or_default()),
                    u.manual
                ),
                None => "null".into(),
            },
            // 입력기 시험용: 입력 칸의 글자와 조합 중인 글자
            json_str(&self.main.get_add_text()),
            json_str(&self.main.get_edit_text()),
            json_str(&self.main.get_preedit()),
            // 키보드 시험용: 커서가 선 자리들
            keys_json(v),
        );
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

impl App {
    /// probe의 플로팅 부분: 보이는지, 저절로 띄우는 설정, 창 핸들, 자리.
    fn float_probe(&self) -> String {
        let r = self.float_hwnd.and_then(floating::window_rect).unwrap_or_default();
        format!(
            "{{\"on\":{},\"pinned\":{},\"auto\":{},\"hwnd\":{},\"rect\":[{},{},{},{}],\"away\":{},\"time\":{}}}",
            self.float_shown,
            self.ctl.prefs().float_on,
            self.ctl.prefs().float_auto,
            self.float_hwnd.unwrap_or(0),
            r.left,
            r.top,
            r.right,
            r.bottom,
            self.minimized || self.closed_to_tray,
            json_str(&self.float.as_ref().map(|f| f.get_time().to_string()).unwrap_or_default())
        )
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn do_cmd(cmd: Cmd) {
    with_app(|a| a.cmd(cmd));
}

/// 두 번째 실행·트레이가 보내는 창 명령.
fn window_cmd(c: &str) {
    with_app(|a| match c {
        "show" => a.show_main(true),
        "hide" => a.hide_main(),
        "toggle" => {
            a.cmd(Cmd::Toggle);
        }
        "float" => a.cmd(Cmd::ToggleFloat),
        "about" => {
            a.cmd(Cmd::Help(false));
            a.cmd(Cmd::Page(Page::About));
            a.show_main(true);
            a.main.invoke_focus_normal();
        }
        "quit" => a.quit(),
        _ => {}
    });
}

/// 알리고 있는 새 버전의 릴리스 페이지를 연다(설정의 단추, 그 줄에서 Enter).
fn open_release() {
    // 브라우저를 부르는 동안에는 앱 상태를 빌리지 않는다.
    let Some(Some(r)) = with_app(|a| a.last.as_ref()?.update?.found) else { return };
    if let Err(e) = update::open_page(&r) {
        with_app(|a| {
            a.ctl.push_notice(text::open_failed(&e.to_string()));
            a.refresh(true);
        });
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(h: isize, creation: *mut u64, exit: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn GetSystemTimePreciseAsFileTime(t: *mut u64);
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }

    /// 프로세스가 만들어진 뒤 지난 시간(기동 시간 측정, 2단계와 같은 방법).
    pub fn ms_since_process_start() -> f64 {
        let (mut c, mut e, mut k, mut u, mut now) = (0u64, 0u64, 0u64, 0u64, 0u64);
        unsafe {
            GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
            GetSystemTimePreciseAsFileTime(&mut now);
        }
        (now.saturating_sub(c)) as f64 / 10_000.0
    }

    pub fn error_box(text: &str) {
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        unsafe { MessageBoxW(0, w(text).as_ptr(), w(takt_core::APP_NAME).as_ptr(), 0x10) };
    }
}

/// 창을 띄울 수 없을 때의 오류 상자. 닫을 때까지 기다린다.
fn error_box(text: &str) {
    #[cfg(windows)]
    win::error_box(text);
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// 시안·시연용 예시 데이터(새로 만든 저장 파일에만).
fn seed_demo(ctl: &mut Controller<SystemClock>) {
    let svc = ctl.service();
    let wall = svc.now().wall_ms;
    let store = svc.store_mut();
    let titles = [
        (pick("보고서 초안 쓰기", "Draft the report"), Some(4u32)),
        (pick("메일 답장 정리", "Reply to emails"), Some(1)),
        (pick("발표 자료 그림 고치기", "Fix the slide images"), Some(3)),
        (pick("읽을거리: 회의록", "Read: meeting notes"), None),
    ];
    let mut ids = Vec::new();
    for (t, e) in titles {
        ids.push(store.add_task(t, e, wall).unwrap());
    }
    let done = store.add_task(pick("주간 계획 세우기", "Plan the week"), Some(2), wall).unwrap();
    let mut recs = Vec::new();
    let m = 60_000i64;
    for (i, (task, mins_ago)) in
        [(Some(ids[0]), 30i64), (Some(ids[0]), 70), (None, 110), (Some(done), 26 * 60), (Some(done), 27 * 60), (None, 28 * 60), (Some(ids[2]), 50 * 60)]
            .iter()
            .enumerate()
    {
        recs.push(takt_core::FocusRecord {
            session_id: format!("demo-{}", i),
            task_id: *task,
            duration_ms: 25 * m,
            completed_at_wall_ms: wall - mins_ago * m,
        });
    }
    let state = store.load_timer().unwrap().unwrap();
    store.commit_completion(&recs, &state).unwrap();
    store.set_task_done(done, true, wall).unwrap();
    let _ = svc.select_task(Some(ids[0]));
    // 순환 2/4를 보이려고 카운터만 맞춘다(시안 전용)
    let mut st = svc.store().load_timer().unwrap().unwrap();
    st.cycle_count = 2;
    svc.store_mut().save_timer(&st).unwrap();
}

/// 이 실행이 다룰 자동 실행 등록. 시험용 키가 있으면 그것, `--data`를 준 시험·시연이면 없음.
fn autostart_entry(args: &[String]) -> Option<Autostart> {
    match (std::env::var("TAKT_AUTOSTART_KEY"), arg(args, "--data")) {
        (Ok(base), _) if !base.is_empty() => std::env::current_exe().ok().map(|exe| Autostart::under(&base, &exe)),
        (_, None) => Autostart::for_current_exe(),
        _ => None,
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data_dir = arg(&args, "--data").map(PathBuf::from).or_else(takt_platform::data_dir).unwrap_or_else(|| PathBuf::from("."));
    let db_path = data_dir.join(import::DB_FILE);
    let name = takt_platform::instance_name(&db_path);
    let old_dirs = if arg(&args, "--data").is_some() { Vec::new() } else { takt_platform::old_data_dirs() };
    let old_names: Vec<String> = old_dirs.iter().map(|d| takt_platform::instance_name(&d.join(import::DB_FILE))).collect();
    let quit = |n: &String| takt_platform::quit_and_wait(n, Duration::from_secs(15));
    // 설치·제거 프로그램이 부르는 일(7단계). 창도 데이터 폴더도 만들지 않는다.
    if args.iter().any(|a| a == "--quit-wait") {
        std::process::exit(if quit(&name) && old_names.iter().all(quit) { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--take-autostart") {
        let done = autostart_entry(&args).is_none_or(|a| a.take_over(takt_core::old_app_ids()).is_ok());
        std::process::exit(if done { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--forget-autostart") {
        let done = autostart_entry(&args).is_none_or(|a| a.forget().is_ok());
        std::process::exit(if done { 0 } else { 1 });
    }
    // 저장 파일을 열기 전에 정해, 열 때 나오는 안내도 그 언어로 만든다(설정에서 고른 언어는 controller가 열면서 바꾼다).
    let lang_override = arg(&args, "--lang").or_else(|| std::env::var("TAKT_LANG").ok()).and_then(|l| Lang::from_id(&l));
    lang::set(lang_override.unwrap_or_else(takt_platform::system_language));

    // 단일 실행(P-13): 이미 떠 있으면 그 창을 앞으로 가져오고 끝난다.
    // `--cmd quit|show|hide|toggle|float`: 떠 있는 앱에 명령만 보낸다(트레이 메뉴와 같은 동작).
    let remote = arg(&args, "--cmd");
    let start_in_tray = args.iter().any(|a| a == "--tray");
    let Some(_instance) = takt_platform::acquire_single_instance(&name) else {
        if start_in_tray && remote.is_none() {
            return Ok(()); // 이미 떠 있는데 자동 실행이 또 부른 것: 창을 불쑥 띄우지 않는다(6-4)
        }
        takt_platform::send_to_first(&name, remote.as_deref().unwrap_or("show"));
        return Ok(());
    };
    if remote.is_some() {
        return Ok(()); // 떠 있는 앱이 없으면 아무것도 하지 않는다
    }

    // 옛 이름의 앱이 떠 있으면 끝내고, 이 앱이 떠 있는 동안 다시 켜지지 못하게 표식을 쥔다. 그 뒤에 기록을 이어받는다.
    let mut _old_instances = Vec::new();
    for n in &old_names {
        let Some(held) = takt_platform::acquire_single_instance(n).or_else(|| quit(n).then(|| takt_platform::acquire_single_instance(n)).flatten()) else {
            error_box(text::old_app_running());
            return Ok(());
        };
        _old_instances.push(held);
    }
    let imported = match import::import(&data_dir, &old_dirs, &takt_platform::free_space) {
        Ok(from) => from,
        Err(e) => {
            error_box(&text::import_failed(&e.from, &e.why));
            return Ok(());
        }
    };
    let _ = std::fs::create_dir_all(&data_dir);

    let demo = args.iter().any(|a| a == "--demo");
    let opts = Options { backup: Some((data_dir.join("backups"), takt_platform::local_date())), ..Default::default() };
    let mut ctl = match Controller::open(&db_path, SystemClock, opts, takt_platform::to_local) {
        Ok(c) => c,
        Err(e) => {
            error_box(&text::data_file_failed(&db_path, &e.to_string()));
            return Ok(());
        }
    };
    if demo && ctl.service().open_info().report.created {
        seed_demo(&mut ctl);
        // 다시 열어 복원 경로를 그대로 탄다
        let opts = Options::default();
        ctl = Controller::open(&db_path, SystemClock, opts, takt_platform::to_local).expect("reopen demo");
    }
    if arg(&args, "--data").is_some() && std::env::var("TAKT_VIM").is_ok_and(|v| v == "1") {
        ctl.handle(Cmd::SetVim(true));
    }
    // 자동 실행(6-4): 다른 데이터 폴더로 돌리는 시험·시연에서는 진짜 Run 키를 다루지 않는다.
    let autostart = autostart_entry(&args);
    if let Some(a) = &autostart {
        let _ = a.take_over(takt_core::old_app_ids());
    }
    ctl.set_autostart_entry(autostart);
    if let Some(from) = imported {
        ctl.imported(from);
    }
    if let Some(p) = arg(&args, "--page").and_then(|p| p.parse::<i32>().ok()) {
        ctl.handle(Cmd::Page(page_of(p)));
        if p == 1 {
            ctl.handle(Cmd::RecordFilter { unassigned_only: false });
        }
    }

    if args.iter().any(|a| a == "--help-screen") {
        ctl.handle(Cmd::Help(true));
    }
    if args.iter().any(|a| a == "--cursor") {
        if let Some(first) = ctl.view().tasks.first().map(|t| t.id) {
            ctl.handle(Cmd::SetCursor(first));
        }
    }
    if let Some(t) = arg(&args, "--palette") {
        ctl.handle(Cmd::Palette(true));
        ctl.handle(Cmd::PaletteEdit(t));
    }
    let theme_override = if args.iter().any(|a| a == "--dark") {
        Some(ThemePref::Dark)
    } else {
        arg(&args, "--theme").and_then(|t| ThemePref::from_id(&t))
    };

    let main = MainWindow::new()?;
    let tray = Tray::new()?;
    let tasks_model = Rc::new(VecModel::<TaskItem>::default());
    let done_model = Rc::new(VecModel::<TaskItem>::default());
    main.global::<Ui>().set_tasks(ModelRc::from(tasks_model.clone()));
    main.global::<Ui>().set_done_tasks(ModelRc::from(done_model.clone()));
    let records_model = Rc::new(VecModel::<RecordItem>::default());
    main.global::<Ui>().set_records(ModelRc::from(records_model.clone()));
    if args.iter().any(|a| a == "--cursor") {
        main.global::<Theme>().set_focus_visible(true);
    }

    // ---- 화면 → 동작 ----
    let ui = main.global::<Ui>();
    ui.on_toggle(|| do_cmd(Cmd::Press(ClickKey::Start)));
    ui.on_reset(|| do_cmd(Cmd::Press(ClickKey::Reset)));
    ui.on_set_click_on(|on| do_cmd(Cmd::SetClickOn(on)));
    ui.on_switch_mode(|m| do_cmd(Cmd::SwitchMode(mode_of(m))));
    ui.on_adjust_length(|d| do_cmd(Cmd::AdjustLength(d as i64)));
    ui.on_default_length(|| do_cmd(Cmd::DefaultLength));
    ui.on_reset_cycle(|| do_cmd(Cmd::ResetCycle));
    ui.on_confirm(|yes| do_cmd(if yes { Cmd::ConfirmYes } else { Cmd::ConfirmNo }));
    ui.on_add_task(|t| do_cmd(Cmd::AddTask(t.to_string())));
    ui.on_begin_edit(|id| do_cmd(Cmd::BeginEdit(id as i64)));
    ui.on_save_edit(|t| do_cmd(Cmd::SaveEdit { title: t.to_string() }));
    ui.on_cancel_edit(|| do_cmd(Cmd::CancelEdit));
    ui.on_edit_estimate_by(|d| do_cmd(Cmd::EditEstimate(d as i64)));
    ui.on_set_done(|id, done| do_cmd(Cmd::SetDone(id as i64, done)));
    ui.on_delete_task(|id| do_cmd(Cmd::DeleteTask(id as i64)));
    ui.on_move_task(|id, up| do_cmd(Cmd::MoveTask { id: id as i64, up }));
    ui.on_click_task(|id| do_cmd(Cmd::ClickTask(id as i64)));
    ui.on_set_show_done(|on| do_cmd(Cmd::ShowDone(on)));
    ui.on_undo(|| do_cmd(Cmd::Undo));
    ui.on_set_page(|p| do_cmd(Cmd::Page(page_of(p))));
    // 7단계: 앱 정보. 설명·라이선스 파일은 설치 프로그램이 실행 파일 옆에 둔다(없으면 단추를 숨긴다).
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.set_data_dir(data_dir.display().to_string().into());
    let beside = |name: &str| std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(name))).filter(|p| p.is_file());
    let (guides, licenses) = (Lang::ALL.iter().map(|l| beside(&format!("guide.{}.html", l.id()))).collect::<Vec<_>>(), beside("licenses.txt"));
    ui.set_has_guide(guides[Lang::En.index()].is_some());
    ui.set_has_licenses(licenses.is_some());
    fn open(p: Option<&PathBuf>) {
        if let Some(Err(e)) = p.map(|p| takt_platform::open_path(p)) {
            with_app(|a| {
                a.ctl.push_notice(text::open_failed(&e.to_string()));
                a.refresh(true);
            });
        }
    }
    let dir = data_dir.clone();
    ui.on_open_data_dir(move || open(Some(&dir)));
    ui.on_open_guide(move || open(guides[lang::current().index()].as_ref().or(guides[Lang::En.index()].as_ref())));
    ui.on_open_licenses(move || open(licenses.as_ref()));
    ui.on_record_filter(|u| do_cmd(Cmd::RecordFilter { unassigned_only: u }));
    ui.on_open_assign(|rec| do_cmd(Cmd::AssignOpen(rec as i64)));
    ui.on_assign_choose(|i| do_cmd(Cmd::AssignChoose(i.max(0) as usize)));
    ui.on_assign_close(|| do_cmd(Cmd::AssignClose));
    ui.on_set_record_cursor(|id| do_cmd(Cmd::SetRecordCursor(id as i64)));
    ui.on_set_setting_row(|r| do_cmd(Cmd::SettingCursor(setting_row(r))));
    ui.on_set_color_target(|t| {
        if let Some(t) = Target::from_index(t) {
            do_cmd(Cmd::ColorTarget(t));
        }
    });
    ui.on_delete_record(|id| do_cmd(Cmd::DeleteRecord(id as i64)));
    ui.on_setting_length(|m, d| do_cmd(Cmd::SettingLength { mode: mode_of(m), delta_min: d as i64 }));
    ui.on_setting_interval(|d| do_cmd(Cmd::SettingInterval(d as i64)));
    ui.on_setting_auto_breaks(|on| do_cmd(Cmd::SettingAutoBreaks(on)));
    ui.on_setting_auto_focus(|on| do_cmd(Cmd::SettingAutoFocus(on)));
    ui.on_dismiss_notice(|| do_cmd(Cmd::DismissNotice));
    ui.on_restore_backup(|| do_cmd(Cmd::RestoreBackup));
    // 5단계: 키, 키 도움말, 화면 설정
    ui.on_key(|text, ctrl, alt, shift| with_app(|a| a.key(&text, ctrl, alt, shift)).unwrap_or(false));
    ui.on_escape_input(|editing, text| do_cmd(Cmd::EscapeInput { editing, text: text.to_string() }));
    ui.on_set_cursor(|id| do_cmd(Cmd::SetCursor(id as i64)));
    ui.on_set_help(|on| {
        with_app(|a| {
            a.cmd(Cmd::Help(on));
            a.main.invoke_focus_normal();
        });
    });
    ui.on_set_theme(|t| {
        do_cmd(Cmd::SetTheme(match t {
            1 => ThemePref::Light,
            2 => ThemePref::Dark,
            _ => ThemePref::System,
        }))
    });
    ui.on_lang_by(|d| do_cmd(Cmd::LangBy(d)));
    ui.on_set_vim(|on| do_cmd(Cmd::SetVim(on)));
    ui.on_set_close_quits(|on| do_cmd(Cmd::SetCloseAction(if on { CloseAction::Quit } else { CloseAction::Tray })));
    ui.on_set_sound_on(|on| do_cmd(Cmd::SetSoundOn(on)));
    ui.on_volume_by(|d| do_cmd(Cmd::Volume(d as i64)));
    ui.on_voice_by(|cue, d| do_cmd(Cmd::VoiceBy { cue: if cue == 0 { SoundCue::FocusDone } else { SoundCue::BreakDone }, delta: d }));
    ui.on_preview(|cue| do_cmd(Cmd::PreviewSound(if cue == 0 { SoundCue::FocusDone } else { SoundCue::BreakDone })));
    // 6단계
    ui.set_presets(model(preset_items()));
    ui.on_toggle_float(|| do_cmd(Cmd::ToggleFloat));
    ui.on_set_float_auto(|on| do_cmd(Cmd::SetFloatAuto(on)));
    ui.on_set_autostart(|on| do_cmd(Cmd::SetAutostart(on)));
    let discord = presence::config(arg(&args, "--data").is_some(), |k| std::env::var(k).ok()).map(Presence::new);
    ui.set_discord_known(discord.is_some());
    ctl.set_discord_known(discord.is_some());
    ui.on_set_discord(|on| do_cmd(Cmd::SetDiscord(on)));
    let update_site = update::site(arg(&args, "--data").is_some());
    ui.set_update_known(update_site.is_some());
    if update_site.is_some() {
        ctl.enable_updates(update::first_delay_ms());
    }
    ui.on_set_update_check(|on| do_cmd(Cmd::SetUpdateCheck(on)));
    ui.on_check_update(|| do_cmd(Cmd::CheckUpdate));
    ui.on_skip_update(|| do_cmd(Cmd::SkipUpdate));
    ui.on_open_release(open_release);
    ui.on_set_palette(|on| do_cmd(Cmd::Palette(on)));
    ui.on_palette_edit(|t| do_cmd(Cmd::PaletteEdit(t.to_string())));
    ui.on_palette_move(|d| do_cmd(Cmd::PaletteMove(d as i64)));
    ui.on_palette_pick(|i, run| do_cmd(Cmd::PalettePick { index: usize::try_from(i).ok(), run }));
    ui.on_palette_run(|t| do_cmd(Cmd::PaletteRun(t.to_string())));
    let color_cmd = |target: i32, f: &dyn Fn(Target) -> Cmd| {
        if let Some(t) = Target::from_index(target) {
            do_cmd(f(t));
        }
    };
    ui.on_pick_preset(move |t, i| {
        if let Some((_, c)) = usize::try_from(i).ok().and_then(|i| colors::PRESETS.get(i)) {
            color_cmd(t, &|target| Cmd::SetColor { target, color: Some(*c) });
        }
    });
    ui.on_color_text(move |t, text| color_cmd(t, &|target| Cmd::SetColorText { target, text: text.to_string() }));
    ui.on_default_color(move |t| color_cmd(t, &|target| Cmd::SetColor { target, color: None }));
    ui.on_reset_colors(|| do_cmd(Cmd::ResetColors));
    ui.on_hide_window(|| {
        with_app(|a| {
            a.ctl.handle(Cmd::DismissNotice);
            a.hide_main();
        });
    });

    // ---- 한글 조합 유실 우회(Slint #10861, 04 문서 6절) ----
    // Slint 1.19는 창이 포커스를 잃으면 조합 중이던 글자를 버린다. Slint보다 먼저 창 이벤트를 받아
    // 조합 중인 글자를 직접 입력 칸에 넣는다. 그 뒤 입력기가 그 글자를 한 번 더 확정해 보내면 걸러 낸다([`ime`]).
    // (불안정 API `unstable-winit-030`. Slint를 올릴 때마다 한글 시험을 다시 돌린다.)
    {
        use slint::winit_030::{winit::event::Ime, winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        let weak = main.as_weak();
        let mut rescued = ime::Rescued::default();
        main.window().on_winit_window_event(move |_, event| {
            // winit 창은 이벤트 루프가 돈 뒤에야 생긴다. 제목 표시줄 테마를 아직 못 맞췄으면 지금 맞춘다.
            if !THEME_DONE.with(|t| t.get()) {
                THEME_DONE.with(|t| t.set(true));
                let _ = slint::invoke_from_event_loop(|| {
                    with_app(|a| {
                        a.apply_theme();
                        if a.applied_theme.is_none() {
                            THEME_DONE.with(|t| t.set(false));
                        }
                    });
                });
            }
            match event {
                WindowEvent::RedrawRequested => paint::drawing_main(),
                WindowEvent::KeyboardInput { event: k, .. } => {
                    if k.state.is_pressed() {
                        PHYS.with(|p| p.set(physical_letter(&k.physical_key)));
                    }
                }
                WindowEvent::Resized(_) | WindowEvent::Focused(true) => {
                    if matches!(event, WindowEvent::Focused(true)) {
                        rescued.focused();
                    }
                    later(|a| a.check_minimized());
                }
                WindowEvent::ThemeChanged(_) => {
                    // Windows 앱 모드가 바뀌었다("시스템"일 때만 winit이 알려 준다).
                    let _ = slint::invoke_from_event_loop(|| {
                        with_app(|a| {
                            a.applied_theme = None;
                            a.apply_theme();
                        });
                    });
                }
                WindowEvent::Focused(false) => {
                    later(|a| a.check_minimized());
                    if let Some(m) = weak.upgrade() {
                        let target = m.get_ime_target();
                        let pre = m.get_preedit().to_string();
                        if target != 0 && !pre.is_empty() {
                            let mut text = match target {
                                1 => m.get_add_text(),
                                2 => m.get_edit_text(),
                                _ => m.get_palette_text(),
                            }
                            .to_string();
                            let mut at = (m.get_cursor_offset().max(0) as usize).min(text.len());
                            while !text.is_char_boundary(at) {
                                at -= 1;
                            }
                            text.insert_str(at, &pre);
                            match target {
                                1 => m.set_add_text(text.into()),
                                2 => m.set_edit_text(text.into()),
                                _ => {
                                    m.set_palette_text(text.as_str().into());
                                    // controller가 가진 글자도 맞춘다(지금 처리가 끝난 뒤)
                                    Timer::single_shot(Duration::ZERO, move || do_cmd(Cmd::PaletteEdit(text.clone())));
                                }
                            }
                            m.invoke_place_cursor(target, (at + pre.len()) as i32);
                            rescued.put(pre, std::time::Instant::now());
                        }
                    }
                }
                WindowEvent::Ime(Ime::Commit(text)) if rescued.is_echo(text, std::time::Instant::now()) => {
                    return EventResult::PreventDefault;
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    // ---- 창 닫기 → 트레이(P-12). 첫 번째는 창 안에 안내만 ----
    main.window().on_close_requested(|| {
        let outcome = with_app(|a| a.ctl.close_requested()).unwrap_or(CloseOutcome::Hide);
        later(move |a| if outcome == CloseOutcome::Hide { a.main_closed() } else { a.refresh(true) });
        match outcome {
            CloseOutcome::ShowHint => slint::CloseRequestResponse::KeepWindowShown,
            CloseOutcome::Hide => slint::CloseRequestResponse::HideWindow,
            CloseOutcome::Quit => {
                // "닫으면 종료"(P-12): 진행 중이면 일시정지로 저장하고 끝낸다(AC-10과 같은 길).
                Timer::single_shot(Duration::from_millis(0), || {
                    with_app(|a| a.quit());
                });
                slint::CloseRequestResponse::HideWindow
            }
        }
    });

    // ---- 트레이(4-5, P-11) ----
    tray.on_open(|| window_cmd("show"));
    tray.on_toggle(|| window_cmd("toggle"));
    tray.on_quit(|| window_cmd("quit"));
    tray.on_toggle_float(|| window_cmd("float"));
    tray.on_about(|| window_cmd("about"));

    paint::init(&main, colors::palette(&ctl.prefs().colors, Mode::Focus, false));
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            ctl,
            main: main.clone_strong(),
            tray: tray.clone_strong(),
            tick: Timer::default(),
            last: None,
            last_timer: None,
            probe: std::env::var_os("TAKT_PROBE").map(PathBuf::from),
            startup_ms: -1.0,
            quitting: false,
            tasks_model,
            done_model,
            records_model,
            theme_override,
            lang_override,
            applied_lang: None,
            applied_theme: None,
            transient_sig: (false, false, false, true, false),
            sounds_played: 0,
            last_sound: String::new(),
            clicks_played: 0,
            last_click: String::new(),
            float: None,
            float_hwnd: None,
            float_shown: false,
            minimized: false,
            closed_to_tray: false,
            discord,
            update_site,
            update_timer: Timer::default(),
            update_stop: Arc::default(),
        });
    });

    // ---- 두 번째 실행이 보낸 명령 ----
    for n in std::iter::once(&name).chain(&old_names) {
        let _ = takt_platform::serve_commands(
            n,
            Box::new(|cmd| {
                let _ = slint::invoke_from_event_loop(move || window_cmd(&cmd));
            }),
        );
    }

    // ---- 절전·종료 통지(3-5) → 이벤트 루프에서 처리. 저장이 끝날 때까지 통지 처리를 붙잡는다 ----
    let watcher = takt_platform::start_watcher(std::sync::Arc::new(|ev| {
        if ev == takt_platform::PlatformEvent::DisplayChange {
            // Windows가 창들을 옮겨 놓은 뒤에 맞추도록 잠깐 기다린다.
            let _ = slint::invoke_from_event_loop(|| Timer::single_shot(Duration::from_millis(400), replace_float));
            return;
        }
        let Some(action) = takt_platform::to_action(ev) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = slint::invoke_from_event_loop(move || {
            let shutdown = action == takt_core::Action::Shutdown;
            let flush = with_app(|a| {
                let events = a.ctl.system(action);
                a.after(events, true);
                if shutdown {
                    a.close_discord();
                }
                a.discord.as_ref().and_then(|d| d.flush())
            });
            let _ = tx.send(flush.flatten());
        });
        // 절전에 들기 전에 "일시정지"가 Discord에 닿게 한다(줄어드는 시간이 남지 않게). 화면 스레드는 기다리지 않는다.
        if let Ok(Some(flush)) = rx.recv_timeout(Duration::from_millis(1500)) {
            flush.wait(Duration::from_millis(300));
        }
    }));
    if let Err(e) = watcher {
        // 통지를 못 받아도 남은 시간은 절전을 빼고 계산되고 안전망이 일시정지한다(05 문서 2.2절). 알리기만 한다.
        with_app(|a| a.ctl.push_notice(text::watcher_failed(&e)));
    }

    with_app(|a| a.apply_lang());
    tray.show()?;
    with_app(|a| {
        if start_in_tray {
            a.apply_theme();
            a.refresh(true);
        } else {
            a.show_main(false);
            if a.ctl.page() != Page::Tasks || a.ctl.help_open() {
                a.main.invoke_focus_normal(); // --page, --help-screen으로 시작한 경우
            }
        }
    });
    // 소프트웨어 렌더러에는 렌더링 완료 통지가 없어, 이벤트 루프가 처음 한가해진 때를 기동 완료로 본다(04 문서 3.2절).
    Timer::single_shot(Duration::from_millis(0), || {
        #[cfg(windows)]
        let startup_ms = win::ms_since_process_start();
        #[cfg(not(windows))]
        let startup_ms = 0.0;
        later(move |a| {
            a.startup_ms = startup_ms;
            if a.applied_theme.is_none() {
                a.apply_theme();
            }
            a.write_probe();
            a.drive_update();
        });
        // 처음 그린 뒤부터 줄이 나타나고 빠지는 움직임을 쓴다.
        Timer::single_shot(Duration::from_millis(300), || {
            with_app(|a| a.main.global::<Theme>().set_motion_ready(true));
        });
    });

    // 시험용(TAKT_PROBE_POLL): 포커스 이동처럼 다시 그리기 없이 바뀌는 것도 읽을 수 있게 0.1초마다 쓴다.
    // 성능 측정(TAKT_PROBE만 씀)에 끼지 않도록 따로 켠다.
    let probe_timer = Timer::default();
    if std::env::var_os("TAKT_PROBE").is_some() && std::env::var_os("TAKT_PROBE_POLL").is_some() {
        probe_timer.start(TimerMode::Repeated, Duration::from_millis(100), || {
            with_app(|a| a.write_probe());
        });
    }

    slint::run_event_loop_until_quit()?;
    with_app(|a| a.quit());
    Ok(())
}
