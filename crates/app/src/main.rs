#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The app executable: connects the Slint interface and the tray to the controller.
//!
//! - Every action goes to the controller as one [`Cmd`] (mouse, the basic keys, tray, a second launch, sleep and shutdown
//!   notifications).
//! - The interface does not compute the remaining time. It wakes every second only while the window is visible and a session is
//!   running. While the window is hidden it wakes only for completion and the checkpoint (30 seconds).
//! - It contains the workaround for lost Hangul composition (Slint #10861). The Slint version is pinned to 1.19.1.
//!
//! - Keys outside text fields go `Ui.key` → [`Controller::key`] (the keymap tables). The physical key position is taken first from
//!   the winit window event (so that keys work while the Korean input method is on, P-08). Also: the theme (system, light, dark)
//!   and the window title bar, playing the notification sound, and "closing the window quits".
//! - The floating window (`FloatWindow`) is created the first time it is turned on. Showing, hiding and moving it are done without
//!   borrowing the app state ([`sync_float`]): Windows may handle a window message on the spot and call a Slint callback. The
//!   colors are decided by `takt_app::colors` and put into the `Theme` of both windows. The controller holds the command palette
//!   text and keeps it in step with the text field.
//!
//! Arguments: `--data <folder>` (default `%APPDATA%\<APP_ID>`), `--tray` (start in the tray without a window),
//! `--cmd <show|hide|toggle|float|about|quit>` (only sends a command to the app that is already running; a second launch without
//! arguments means show).
//! For the installer and uninstaller: `--quit-wait` (makes the running app quit normally and waits until it has ended; exits with 0
//! if it ended or was not running, 1 if it could not be ended), `--forget-autostart` (removes the start-with-Windows entry only if
//! it points to this executable), `--take-autostart` (moves the start-with-Windows entry of the old name to this executable).
//! On the first start after the app was renamed, it quits the app with the old name and copies that data folder to carry on from
//! it (docs/rename.md). While running it also holds the single-instance marker of the old name, so starting the old app brings up
//! this window. A run with `--data` does not look at the old folder.
//! For screenshots and demos (nothing is saved): `--theme <light|dark|system>` (`--dark` is `--theme dark`),
//! `--lang <ko|en|ja|zh-CN|zh-TW>`, `--demo` (sample tasks and records in a new database file), `--page <0|1|2|3>`,
//! `--help-screen` (with the keyboard shortcuts screen open), `--cursor` (keyboard cursor on the first task),
//! `--palette <text>` (with the command palette open).
//! For tests: with the environment variable `TAKT_PROBE=<file>`, the state is written as JSON every time the interface is drawn
//! (with `TAKT_PROBE_POLL=1`, also every 0.1 seconds).
//! With `TAKT_AUTOSTART_KEY=<key under HKCU>`, start with Windows is written to that key instead of the real Run key (without it, a
//! run with `--data` does not show the start-with-Windows setting, so that tests do not touch the user's autostart).
//! The update check is not done in a run with `--data`. Tests against a fake server use only an executable built with
//! `update-test` enabled (docs/update-notice.md).
//! With `TAKT_DND=<file>`, that text file stands in for Windows' Do not disturb; `TAKT_DND=windows` changes the real one. Without it,
//! a run with `--data` does not show the setting.
//! `TAKT_LANG` is the same as `--lang` (the test tools compare interface text in Korean, so it is set when testing).
//! `TAKT_VIM=1` turns Vim keys on in a run with `--data` (off by default; tools that test with letter keys turn it on).
//! With `TAKT_SILENT=1`, notification sounds are only counted and not played.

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
use takt_platform::dnd::Dnd;
use takt_platform::hotkey::{self, Combo, Hotkey};
use takt_platform::floating;
use takt_platform::https::Site;
use takt_platform::menu;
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
    /// The task list models. Rows are updated in place so that the row elements (and their keyboard focus) stay alive.
    tasks_model: Rc<VecModel<TaskItem>>,
    done_model: Rc<VecModel<TaskItem>>,
    records_model: Rc<VecModel<RecordItem>>,
    /// The theme set by a command-line argument (for screenshots; not saved).
    theme_override: Option<ThemePref>,
    /// The language set by a command-line argument (for screenshots; not saved).
    lang_override: Option<Lang>,
    /// The language put into the windows (not done again if unchanged).
    applied_lang: Option<Lang>,
    /// The dark flag and title bar setting decided last (not done again if unchanged).
    applied_theme: Option<(bool, ThemePref)>,
    /// The signature of the buttons that can disappear (the notice row and so on): when it changes, keyboard focus that was on such
    /// a button is moved back.
    transient_sig: (bool, bool, bool, bool, bool),
    /// For tests: the number of notification sounds played, and the last sound.
    sounds_played: u32,
    last_sound: String,
    /// For tests: the number of button click sounds played, and the last button.
    clicks_played: u32,
    last_click: String,
    /// The floating window (created the first time it is turned on).
    float: Option<FloatWindow>,
    /// The floating window's window handle (set once the window has been made floating).
    float_hwnd: Option<isize>,
    float_shown: bool,
    /// Whether the main window is minimized, and whether it was closed to the tray (starting with `--tray` does not count).
    minimized: bool,
    closed_to_tray: bool,
    /// Discord Rich Presence. `None` if this run cannot use it (the setting is not shown either).
    discord: Option<Presence>,
    /// Do not disturb during a focus session. `None` if this run cannot use it (the setting is not shown either).
    dnd: Option<Dnd>,
    /// The key that works in every program (created the first time it is turned on), and the combination asked for last.
    hotkey: Option<Hotkey>,
    hotkey_asked: Option<Combo>,
    /// The server to ask about new versions. `None` if this run does not ask (the setting is not shown either).
    update_site: Option<Site>,
    update_timer: Timer,
    /// Tells the thread that is asking to stop.
    update_stop: Arc<AtomicBool>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// The physical position of the key just pressed (as a Latin letter). The winit window event captures it before Slint (P-08).
    static PHYS: Cell<Option<char>> = const { Cell::new(None) };
    /// Whether the title bar theme has been set (if not, try again on the next window event).
    static THEME_DONE: Cell<bool> = const { Cell::new(false) };
    /// A new combination for the key that works everywhere is being chosen.
    static CHOOSING: Cell<bool> = const { Cell::new(false) };
}

/// winit physical key → lowercase Latin letter (A to Z positions only).
fn physical_letter(code: &slint::winit_030::winit::keyboard::PhysicalKey) -> Option<char> {
    use slint::winit_030::winit::keyboard::PhysicalKey;
    let PhysicalKey::Code(c) = code else { return None };
    let name = format!("{:?}", c);
    let l = name.strip_prefix("Key")?;
    let mut it = l.chars();
    let ch = it.next()?;
    (it.next().is_none() && ch.is_ascii_uppercase()).then(|| ch.to_ascii_lowercase())
}

/// Brings the model in line with the new rows. A row at the same position is updated in place (the row element is not recreated).
/// When one row was added or removed, it is inserted or removed at that position, so that only the new row is created (the appear
/// animation) and the other row elements and their keyboard focus are left as they are.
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

/// `keys` in the probe: where the keyboard cursor stands (records, the pick list, settings, the confirmation prompt) and two
/// setting values changed by keys.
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

/// If exactly one row left the list, its position and the row.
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

/// Puts the language and the app name into this window's fixed text (`ui/strings.slint`).
fn set_strings(st: Str, l: Lang) {
    st.on_translate(|_, ko, en, a, b| lang::fill(lang::find(lang::current(), &ko, &en), &[&a, &b]).into());
    st.set_font(l.font().into());
    st.set_app(APP_NAME.into());
    st.set_lang(l.index() as i32);
}

/// Settings screen rows: the controller's names ↔ the interface's names. Adding a row on one side only stops the build here.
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
        SettingRow::Dnd => SRow::Dnd,
        SettingRow::Hotkey => SRow::Hotkey,
        SettingRow::HotkeyKeys => SRow::HotkeyKeys,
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

/// Runs after the current handling is done. While a window is being shown, Windows may handle window messages on the spot and a
/// timer can be called while the app state is borrowed. In that case the call is not dropped but tried again shortly (this is why
/// the startup record was sometimes missing).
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

/// The Win32 handle of a Slint window. `None` if the window has not been created yet.
fn hwnd_of(w: &slint::Window) -> Option<isize> {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    w.with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
        _ => None,
    })
    .flatten()
}

/// Brings the floating window in line with the state the controller reports (shown or hidden). The window is handled without
/// borrowing the app state (see the description at the top).
///
/// At first only the window object is created (hidden), and the rest continues after the event loop has created the real window:
/// "do not activate" must be set and the position chosen before the window is shown, or it would steal keyboard focus or flash
/// in the wrong place.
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
        // Something else is borrowing the app state (the same case as `later` above). Try again shortly.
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

/// Fits the floating window's outer size to the display scaling. winit creates the window at the size it would have with a title
/// bar and then only removes the frame, so right after creation the window is larger by that much (26×71 px at 200%).
fn fit_float(h: isize) {
    let (w, ht) = float::size_at(floating::window_dpi(h));
    if floating::window_rect(h).is_some_and(|r| (r.width(), r.height()) != (w, ht)) {
        floating::resize_window(h, w, ht);
    }
}

/// Dragging: moves the window so that the pressed point follows the mouse (by this many logical px).
fn drag_float(dx: f32, dy: f32) {
    let Some(Some((h, scale))) = with_app(|a| Some((a.float_hwnd?, a.float.as_ref()?.window().scale_factor()))) else { return };
    let Some(r) = floating::window_rect(h) else { return };
    let (px, py) = ((dx * scale).round() as i32, (dy * scale).round() as i32);
    if (px, py) != (0, 0) {
        floating::move_window(h, r.left + px, r.top + py);
    }
}

/// Drag released: if the window has left the screen it is pulled back in, and the position is remembered. A plain press (the
/// position is unchanged) writes nothing.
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

/// The menu of the floating timer, opened with a right-click at this point of the window (logical px).
fn float_menu(x: f32, y: f32) {
    let Some(Some((h, scale, view))) = with_app(|a| {
        let scale = a.float.as_ref()?.window().scale_factor();
        Some((a.float_hwnd?, scale, a.ctl.view()))
    }) else {
        return;
    };
    let Some(r) = floating::window_rect(h) else { return };
    let at = (r.left + (x * scale).round() as i32, r.top + (y * scale).round() as i32);
    let was = (view.mode, view.status);
    menu::popup(at, text::float_menu(&view.primary), move |i| {
        let _ = slint::invoke_from_event_loop(move || {
            later(move |a| match i {
                // If the session ended while the menu was open, the item no longer says what it would do.
                0 if a.ctl.timer_state() == was => a.cmd(Cmd::Toggle),
                0 => {}
                1 => a.show_main(true),
                _ if a.ctl.float_visible() => a.cmd(Cmd::ToggleFloat),
                _ => {}
            });
        });
    });
}

/// A monitor was plugged in or unplugged, or the resolution or display scaling changed: places the window again from the saved
/// position (back to its spot when that monitor returns).
fn replace_float() {
    let Some(Some((h, saved))) = with_app(|a| a.float_hwnd.filter(|_| a.float_shown).map(|h| (h, a.ctl.float_place()))) else { return };
    if let Some((x, y)) = float::place(saved, &floating::monitors()) {
        floating::move_window(h, x, y);
    }
    fit_float(h);
    with_app(|a| a.write_probe());
}

impl App {
    /// Attaches a newly created floating window to the app: wires up its actions and gives it the current time and color.
    fn adopt_float(&mut self, w: FloatWindow) {
        w.on_open_main(|| window_cmd("show"));
        w.on_drag(drag_float);
        w.on_dropped(drop_float);
        w.on_menu(float_menu);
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

    /// Paints the windows with the current mode, theme and custom colors. Gradually if `smooth` ([`paint`]).
    fn apply_colors(&self, mode: Mode, smooth: bool) {
        let dark = self.main.global::<Theme>().get_dark();
        paint::set(colors::palette(&self.ctl.prefs().colors, mode, dark), smooth);
    }

    /// Interface language: command-line argument → setting → system. If it changed, the fixed text of the windows and the tray is
    /// changed (text that contains values is handled by the next refresh).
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

    /// Tells the controller whether the main window is away (minimized or closed). Redraws if that changed.
    fn update_away(&mut self) {
        let before = self.ctl.float_visible();
        self.ctl.set_main_away(self.minimized || self.closed_to_tray);
        if self.ctl.float_visible() != before {
            self.refresh(true);
        }
    }

    /// No window event reports minimizing and restoring, so the state is queried after size and focus events.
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

    /// One action → controller → redraw.
    fn cmd(&mut self, cmd: Cmd) {
        let is_add = matches!(cmd, Cmd::AddTask(_)) || matches!(&cmd, Cmd::EscapeInput { editing: false, text } if !text.trim().is_empty() && self.ctl.prefs().vim);
        let prefs_before = self.ctl.prefs().clone();
        let palette_before = self.ctl.palette_open();
        let page_before = self.ctl.page();
        // What the mouse does on the History screen (opening and closing the task picker, assigning, deleting) removes rows or
        // changes where keys are received. The new-version row in Settings also disappears when it is skipped.
        let row_moved =
            matches!(cmd, Cmd::AssignOpen(_) | Cmd::AssignChoose(_) | Cmd::AssignClose | Cmd::DeleteRecord(_) | Cmd::RecordFilter { .. } | Cmd::SkipUpdate);
        let is_begin_edit = if let Cmd::BeginEdit(id) = cmd { Some(id) } else { None };
        let is_choose = matches!(cmd, Cmd::ChooseHotkey(_));
        let is_update = matches!(cmd, Cmd::SetUpdateCheck(_) | Cmd::CheckUpdate | Cmd::RestoreBackup);
        let is_toggle = cmd == Cmd::Toggle || cmd == Cmd::Press(ClickKey::Start);
        let events = self.ctl.handle(cmd);
        // For a button pressed with the mouse, Slint has already shown the pressed look.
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
        // When the screen changes, keyboard focus goes to that screen too: if it stays on a covered button, the next key (Esc and
        // so on) is lost (for example when Settings is opened with the mouse).
        if (palette_before && !self.ctl.palette_open()) || self.ctl.page() != page_before || row_moved || is_choose {
            self.main.invoke_focus_normal();
        }
        if self.ctl.take_quit() {
            // `:quit` from the palette: the same path as Quit in the tray menu (after this handling is done).
            Timer::single_shot(Duration::ZERO, || window_cmd("quit"));
        }
        // If the button pressed by key was one that disappears (the notice row, a task in the popup and so on), keyboard focus goes
        // to the default place. A popup gives focus back to the button that opened it when it closes (that row may disappear
        // shortly), so this is done after the current handling.
        if self.main.global::<FocusTrack>().get_transient() && self.visible() {
            Timer::single_shot(Duration::from_millis(0), || {
                with_app(|a| a.main.invoke_focus_normal());
            });
        }
    }

    /// Asks if it is time to check for a new version; otherwise looks again at that time. Another thread does the asking, so the
    /// interface does not wait.
    fn drive_update(&mut self) {
        self.update_timer.stop();
        if !self.ctl.prefs().update_on {
            self.update_stop.store(true, Ordering::Relaxed);
        }
        let Some(site) = &self.update_site else { return };
        match self.ctl.next_update() {
            Next::Idle => {}
            Next::Wait(ms) => {
                // Recount at least once an hour so that it stays right when the PC clock changes or the PC sleeps for a long time.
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

    /// Puts the title into the edit field and gives it keyboard focus.
    fn begin_edit_ui(&mut self) {
        if let Some(v) = &self.last {
            if let Some((_, title, _)) = &v.editing {
                self.main.set_edit_text(title.as_str().into());
                self.main.invoke_focus_edit();
            }
        }
    }

    /// One key outside a text field (Normal). Returns true if it was handled.
    fn key(&mut self, text: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        let input = KeyInput { text: text.to_string(), ctrl, alt, shift, physical: PHYS.with(|p| p.get()) };
        let help_before = self.ctl.help_open();
        let prefs_before = self.ctl.prefs().clone();
        let on_settings = self.ctl.page() == Page::Settings;
        let (outcome, events) = self.ctl.key(&input);
        if outcome == KeyOutcome::Ignored {
            return false;
        }
        // If a setting was changed by key, do the same follow-up as when it is changed by mouse (language, theme, update check).
        if self.ctl.prefs().lang != prefs_before.lang {
            self.apply_lang();
        }
        if on_settings {
            self.drive_update();
        }
        // If start or reset was pressed by key (Space, Ctrl+R, r), show that button as pressed for a moment.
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
        // When the key help is opened or closed, keyboard focus goes to that screen (if it stays on a covered button, the next key is lost)
        if self.ctl.help_open() != help_before {
            self.main.invoke_focus_normal();
        }
        if self.ctl.prefs() != &prefs_before {
            self.apply_theme();
        }
        true
    }

    /// Theme: setting (or command-line argument) + Windows app mode → the color table and the window title bar (dark when dark).
    fn apply_theme(&mut self) {
        let pref = self.theme_override.unwrap_or(self.ctl.prefs().theme);
        let dark = pref.is_dark(takt_platform::system_prefers_dark());
        if self.applied_theme == Some((dark, pref)) {
            return;
        }
        self.main.global::<Theme>().set_dark(dark);
        // Cards and text change on the spot, so the background changes at once along with them.
        self.apply_colors(self.mode(), false);
        use slint::winit_030::{winit::window::Theme as WTheme, WinitWindowAccessor};
        // When following the system, leave it to winit (the title bar follows when the Windows setting changes).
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
                // winit paints it in an undocumented way. The documented DWM attribute is set directly as well (Windows 11).
                use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(h) = w.window_handle() {
                    if let RawWindowHandle::Win32(h) = h.as_raw() {
                        takt_platform::set_dark_title_bar(h.hwnd.get(), dark);
                    }
                }
            })
            .is_some();
        // If there is no window yet (started in the tray), this is done again when the window is shown.
        self.applied_theme = applied.then_some((dark, pref));
        // The dark flag was decided again, so the mode color on the title bar is repainted too.
        if applied {
            paint::redo_caption();
        }
    }

    /// Plays a sound if one is due (once per completion). The button click sound too.
    fn play_sound(&mut self) {
        // TAKT_SILENT for tests: only counts and does not actually play (so that tests make no sound on the user's PC).
        let silent = std::env::var_os("TAKT_SILENT").is_some();
        let bell = self.ctl.take_sound();
        let click = self.ctl.take_click();
        // If both come out of the same handling (a session completes at the moment of the press), the notification sound is kept:
        // only one sound plays at a time, so the click sound must not cut it off.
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

    /// Brings the interface and the tray up to date and decides when to wake next. If not `full`, only the parts that change every second.
    fn refresh(&mut self, full: bool) {
        let visible = self.visible();
        if visible && self.applied_theme.is_none() {
            self.apply_theme(); // if the window (winit) is created late, the title bar is set here
        }
        if full || self.last.is_none() {
            self.sync_hotkey();
            let v = self.ctl.view();
            self.apply_view(&v);
            // If a notice-row button that had keyboard focus from a key press has disappeared, focus goes to the default place
            // (Slint leaves focus on an element that is gone).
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
            // Does nothing if nothing changed. Another thread does the sending.
            d.set(self.ctl.prefs().discord_on, self.ctl.activity());
        }
        if !self.quitting {
            let want = self.ctl.dnd_want();
            if let Some(d) = &mut self.dnd {
                d.set(want);
            }
        }
        self.write_probe();
    }

    /// Registers the key that works everywhere, or removes it, when what the controller wants has changed. A combination that another
    /// program had is tried again when Settings is opened.
    fn sync_hotkey(&mut self) {
        let want = self.ctl.hotkey_want();
        let retry = self.ctl.hotkey_failed() && self.ctl.page() == Page::Settings && self.last.as_ref().is_some_and(|v| v.page != Page::Settings);
        if want == self.hotkey_asked && !retry {
            return;
        }
        self.hotkey_asked = want;
        if want.is_some() && self.hotkey.is_none() {
            self.hotkey = Hotkey::start(Box::new(|| {
                let _ = slint::invoke_from_event_loop(|| later(|a| a.cmd(Cmd::Press(ClickKey::Start))));
            }));
        }
        let done = self.hotkey.as_ref().is_some_and(|h| h.set(want));
        self.ctl.set_hotkey_failed(want.is_some() && !done);
    }

    fn apply_view(&self, v: &View) {
        let ui = self.main.global::<Ui>();
        let old = self.last.as_ref();
        ui.set_mode(mode_index(v.mode));
        // With no visible window, the color is set at once without blending.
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
            // If one row left through completion or deletion, it is kept briefly to show the check popping and the row collapsing,
            // then removed (0.34 seconds). The mouse (check box, ×) and keys (x, Ctrl+Enter, dd, Delete) come the same way.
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
            // Keep the row elements alive: keyboard focus on the cursor row survives assigning or deleting (the same as the task list).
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
        // Interface settings, key help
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
        // Floating timer, colors, start with Windows, command palette
        ui.set_float_on(v.float_visible);
        ui.set_float_auto(p.float_auto);
        self.tray.set_floating(v.float_visible);
        ui.set_discord_on(p.discord_on);
        ui.set_dnd_on(p.dnd_on);
        ui.set_dnd_failed(v.dnd_failed);
        ui.set_hotkey_on(p.hotkey_on);
        ui.set_hotkey_keys(s(&p.hotkey.to_string()));
        ui.set_hotkey_failed(v.hotkey_failed);
        ui.set_hotkey_choosing(v.hotkey_choosing);
        CHOOSING.with(|c| c.set(v.hotkey_choosing));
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

    /// After the leaving row has been shown to the end, brings the model in line with the real list (removes that row element).
    fn settle_tasks(&self) {
        if let Some(v) = &self.last {
            sync_model(&self.tasks_model, v.tasks.iter().map(task_item).collect(), |r| r.id);
        }
    }

    /// `visible`: whether the numbers that change every second are visible (main window or floating window).
    fn schedule(&mut self, visible: bool) {
        self.tick.stop();
        if let Some(ms) = self.ctl.next_wake_in_ms(visible) {
            // Waking slightly past the second boundary makes sure the draw happens after the number has changed.
            self.tick.start(TimerMode::SingleShot, Duration::from_millis(ms as u64 + 3), || {
                with_app(|a| a.tick());
            });
        }
    }

    fn show_main(&mut self, bring_to_front: bool) {
        let _ = self.main.show();
        // The window title bar follows the theme too (the part Windows draws). The Windows setting may have changed while the
        // window was hidden, so it is checked again.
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

    /// The main window was closed and went to the tray.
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
        self.ctl.shutdown(); // saved as paused
        self.close_discord();
        if let Some(d) = &mut self.dnd {
            d.close(Duration::from_secs(1));
        }
        self.write_probe();
        let _ = slint::quit_event_loop();
    }

    /// Clears the Discord status on exit. Waits at most 0.3 seconds even if Discord does not answer.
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
        let dnd = format!("{{\"known\":{},\"on\":{},\"failed\":{}}}", self.dnd.is_some(), v.prefs.dnd_on, v.dnd_failed);
        let hotkey = format!(
            "{{\"on\":{},\"keys\":{},\"failed\":{},\"choosing\":{}}}",
            v.prefs.hotkey_on,
            json_str(&v.prefs.hotkey.to_string()),
            v.hotkey_failed,
            v.hotkey_choosing
        );
        let json = format!(
            "{{\"pid\":{},\"startup_ms\":{:.1},\"mode\":\"{}\",\"status\":\"{}\",\"remaining_ms\":{},\"time\":{},\"page\":{},\"visible\":{},\"tasks\":{},\"done_tasks\":{},\"show_done\":{},\"records\":{},\"unassigned\":{},\"confirm\":{},\"undo\":{},\"notice\":{},\"title\":{},\"tray_tip\":{},\"tray_done\":{},\"editing\":{},\"session_target\":{},\"cycle\":{},\"quitting\":{},\"cursor\":{},\"help\":{},\"dark\":{},\"theme\":\"{}\",\"vim\":{},\"close\":\"{}\",\"sound_on\":{},\"volume\":{},\"focus_voice\":\"{}\",\"break_voice\":\"{}\",\"sounds_played\":{},\"last_sound\":{},\"clicks_played\":{},\"last_click\":{},\"click_on\":{},\"focus\":{},\"typing\":{},\"float\":{},\"palette\":{},\"colors\":{},\"autostart\":{},\"note\":{},\"discord\":{},\"update\":{},\"dnd\":{},\"hotkey\":{},\"add_text\":{},\"edit_text\":{},\"preedit\":{},\"keys\":{}}}",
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
            dnd,
            hotkey,
            // For input method tests: the text of the text fields and the text being composed
            json_str(&self.main.get_add_text()),
            json_str(&self.main.get_edit_text()),
            json_str(&self.main.get_preedit()),
            // For keyboard tests: where the cursor stands
            keys_json(v),
        );
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

impl App {
    /// The floating part of the probe: whether it is shown, the setting to show it automatically, the window handle, the position.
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

/// Window commands sent by a second launch or the tray.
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

/// Opens the release page of the new version being announced (the button in Settings, or Enter on that row).
fn open_release() {
    // The app state is not borrowed while the browser is being launched.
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

    /// Time elapsed since the process was created (for measuring startup time).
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

/// The error box shown when no window can be opened. Waits until it is closed.
fn error_box(text: &str) {
    #[cfg(windows)]
    win::error_box(text);
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// Sample data for mockups and demos (only in a newly created database file).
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
    // Only the counter is adjusted, to show a 2/4 cycle (mockups only)
    let mut st = svc.store().load_timer().unwrap().unwrap();
    st.cycle_count = 2;
    svc.store_mut().save_timer(&st).unwrap();
}

/// The start-with-Windows entry this run manages. The test key if one is given; none for a test or demo run with `--data`.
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
    // Work called by the installer and uninstaller. Neither a window nor the data folder is created.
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
    // Decided before the database file is opened, so that notices produced while opening are in that language too (the controller
    // switches to the language chosen in Settings as it opens the file).
    let lang_override = arg(&args, "--lang").or_else(|| std::env::var("TAKT_LANG").ok()).and_then(|l| Lang::from_id(&l));
    lang::set(lang_override.unwrap_or_else(takt_platform::system_language));

    // Single instance (P-13): if the app is already running, bring its window to the front and exit.
    // `--cmd quit|show|hide|toggle|float`: only sends a command to the running app (the same actions as the tray menu).
    let remote = arg(&args, "--cmd");
    let start_in_tray = args.iter().any(|a| a == "--tray");
    let Some(_instance) = takt_platform::acquire_single_instance(&name) else {
        if start_in_tray && remote.is_none() {
            return Ok(()); // already running and start with Windows launched it again: do not pop the window up
        }
        takt_platform::send_to_first(&name, remote.as_deref().unwrap_or("show"));
        return Ok(());
    };
    if remote.is_some() {
        return Ok(()); // does nothing if no app is running
    }

    // If the app with the old name is running, quit it and hold its marker so that it cannot start again while this app is running.
    // The data is carried over after that.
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
        // Reopen it so that it goes through the normal restore path
        let opts = Options::default();
        ctl = Controller::open(&db_path, SystemClock, opts, takt_platform::to_local).expect("reopen demo");
    }
    if arg(&args, "--data").is_some() && std::env::var("TAKT_VIM").is_ok_and(|v| v == "1") {
        ctl.handle(Cmd::SetVim(true));
    }
    // Start with Windows: tests and demos that run on another data folder do not touch the real Run key.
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

    // ---- Interface → actions ----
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
    // About the app. The installer puts the user guide and license files next to the executable (the buttons are hidden if they
    // are missing).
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
    // Keys, key help, interface settings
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
    // Floating timer, colors, start with Windows, command palette
    ui.set_presets(model(preset_items()));
    ui.on_toggle_float(|| do_cmd(Cmd::ToggleFloat));
    ui.on_set_float_auto(|on| do_cmd(Cmd::SetFloatAuto(on)));
    ui.on_set_autostart(|on| do_cmd(Cmd::SetAutostart(on)));
    let discord = presence::config(arg(&args, "--data").is_some(), |k| std::env::var(k).ok()).map(Presence::new);
    ui.set_discord_known(discord.is_some());
    ctl.set_discord_known(discord.is_some());
    ui.on_set_discord(|on| do_cmd(Cmd::SetDiscord(on)));
    let dnd = presence::dnd_source(arg(&args, "--data").is_some(), |k| std::env::var(k).ok()).map(|source| {
        let report = |ok: bool| {
            let _ = slint::invoke_from_event_loop(move || {
                later(move |a| {
                    a.ctl.set_dnd_failed(!ok);
                    a.refresh(true);
                })
            });
        };
        Dnd::new(source, &data_dir, Arc::new(report))
    });
    ui.set_dnd_known(dnd.is_some());
    ctl.set_dnd_known(dnd.is_some());
    ui.on_set_dnd(|on| do_cmd(Cmd::SetDnd(on)));
    ui.on_set_hotkey_on(|on| do_cmd(Cmd::SetHotkeyOn(on)));
    ui.on_choose_hotkey(|on| do_cmd(Cmd::ChooseHotkey(on)));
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

    // ---- Workaround for lost Hangul composition (Slint #10861) ----
    // Slint 1.19 discards the text being composed when the window loses keyboard focus. The window event is received before Slint
    // gets it and the text being composed is put into the text field directly. If the input method then commits that text once
    // more, it is filtered out ([`ime`]).
    // (Unstable API `unstable-winit-030`. Rerun the Hangul tests on every Slint upgrade.)
    {
        use slint::winit_030::{winit::event::Ime, winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        let weak = main.as_weak();
        let mut rescued = ime::Rescued::default();
        main.window().on_winit_window_event(move |_, event| {
            // The winit window exists only after the event loop has run. If the title bar theme could not be set yet, set it now.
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
                        // Choosing a combination: read here because Slint passes on the character, which depends on the modifiers.
                        if CHOOSING.with(|c| c.get()) {
                            use slint::winit_030::winit::platform::scancode::PhysicalKeyExtScancode;
                            if let Some(c) = k.physical_key.to_scancode().and_then(hotkey::pressed) {
                                later(move |a| a.cmd(Cmd::SetHotkey(c)));
                                return EventResult::PreventDefault;
                            }
                        }
                    }
                }
                WindowEvent::Resized(_) | WindowEvent::Focused(true) => {
                    if matches!(event, WindowEvent::Focused(true)) {
                        rescued.focused();
                    }
                    later(|a| a.check_minimized());
                }
                WindowEvent::ThemeChanged(_) => {
                    // The Windows app mode changed (winit reports this only when the theme is "System").
                    let _ = slint::invoke_from_event_loop(|| {
                        with_app(|a| {
                            a.applied_theme = None;
                            a.apply_theme();
                        });
                    });
                }
                WindowEvent::Focused(false) => {
                    later(|a| a.check_minimized());
                    if CHOOSING.with(|c| c.get()) {
                        later(|a| a.cmd(Cmd::ChooseHotkey(false)));
                    }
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
                                    // The controller's copy of the text is brought in line too (after the current handling is done)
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

    // ---- Closing the window → tray (P-12). The first time only shows a hint inside the window ----
    main.window().on_close_requested(|| {
        let outcome = with_app(|a| a.ctl.close_requested()).unwrap_or(CloseOutcome::Hide);
        later(move |a| if outcome == CloseOutcome::Hide { a.main_closed() } else { a.refresh(true) });
        match outcome {
            CloseOutcome::ShowHint => slint::CloseRequestResponse::KeepWindowShown,
            CloseOutcome::Hide => slint::CloseRequestResponse::HideWindow,
            CloseOutcome::Quit => {
                // "Closing the window quits" (P-12): a running session is saved as paused and the app quits (the same path as an
                // explicit quit).
                Timer::single_shot(Duration::from_millis(0), || {
                    with_app(|a| a.quit());
                });
                slint::CloseRequestResponse::HideWindow
            }
        }
    });

    // ---- Tray (P-11) ----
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
            dnd,
            hotkey: None,
            hotkey_asked: None,
            update_site,
            update_timer: Timer::default(),
            update_stop: Arc::default(),
        });
    });

    // ---- Commands sent by a second launch ----
    for n in std::iter::once(&name).chain(&old_names) {
        let _ = takt_platform::serve_commands(
            n,
            Box::new(|cmd| {
                let _ = slint::invoke_from_event_loop(move || window_cmd(&cmd));
            }),
        );
    }

    // ---- Sleep and shutdown notifications → handled on the event loop. The notification handler is held until saving is done ----
    let watcher = takt_platform::start_watcher(std::sync::Arc::new(|ev| {
        if ev == takt_platform::PlatformEvent::DisplayChange {
            // Wait a moment so that the adjustment happens after Windows has moved the windows around.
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
                (a.discord.as_ref().and_then(|d| d.flush()), a.dnd.as_ref().and_then(|d| d.flush()))
            });
            let _ = tx.send(flush);
        });
        // Makes sure "paused" reaches Discord before the PC goes to sleep (so that no counting-down time is left showing).
        // Do not disturb is put back before sleep and shutdown in the same way. The UI thread does not wait.
        if let Ok(Some((discord, dnd))) = rx.recv_timeout(Duration::from_millis(1500)) {
            if let Some(f) = dnd {
                f.wait(Duration::from_secs(1));
            }
            if let Some(f) = discord {
                f.wait(Duration::from_millis(300));
            }
        }
    }));
    if let Err(e) = watcher {
        // Even without the notifications, the remaining time is computed without the sleep time and the safety net pauses the
        // session. The user is only told about it.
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
                a.main.invoke_focus_normal(); // when started with --page or --help-screen
            }
        }
    });
    // The software renderer has no render-complete notification, so the first time the event loop goes idle counts as startup complete.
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
        // The row appear and leave animations are used only after the first draw.
        Timer::single_shot(Duration::from_millis(300), || {
            with_app(|a| a.main.global::<Theme>().set_motion_ready(true));
        });
    });

    // For tests (TAKT_PROBE_POLL): writes every 0.1 seconds so that changes that happen without a redraw, such as keyboard focus
    // moving, can be read too. It is turned on separately so that it stays out of performance measurements (which use TAKT_PROBE only).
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
