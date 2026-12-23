//! Interface logic. It does not depend on Slint: the UI only sends [`Cmd`]s and draws the [`View`].
//!
//! - The timer rules are set by takt-service (core). This module handles the state that exists only in the UI:
//!   the confirmation prompt (P-03), the single undo slot, collapsing completed items, the History filter, notices, the first-close
//!   hint, the keyboard cursor (docs/behavior.md), the key help, interface settings (theme, Vim, close, sound, colors), the sound to
//!   play, whether to show the floating timer, the command palette, the History cursor and task picker, the Settings cursor, and the
//!   button selected in the confirmation prompt (docs/keyboard.md).
//! - [`crate::keymap`] turns keys into actions, and [`Controller::key`] sends those actions as the same [`Cmd`]s as the mouse.
//! - This module stays as it is even if the UI is rewritten with Tauri (the condition of D-11).

use crate::colors::{Rgb, Target};
use crate::command::{self, Command};
use crate::float::FloatPlace;
use crate::keymap::{self, KeyAction, KeyInput, Keymap, Press};
use crate::prefs::{CloseAction, Prefs, ThemePref, VOLUME_STEP};
use crate::presence;
use crate::text::{self, Notice};
use crate::update::{Next, Release, UpdateView, Updates};
use std::path::{Path, PathBuf};
use takt_core::{Action, Lang, Mode, Settings, SoundCue, Status};
use takt_platform::autostart::Autostart;
use takt_platform::discord::Activity;
use takt_platform::dnd::Want;
use takt_platform::hotkey::Combo;
use takt_platform::sound::{ClickKey, Voice};
use takt_service::{Clock, Event, OpenInfo, Service, ServiceError};
use takt_store::{RecordRow, StoreError, Task};

/// How long an undo is accepted ("for a few seconds" in docs/behavior.md).
pub const UNDO_MS: i64 = 10_000;
/// Number of rows the History screen shows at once.
pub const RECORD_LIMIT: usize = 300;
/// Settings keys (the settings table; no schema change).
pub const K_CLOSE_HINT_SHOWN: &str = "ui.close_hint_shown";
/// Last position of the floating window ([`FloatPlace::to_setting`]).
pub const K_FLOAT_PLACE: &str = "float.place";

/// An action sent by the UI. Mouse, keys and tray all turn into this one type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    // Timer
    Toggle,
    Reset,
    /// The start or reset button on screen was pressed (with the mouse, or with that button's key: Space, Ctrl+R, r): the same as
    /// Toggle and Reset, plus the click sound. The tray menu uses `Toggle` (no button was pressed, so there is no sound).
    Press(ClickKey),
    SwitchMode(Mode),
    /// D-06: adds or subtracts minutes from this session's length (in Ready only).
    AdjustLength(i64),
    /// This session's length back to the default.
    DefaultLength,
    ResetCycle,
    ConfirmYes,
    ConfirmNo,
    // Tasks
    AddTask(String),
    /// Start and end of an edit. The end is `SaveEdit` or `CancelEdit`.
    BeginEdit(i64),
    SaveEdit { title: String },
    CancelEdit,
    /// Adjusts the estimated sessions while editing (+1/-1). 0 means "no estimate".
    EditEstimate(i64),
    SetDone(i64, bool),
    DeleteTask(i64),
    MoveTask { id: i64, up: bool },
    /// A task row was clicked: selects it as this session's task, or deselects it if it is already selected.
    ClickTask(i64),
    ShowDone(bool),
    Undo,
    // History
    Page(Page),
    RecordFilter { unassigned_only: bool },
    AssignRecord { record: i64, task: Option<i64> },
    DeleteRecord(i64),
    /// Opens the list for choosing the task to assign a record to (the "Assign" button with the mouse, Enter with the keys).
    AssignOpen(i64),
    /// Chooses a row of the open list and assigns the record to it (mouse).
    AssignChoose(usize),
    AssignClose,
    /// Puts the keyboard cursor on a record.
    SetRecordCursor(i64),
    // Settings (the minimum the acceptance checks need)
    SettingLength { mode: Mode, delta_min: i64 },
    SettingInterval(i64),
    SettingAutoBreaks(bool),
    SettingAutoFocus(bool),
    // Other
    DismissNotice,
    /// Closing the window (X). The first time only shows the hint and keeps the window.
    CloseRequested,
    /// Restores from the latest backup after a damaged file was quarantined (only when pressed).
    RestoreBackup,
    // Keyboard cursor, key help, interface settings
    /// Puts the keyboard cursor on a task (also when a row is clicked with the mouse).
    SetCursor(i64),
    Help(bool),
    /// Esc in a text field. With Vim keys it commits and leaves (cancels if the field is empty); otherwise it cancels the edit
    /// (docs/behavior.md).
    EscapeInput { editing: bool, text: String },
    SetTheme(ThemePref),
    /// Interface language. `None` follows the system language.
    SetLang(Option<Lang>),
    /// Steps the language choice by one: system → the available languages → back to system.
    LangBy(i32),
    SetVim(bool),
    SetCloseAction(CloseAction),
    SetSoundOn(bool),
    /// Raises or lowers the volume by one step (10%).
    Volume(i64),
    SetVoice { cue: SoundCue, voice: Voice },
    /// Steps the voice by one (wraps around from the end to the start).
    VoiceBy { cue: SoundCue, delta: i32 },
    /// Preview: plays the chosen voice once at the current volume (even when sound is turned off).
    PreviewSound(SoundCue),
    /// Turns the click sound of the start and reset buttons on or off (on by default).
    SetClickOn(bool),
    // Floating timer, command palette, custom colors, start with Windows, Discord
    /// Turns the floating timer on or off (main window, tray, key).
    ToggleFloat,
    /// Whether to show the floating timer when the window is minimized or closed.
    SetFloatAuto(bool),
    /// Opens or closes the command palette.
    Palette(bool),
    /// The text typed in the palette changed.
    PaletteEdit(String),
    /// Up or down in the palette list.
    PaletteMove(i64),
    /// Fills the input field with a row of the palette list (Tab, mouse). Clicking a command that takes nothing after it runs it at once.
    PalettePick { index: Option<usize>, run: bool },
    /// Enter in the palette.
    PaletteRun(String),
    /// User-defined color. `None` puts only that color back to the default.
    SetColor { target: Target, color: Option<Rgb> },
    /// A typed color code (`#2f6b5b`).
    SetColorText { target: Target, text: String },
    ResetColors,
    /// Chooses which color to change on the Settings screen.
    ColorTarget(Target),
    /// Puts the keyboard cursor of the Settings screen on a row (when that row got keyboard focus through Tab).
    SettingCursor(SettingRow),
    /// Start with Windows at sign-in (registry).
    SetAutostart(bool),
    /// Show the timer status on Discord.
    SetDiscord(bool),
    /// Do not disturb while a focus session runs.
    SetDnd(bool),
    /// The key that starts and pauses from any program.
    SetHotkeyOn(bool),
    /// Starts or stops waiting for a new combination for it.
    ChooseHotkey(bool),
    SetHotkey(Combo),
    // Update notice
    SetUpdateCheck(bool),
    /// Check now. Does nothing when the update check is turned off.
    CheckUpdate,
    /// Skip the version that is being announced.
    SkipUpdate,
}

/// What the UI does after a key was handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// A key that is not used (the UI uses it for Tab navigation and the like).
    Ignored,
    /// Handled. Keyboard focus stays where it is.
    Handled,
    /// Handled. Keyboard focus moves to the list (Normal), so that focus left on a button does not send Enter to the wrong place.
    Refocus,
    /// To the add-task field.
    FocusAdd,
    /// To the edit field (starts editing).
    FocusEdit,
    /// To the input field of the command palette.
    FocusPalette,
    /// To the color code field in Settings.
    FocusColor,
    /// Opens the release page of the new version (calling the browser is the UI's job).
    OpenRelease,
    /// Scrolls a long screen (key help, About) up or down. The number of rows; a large number goes all the way to the end.
    Scroll(i32),
}

/// One row of the Settings screen (a place where the keyboard cursor stops). In the order shown on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SettingRow {
    /// Update notice (only when there is one): open the release page, skip.
    UpdateFound,
    #[default]
    FocusLen,
    ShortLen,
    LongLen,
    Interval,
    AutoBreaks,
    AutoFocus,
    Dnd,
    Theme,
    Lang,
    Vim,
    Hotkey,
    /// The combination (only while the key is on).
    HotkeyKeys,
    CloseQuits,
    Float,
    FloatAuto,
    Autostart,
    Discord,
    SoundOn,
    Volume,
    FocusVoice,
    BreakVoice,
    Click,
    ColorTarget,
    ColorPreset,
    /// The color code field, and putting only this color back to the default.
    ColorValue,
    ColorReset,
    UpdateCheck,
    UpdateNow,
    About,
}

impl SettingRow {
    pub const ALL: [SettingRow; 30] = [
        SettingRow::UpdateFound,
        SettingRow::FocusLen,
        SettingRow::ShortLen,
        SettingRow::LongLen,
        SettingRow::Interval,
        SettingRow::AutoBreaks,
        SettingRow::AutoFocus,
        SettingRow::Dnd,
        SettingRow::Theme,
        SettingRow::Lang,
        SettingRow::Vim,
        SettingRow::Hotkey,
        SettingRow::HotkeyKeys,
        SettingRow::CloseQuits,
        SettingRow::Float,
        SettingRow::FloatAuto,
        SettingRow::Autostart,
        SettingRow::Discord,
        SettingRow::SoundOn,
        SettingRow::Volume,
        SettingRow::FocusVoice,
        SettingRow::BreakVoice,
        SettingRow::Click,
        SettingRow::ColorTarget,
        SettingRow::ColorPreset,
        SettingRow::ColorValue,
        SettingRow::ColorReset,
        SettingRow::UpdateCheck,
        SettingRow::UpdateNow,
        SettingRow::About,
    ];

    /// The number of buttons when a row has several (left/right move between the buttons, Enter presses one). 1 for a row with a value.
    fn buttons(self) -> usize {
        match self {
            SettingRow::UpdateFound | SettingRow::ColorValue => 2,
            _ => 1,
        }
    }
}

/// Keyboard cursor of the Settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SettingView {
    pub row: SettingRow,
    /// The button selected in a row with several buttons.
    pub button: usize,
    /// Which color to change.
    pub color_target: Target,
    /// The swatch selected in the color swatch row.
    pub preset: usize,
}

/// One button click sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickRequest {
    pub key: ClickKey,
    pub volume: u32,
}

/// One sound to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundRequest {
    pub voice: Voice,
    pub cue: SoundCue,
    pub volume: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Tasks,
    Records,
    Settings,
    /// About the app: version, data folder, license.
    About,
}

/// What to do when the window is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    /// First close: show the hint and keep the window.
    ShowHint,
    /// Hide to the tray.
    Hide,
    /// Quit (the "Closing the window quits the app" setting, P-12). A running session is saved as paused.
    Quit,
}

/// The open command palette.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Palette {
    input: String,
    /// The row selected with ↑↓. With no selection, the typed text is run as it is.
    pick: Option<usize>,
    error: String,
}

/// One row of the palette list.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PaletteRow {
    /// ":timer min"
    pub usage: String,
    pub help: String,
    pub picked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PaletteView {
    pub input: String,
    pub rows: Vec<PaletteRow>,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingConfirm {
    action: Action,
    /// The session at the time of asking. If that session ended or changed in the meantime, nothing is discarded.
    session_id: Option<String>,
    /// Whether the button selected with the keys is "Discard". At the time of asking it is the safe one ("Keep going").
    discard: bool,
}

/// Choosing the task to assign a record to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Assign {
    record: i64,
    pick: usize,
}

/// One row of the task picker list.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AssignRow {
    pub title: String,
    pub picked: bool,
    /// The "Unassign" row.
    pub unassign: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AssignView {
    pub record: i64,
    /// Which record it is ("Today 14:00 · 25 min").
    pub title: String,
    pub rows: Vec<AssignRow>,
}

/// Cursor position of the "Show completed tasks" button in the task list (task ids start at 1).
pub const DONE_TOGGLE: i64 = -1;

#[derive(Clone, Debug, PartialEq, Eq)]
enum UndoKind {
    Task { id: i64, was_selected: bool, title: String },
    Record { id: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UndoSlot {
    kind: UndoKind,
    expires_mono: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit {
    id: i64,
    estimate: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TaskRow {
    pub id: i64,
    pub title: String,
    pub done: bool,
    pub selected: bool,
    pub estimate: Option<u32>,
    pub count: i64,
    pub progress: String,
    pub time: String,
    pub can_up: bool,
    pub can_down: bool,
    /// The keyboard cursor is on this row (drawn differently from the selection, docs/behavior.md).
    pub cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RecordView {
    pub id: i64,
    pub when: String,
    pub length: String,
    pub task_id: Option<i64>,
    pub task_title: String,
    /// The keyboard cursor is on this row.
    pub cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Choice {
    pub task_id: i64,
    pub title: String,
}

/// Everything the UI draws (computed in one go).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub mode: Mode,
    pub status: Status,
    pub remaining_ms: i64,
    pub time: String,
    pub status_line: String,
    pub primary: String,
    pub can_adjust_length: bool,
    pub length_note: String,
    pub cycle: String,
    pub next_break: String,
    pub session_target: String,
    pub tasks: Vec<TaskRow>,
    pub done_tasks: Vec<TaskRow>,
    pub show_done: bool,
    pub editing: Option<(i64, String, Option<u32>)>,
    pub page: Page,
    pub records: Vec<RecordView>,
    pub unassigned_only: bool,
    pub unassigned_count: usize,
    pub choices: Vec<Choice>,
    /// The list, while the task to assign a record to is being chosen.
    pub assign: Option<AssignView>,
    /// The keyboard cursor is on the "Show completed tasks" button.
    pub done_toggle_cursor: bool,
    /// Keyboard cursor of the Settings screen (on the Settings screen only).
    pub setting: Option<SettingView>,
    pub confirm: Option<String>,
    /// Whether the button selected with the keys in the confirmation prompt is "Discard".
    pub confirm_discard: bool,
    pub undo: Option<String>,
    pub notice: Option<String>,
    /// Text of the restore button ("Restore backup (2026-12-20)"). Only when there is a backup after a damaged file was quarantined.
    pub restore_offer: Option<String>,
    pub settings: Settings,
    pub title: String,
    pub tray_tip: String,
    pub tray_status: String,
    pub prefs: Prefs,
    /// The rows of the key help while it is shown (built from the keymap table).
    pub help: Option<Vec<keymap::HelpRow>>,
    pub palette: Option<PaletteView>,
    /// Whether the floating timer is to be shown now.
    pub float_visible: bool,
    /// Whether start with Windows is on. `None` outside the Settings screen or when this run cannot manage it.
    pub autostart: Option<bool>,
    /// Do not disturb is turned on in Settings, but Windows did not let the app change it.
    pub dnd_failed: bool,
    /// The key that works everywhere: another program has the combination, or a new one is being chosen.
    pub hotkey_failed: bool,
    pub hotkey_choosing: bool,
    /// Update notice. `None` when this run cannot manage it.
    pub update: Option<UpdateView>,
}

/// Only the parts that change every second (drawn once a second while the window is visible; does not read the database file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerView {
    pub status: Status,
    pub time: String,
    pub title: String,
    pub tray_tip: String,
    pub tray_status: String,
}

/// Conversion to local time (tests swap in a fixed time zone).
pub type ToLocal = fn(i64) -> takt_platform::LocalTime;

pub struct Controller<C: Clock + Clone> {
    svc: Service<C>,
    db_path: PathBuf,
    clock: C,
    opts: takt_service::Options,
    /// The backup file to offer after a damaged file was quarantined.
    restore_offer: Option<PathBuf>,
    to_local: ToLocal,
    page: Page,
    show_done: bool,
    unassigned_only: bool,
    confirm: Option<PendingConfirm>,
    undo: Option<UndoSlot>,
    edit: Option<Edit>,
    notices: Vec<Notice>,
    /// Whether the last action finished without an error (used for clearing the text field and the like).
    pub last_ok: bool,
    /// A session completed while the window was not shown (changes the tray icon, D-08). Cleared when the window is shown or a
    /// session starts.
    pub completed_unseen: bool,
    prefs: Prefs,
    keys: Keymap,
    cursor: Option<i64>,
    help: bool,
    /// The sound to play (the UI takes it). One at a time: when one pass produces several completions, only the last one.
    sound: Option<SoundRequest>,
    /// Button click sound (the UI takes it).
    click: Option<ClickRequest>,
    /// The start or reset button that was just pressed (regardless of the sound settings). When it was pressed with a key, the UI
    /// shows that button pressed for a moment.
    pressed: Option<ClickKey>,
    /// The main window is minimized, or closed to the tray (the UI reports it). Starting with `--tray` does not count.
    main_away: bool,
    /// The floating window that appeared by itself was turned off. Forgotten when the main window comes back.
    float_dismissed: bool,
    palette: Option<Palette>,
    /// `:quit` was run in the palette (the UI takes it and quits).
    quit_requested: bool,
    autostart: Option<Autostart>,
    updates: Updates,
    /// Keyboard cursor of the History screen (record id).
    record_cursor: Option<i64>,
    assign: Option<Assign>,
    /// The task a record was last assigned to. The next choice starts at that row (easy to assign record after record to one task).
    last_assigned: Option<i64>,
    setting: SettingView,
    /// Whether this run can manage the Discord setting (the UI reports it).
    discord_known: bool,
    /// The same for Do not disturb, and whether the last attempt to change it failed.
    dnd_known: bool,
    dnd_failed: bool,
    hotkey_failed: bool,
    hotkey_choosing: bool,
}

impl<C: Clock + Clone> Controller<C> {
    pub fn open(path: &Path, clock: C, opts: takt_service::Options, to_local: ToLocal) -> Result<Controller<C>, StoreError> {
        let svc = Service::open(path, clock.clone(), opts.clone())?;
        let updates = Updates::load(svc.store(), clock.now());
        let mut c = Controller {
            svc,
            db_path: path.to_path_buf(),
            clock,
            opts,
            restore_offer: None,
            to_local,
            page: Page::Tasks,
            show_done: false,
            unassigned_only: true,
            confirm: None,
            undo: None,
            edit: None,
            notices: Vec::new(),
            last_ok: true,
            completed_unseen: false,
            prefs: Prefs::default(),
            keys: Keymap::new(),
            cursor: None,
            help: false,
            sound: None,
            click: None,
            pressed: None,
            main_away: false,
            float_dismissed: false,
            palette: None,
            quit_requested: false,
            autostart: None,
            updates,
            record_cursor: None,
            assign: None,
            last_assigned: None,
            setting: SettingView::default(),
            discord_known: false,
            dnd_known: false,
            dnd_failed: false,
            hotkey_failed: false,
            hotkey_choosing: false,
        };
        c.prefs = Prefs::load(c.svc.store());
        c.apply_lang();
        let info = c.svc.open_info().clone();
        c.notices.extend(open_notices(&info));
        if info.report.quarantined.is_some() {
            c.restore_offer = c.latest_backup();
        }
        // Deletion marks whose undo period is over are cleaned up now (left from the previous run).
        c.purge_deleted();
        Ok(c)
    }

    /// The most recent backup in the backup folder (`takt-YYYY-MM-DD.db`).
    fn latest_backup(&self) -> Option<PathBuf> {
        let (dir, _) = self.opts.backup.as_ref()?;
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| backup_date(p).is_some())
            .collect();
        v.sort();
        v.pop()
    }

    /// Restores from the latest backup. The current file is kept as `takt.before-restore-<ms>.db` (D-15).
    /// If the backup is damaged, nothing is changed and an error is returned.
    fn restore_backup(&mut self) -> Result<(), String> {
        let Some(backup) = self.restore_offer.clone() else { return Ok(()) };
        let dir = self.db_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let wall = self.svc.now().wall_ms;
        // 1) Check on a copy first that the backup opens (the original backup is not touched).
        let check = dir.join(format!("takt.restore-check-{}.db", wall));
        std::fs::copy(&backup, &check).map_err(|e| text::restore_failed(&e.to_string()))?;
        let ok = match takt_store::Store::open(&check) {
            Ok((_, report)) => report.quarantined.is_none(),
            Err(_) => false,
        };
        remove_db_files(&check);
        if !ok {
            self.restore_offer = None;
            return Err(text::restore_failed(text::bad_backup()));
        }
        // 2) Close the current file (swap in an empty temporary file for a moment).
        let scratch = dir.join(format!("takt.scratch-{}.db", wall));
        let tmp = Service::open(&scratch, self.clock.clone(), takt_service::Options::default()).map_err(|e| text::restore_failed(&e.to_string()))?;
        let old = std::mem::replace(&mut self.svc, tmp);
        drop(old);
        // 3) Keep the current file → copy the backup → open again
        let kept = dir.join(format!("takt.before-restore-{}.db", wall));
        let moved = std::fs::rename(&self.db_path, &kept);
        for side in ["-wal", "-shm"] {
            let from = path_with_suffix(&self.db_path, side);
            if from.exists() {
                let _ = std::fs::rename(&from, path_with_suffix(&kept, side));
            }
        }
        let opened = moved
            .and_then(|_| std::fs::copy(&backup, &self.db_path).map(|_| ()))
            .map_err(|e| e.to_string())
            .and_then(|_| Service::open(&self.db_path, self.clock.clone(), self.opts.clone()).map_err(|e| e.to_string()));
        let result = match opened {
            Ok(svc) => {
                self.svc = svc;
                Ok(())
            }
            Err(e) => {
                // Failed: put the kept file back and open it again.
                if kept.exists() {
                    remove_db_files(&self.db_path);
                    let _ = std::fs::rename(&kept, &self.db_path);
                }
                if let Ok(svc) = Service::open(&self.db_path, self.clock.clone(), self.opts.clone()) {
                    self.svc = svc;
                }
                Err(text::restore_failed(&e))
            }
        };
        remove_db_files(&scratch);
        self.restore_offer = None;
        if result.is_ok() {
            self.confirm = None;
            self.undo = None;
            self.edit = None;
            self.notices.retain(|n| !matches!(n, Notice::Quarantined(_)));
            self.prefs = Prefs::load(self.svc.store());
            self.updates.reload(self.svc.store(), self.clock.now());
            self.apply_lang();
            self.cursor = None;
            self.record_cursor = None;
            self.assign = None;
            let date = backup_date(&backup).unwrap_or_default();
            self.notices.insert(0, Notice::Restored(date, kept.clone()));
        }
        result
    }

    /// Makes strings in the chosen language. With "System" the executable decides (the system settings are not read here).
    fn apply_lang(&self) {
        if let Some(l) = self.prefs.lang {
            takt_core::lang::set(l);
        }
    }

    /// Sets the autostart entry (once, when the executable starts). If it is not set, the setting is not shown.
    pub fn set_autostart_entry(&mut self, entry: Option<Autostart>) {
        self.autostart = entry;
    }

    /// Reports that the Discord setting can be managed (once, when the executable starts). If this is not called, the cursor does not
    /// stop on that Settings row.
    pub fn set_discord_known(&mut self, known: bool) {
        self.discord_known = known;
    }

    /// The same for the Do not disturb setting.
    pub fn set_dnd_known(&mut self, known: bool) {
        self.dnd_known = known;
    }

    /// Whether Windows refused the last change of Do not disturb (the UI reports it). The timer does not depend on it.
    pub fn set_dnd_failed(&mut self, failed: bool) {
        self.dnd_failed = failed;
    }

    /// What Do not disturb should be now: on only while a focus session is really running.
    pub fn dnd_want(&mut self) -> Want {
        if !self.prefs.dnd_on {
            return Want::Off;
        }
        let snap = self.svc.snapshot();
        match snap.session_id {
            Some(id) if snap.mode == Mode::Focus && snap.status == Status::Running => Want::Focus(id),
            _ => Want::Rest,
        }
    }

    /// The combination that should be registered with Windows now. None while a new one is being chosen: pressing the current one
    /// then has to reach the Settings screen.
    pub fn hotkey_want(&self) -> Option<Combo> {
        (self.prefs.hotkey_on && !self.hotkey_choosing).then_some(self.prefs.hotkey)
    }

    pub fn hotkey_failed(&self) -> bool {
        self.hotkey_failed
    }

    pub fn timer_state(&mut self) -> (Mode, Status) {
        let s = self.svc.snapshot();
        (s.mode, s.status)
    }

    /// Whether the combination could not be registered because another program has it (the UI reports it).
    pub fn set_hotkey_failed(&mut self, failed: bool) {
        self.hotkey_failed = failed;
    }

    /// Makes update checks possible (once, when the executable starts). If this is not called, the setting is not shown and no check
    /// is made.
    pub fn enable_updates(&mut self, first_delay_ms: i64) {
        self.updates.enable(first_delay_ms);
    }

    /// Whether it is time for an update check ([`Updates::next`]).
    pub fn next_update(&mut self) -> Next {
        self.updates.next(self.prefs.update_on, self.svc.store(), self.clock.now())
    }

    /// The result of the check. `None` if it failed.
    pub fn update_finished(&mut self, got: Option<Release>) {
        self.updates.finish(self.prefs.update_on, self.svc.store(), got);
    }

    /// Whether the main window went away (minimized or closed) or came back.
    pub fn set_main_away(&mut self, away: bool) {
        self.main_away = away;
        if !away {
            self.float_dismissed = false;
        }
    }

    /// Whether the floating timer is to be shown: it is turned on, or the main window is away and it appears by itself.
    pub fn float_visible(&self) -> bool {
        self.prefs.float_on || (self.prefs.float_auto && self.main_away && !self.float_dismissed)
    }

    pub fn float_place(&self) -> Option<FloatPlace> {
        self.svc.store().get_setting(K_FLOAT_PLACE).ok().flatten().and_then(|v| FloatPlace::parse(&v))
    }

    pub fn save_float_place(&mut self, p: FloatPlace) {
        if let Err(e) = self.svc.store().set_setting(K_FLOAT_PLACE, &p.to_setting()) {
            self.notify(Notice::StoreError(e.to_string()));
        }
    }

    pub fn palette_open(&self) -> bool {
        self.palette.is_some()
    }

    /// `:quit` from the palette (true only once).
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit_requested)
    }

    pub fn service(&mut self) -> &mut Service<C> {
        &mut self.svc
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// On wake-up. Completion, sleep detection, checkpoint, and the end of the undo period.
    pub fn tick(&mut self) -> Vec<Event> {
        let events = self.svc.tick();
        self.absorb(&events);
        let now = self.svc.now();
        if self.undo.as_ref().is_some_and(|u| now.mono_ms >= u.expires_mono) {
            self.finalize_undo();
        }
        events
    }

    /// Sleep and shutdown notifications (platform → Action).
    pub fn system(&mut self, action: Action) -> Vec<Event> {
        let events = self.svc.dispatch(action).unwrap_or_default();
        self.absorb(&events);
        events
    }

    /// Explicit quit: saves the session as paused.
    pub fn shutdown(&mut self) -> Vec<Event> {
        let events = self.svc.shutdown();
        self.absorb(&events);
        events
    }

    /// Milliseconds until the next wake-up. With `visible`, at every change of the second (for display); otherwise only for
    /// completion and checkpoint.
    pub fn next_wake_in_ms(&mut self, visible: bool) -> Option<i64> {
        let now = self.svc.now();
        let mut wake: Option<i64> = self.svc.next_wake_mono().map(|t| t - now.mono_ms);
        if visible && self.svc.snapshot().status == Status::Running {
            let rem = self.svc.snapshot().remaining_ms;
            let to_next_second = rem % 1000;
            let next = if to_next_second == 0 { 1000 } else { to_next_second };
            wake = Some(wake.map_or(next, |w| w.min(next)));
        }
        if let Some(u) = &self.undo {
            let d = u.expires_mono - now.mono_ms;
            wake = Some(wake.map_or(d, |w| w.min(d)));
        }
        wake.map(|w| w.max(1))
    }

    /// One action. The UI uses the returned events (completion, sound and so on) for the tray icon and the like.
    pub fn handle(&mut self, cmd: Cmd) -> Vec<Event> {
        let mut events = Vec::new();
        let result = self.apply(cmd, &mut events);
        self.last_ok = result.is_ok();
        if let Err(msg) = result {
            self.push_notice(msg);
        }
        self.absorb(&events);
        events
    }

    /// Closing the window (X, Alt+F4). P-12: the hint is shown the first time only.
    pub fn close_requested(&mut self) -> CloseOutcome {
        if self.prefs.close == CloseAction::Quit {
            return CloseOutcome::Quit;
        }
        let shown = self.svc.store().get_setting(K_CLOSE_HINT_SHOWN).ok().flatten().is_some();
        if shown {
            return CloseOutcome::Hide;
        }
        let _ = self.svc.store().set_setting(K_CLOSE_HINT_SHOWN, "1");
        self.notices.retain(|n| *n != Notice::CloseHint);
        self.notices.insert(0, Notice::CloseHint);
        CloseOutcome::ShowHint
    }

    fn dispatch(&mut self, action: Action, events: &mut Vec<Event>) -> Result<(), String> {
        match self.svc.dispatch(action) {
            Ok(ev) => {
                events.extend(ev);
                Ok(())
            }
            Err(takt_core::Rejected::NotReady) => Err(text::not_ready_length().into()),
            Err(r) => Err(r.to_string()),
        }
    }

    fn timer_action(&mut self, action: Action, events: &mut Vec<Event>) -> Result<(), String> {
        if self.svc.needs_confirmation(&action) {
            // The timer keeps running while the confirmation is pending (docs/behavior.md).
            let session_id = self.svc.snapshot().session_id;
            self.confirm = Some(PendingConfirm { action, session_id, discard: false });
            return Ok(());
        }
        self.confirm = None;
        self.dispatch(action, events)
    }

    fn apply(&mut self, cmd: Cmd, events: &mut Vec<Event>) -> Result<(), String> {
        match cmd {
            Cmd::Toggle => {
                self.completed_unseen = false;
                self.dispatch(Action::Toggle, events)
            }
            Cmd::Reset => self.timer_action(Action::Reset, events),
            Cmd::Press(key) => {
                // A pressed button makes its sound even if the action stops at a confirmation prompt (it answers the press itself).
                self.pressed = Some(key);
                if self.prefs.click_on && self.prefs.volume > 0 {
                    self.click = Some(ClickRequest { key, volume: self.prefs.volume });
                }
                let cmd = match key {
                    ClickKey::Start => Cmd::Toggle,
                    ClickKey::Reset => Cmd::Reset,
                };
                self.apply(cmd, events)
            }
            Cmd::SwitchMode(m) => self.timer_action(Action::SwitchMode(m), events),
            Cmd::ConfirmYes => {
                let Some(p) = self.confirm.take() else { return Ok(()) };
                let snap = self.svc.snapshot();
                // If that focus session ended while asking (its completion is recorded) or the session became another one, nothing is
                // discarded.
                if snap.session_id != p.session_id || !self.svc.needs_confirmation(&p.action) {
                    return Ok(());
                }
                self.dispatch(p.action, events)
            }
            Cmd::ConfirmNo => {
                self.confirm = None;
                Ok(())
            }
            Cmd::AdjustLength(delta_min) => {
                let snap = self.svc.snapshot();
                if snap.status != Status::Ready {
                    return Err(text::not_ready_length().into());
                }
                let cur_min = snap.target_ms / takt_core::settings::MINUTE_MS;
                let next = (cur_min + delta_min).clamp(takt_core::settings::MIN_MINUTES, takt_core::settings::MAX_MINUTES);
                if next == cur_min && snap.target_ms % takt_core::settings::MINUTE_MS == 0 {
                    return Ok(());
                }
                self.dispatch(Action::SetSessionLength(next * takt_core::settings::MINUTE_MS), events)
            }
            Cmd::DefaultLength => {
                let snap = self.svc.snapshot();
                let def = self.svc.settings().length(snap.mode);
                if snap.status != Status::Ready || snap.target_ms == def {
                    // With nothing to take back in this session, the next focus length set with `:timer` is taken back (the same order
                    // as the notice on screen).
                    if snap.next_focus_ms.is_some() {
                        return self.dispatch(Action::SetNextFocusLength(None), events);
                    }
                    return Ok(());
                }
                self.dispatch(Action::SetSessionLength(def), events)
            }
            Cmd::ResetCycle => self.dispatch(Action::ResetCycle, events),
            Cmd::AddTask(title) => {
                let wall = self.svc.now().wall_ms;
                if title.trim().is_empty() {
                    return Ok(()); // Enter in an empty field: do nothing
                }
                self.svc.store_mut().add_task(&title, None, wall).map(|_| ()).map_err(|e| e.to_string())
            }
            Cmd::BeginEdit(id) => {
                let task = self.find_task(id).ok_or_else(|| text::no_such_task().to_string())?;
                self.edit = Some(Edit { id, estimate: task.estimate });
                Ok(())
            }
            Cmd::EditEstimate(delta) => {
                if let Some(e) = &mut self.edit {
                    let cur = e.estimate.unwrap_or(0) as i64;
                    let next = (cur + delta).clamp(0, 99);
                    e.estimate = if next == 0 { None } else { Some(next as u32) };
                }
                Ok(())
            }
            Cmd::SaveEdit { title } => {
                let Some(e) = self.edit.clone() else { return Ok(()) };
                let store = self.svc.store_mut();
                // An empty title changes nothing and the edit goes on (error notice).
                store.rename_task(e.id, &title).map_err(|e| e.to_string())?;
                store.set_task_estimate(e.id, e.estimate).map_err(|e| e.to_string())?;
                self.edit = None;
                Ok(())
            }
            Cmd::CancelEdit => {
                self.edit = None;
                Ok(())
            }
            Cmd::SetDone(id, done) => {
                if self.edit.as_ref().is_some_and(|e| e.id == id) {
                    self.edit = None;
                }
                self.svc.set_task_done(id, done).map(|ev| events.extend(ev)).map_err(service_msg)
            }
            Cmd::DeleteTask(id) => {
                let task = self.find_task(id).ok_or_else(|| text::no_such_task().to_string())?;
                let was_selected = self.svc.snapshot().selected_task == Some(id);
                if self.edit.as_ref().is_some_and(|e| e.id == id) {
                    self.edit = None;
                }
                self.finalize_undo();
                self.svc.delete_task(id).map(|ev| events.extend(ev)).map_err(service_msg)?;
                self.set_undo(UndoKind::Task { id, was_selected, title: task.title });
                Ok(())
            }
            Cmd::Undo => {
                let Some(u) = self.undo.take() else { return Ok(()) };
                match u.kind {
                    UndoKind::Task { id, was_selected, .. } => {
                        self.svc.store_mut().restore_task(id).map_err(|e| e.to_string())?;
                        // Select it again if it was selected before the delete and no other task was chosen in the meantime.
                        if was_selected && self.svc.snapshot().selected_task.is_none() {
                            self.svc.select_task(Some(id)).map(|ev| events.extend(ev)).map_err(service_msg)?;
                        }
                        Ok(())
                    }
                    UndoKind::Record { id } => {
                        self.svc.store_mut().restore_record(id).map_err(|e| e.to_string())?;
                        self.keep_record_cursor();
                        Ok(())
                    }
                }
            }
            Cmd::MoveTask { id, up } => {
                let all = self.svc.store().list_tasks(true).map_err(|e| e.to_string())?;
                // One step within the visible list (tasks not completed). The stored order is the full order, completed tasks included.
                let visible: Vec<&Task> = all.iter().filter(|t| !t.done).collect();
                let Some(i) = visible.iter().position(|t| t.id == id) else { return Ok(()) };
                let neighbor = if up {
                    if i == 0 {
                        return Ok(());
                    }
                    visible[i - 1].id
                } else {
                    match visible.get(i + 1) {
                        Some(t) => t.id,
                        None => return Ok(()),
                    }
                };
                let to = all.iter().position(|t| t.id == neighbor).unwrap_or(0);
                self.svc.store_mut().move_task(id, to).map_err(|e| e.to_string())
            }
            Cmd::ClickTask(id) => {
                let Some(task) = self.find_task(id) else { return Ok(()) };
                self.cursor = Some(id);
                if task.done {
                    return Ok(()); // a completed task cannot be selected (docs/behavior.md)
                }
                let selected = self.svc.snapshot().selected_task == Some(id);
                let target = if selected { None } else { Some(id) };
                self.svc.select_task(target).map(|ev| events.extend(ev)).map_err(service_msg)
            }
            Cmd::ShowDone(on) => {
                self.show_done = on;
                Ok(())
            }
            Cmd::Page(p) => {
                self.page = p;
                self.hotkey_choosing = false;
                self.edit = None;
                self.assign = None;
                self.updates.forget_answer();
                if p == Page::Records {
                    self.keep_record_cursor();
                }
                Ok(())
            }
            Cmd::RecordFilter { unassigned_only } => {
                self.unassigned_only = unassigned_only;
                self.assign = None;
                self.keep_record_cursor();
                Ok(())
            }
            Cmd::AssignRecord { record, task } => {
                let before = self.record_rows();
                self.assign = None;
                self.svc.store_mut().assign_record(record, task).map_err(|e| e.to_string())?;
                if task.is_some() {
                    self.last_assigned = task;
                }
                self.record_cursor_after_leave(record, &before);
                Ok(())
            }
            Cmd::DeleteRecord(id) => {
                let before = self.record_rows();
                self.assign = None;
                self.finalize_undo();
                let wall = self.svc.now().wall_ms;
                self.svc.store_mut().delete_record(id, wall).map_err(|e| e.to_string())?;
                self.set_undo(UndoKind::Record { id });
                self.record_cursor_after_leave(id, &before);
                Ok(())
            }
            Cmd::AssignOpen(record) => {
                if !self.record_rows().contains(&record) {
                    return Ok(());
                }
                self.record_cursor = Some(record);
                let choices = self.assign_choices(record);
                let assigned = self.record_task(record);
                // Start at the task it is assigned to now, or else at the task last assigned.
                let pick = [assigned, self.last_assigned].iter().flatten().find_map(|t| choices.iter().position(|c| *c == Some(*t))).unwrap_or(0);
                self.assign = Some(Assign { record, pick });
                Ok(())
            }
            Cmd::AssignChoose(i) => {
                // With nothing to choose (no tasks at all), just close.
                let Some(a) = self.assign.take() else { return Ok(()) };
                match self.assign_choices(a.record).get(i).copied() {
                    Some(task) => self.apply(Cmd::AssignRecord { record: a.record, task }, events),
                    None => Ok(()),
                }
            }
            Cmd::AssignClose => {
                self.assign = None;
                Ok(())
            }
            Cmd::SetRecordCursor(id) => {
                self.record_cursor = Some(id);
                Ok(())
            }
            Cmd::SettingLength { mode, delta_min } => {
                let mut s = self.svc.settings().clone();
                let cur = match mode {
                    Mode::Focus => &mut s.focus_ms,
                    Mode::ShortBreak => &mut s.short_break_ms,
                    Mode::LongBreak => &mut s.long_break_ms,
                };
                let min = (*cur / takt_core::settings::MINUTE_MS + delta_min)
                    .clamp(takt_core::settings::MIN_MINUTES, takt_core::settings::MAX_MINUTES);
                *cur = min * takt_core::settings::MINUTE_MS;
                self.update_settings(s, events)
            }
            Cmd::SettingInterval(delta) => {
                let mut s = self.svc.settings().clone();
                s.long_break_interval = (s.long_break_interval as i64 + delta)
                    .clamp(takt_core::settings::MIN_INTERVAL as i64, takt_core::settings::MAX_INTERVAL as i64)
                    as u32;
                self.update_settings(s, events)
            }
            Cmd::SettingAutoBreaks(on) => {
                let mut s = self.svc.settings().clone();
                s.auto_start_breaks = on;
                self.update_settings(s, events)
            }
            Cmd::SettingAutoFocus(on) => {
                let mut s = self.svc.settings().clone();
                s.auto_start_focus = on;
                self.update_settings(s, events)
            }
            Cmd::DismissNotice => {
                if !self.notices.is_empty() {
                    let n = self.notices.remove(0);
                    if matches!(n, Notice::Quarantined(_)) {
                        self.restore_offer = None; // dismissing the notice withdraws the offer too
                    }
                }
                Ok(())
            }
            Cmd::CloseRequested => {
                self.close_requested();
                Ok(())
            }
            Cmd::RestoreBackup => self.restore_backup(),
            Cmd::SetCursor(id) => {
                self.cursor = Some(id);
                Ok(())
            }
            Cmd::Help(on) => {
                self.hotkey_choosing = false;
                self.help = on;
                Ok(())
            }
            Cmd::EscapeInput { editing, text: t } => {
                if !self.prefs.vim {
                    if editing {
                        self.edit = None;
                    }
                    return Ok(());
                }
                if editing {
                    if t.trim().is_empty() {
                        self.edit = None; // empty title: leave without changing anything
                        return Ok(());
                    }
                    return self.apply(Cmd::SaveEdit { title: t }, events);
                }
                self.apply(Cmd::AddTask(t), events)
            }
            Cmd::SetTheme(t) => self.set_prefs(|p| p.theme = t),
            Cmd::SetLang(l) => {
                self.set_prefs(|p| p.lang = l)?;
                self.apply_lang();
                Ok(())
            }
            Cmd::LangBy(d) => {
                let choices: Vec<Option<Lang>> = std::iter::once(None).chain(Lang::ALL.iter().copied().map(Some)).collect();
                let now = choices.iter().position(|l| *l == self.prefs.lang).unwrap_or(0) as i32;
                self.apply(Cmd::SetLang(choices[(now + d).rem_euclid(choices.len() as i32) as usize]), events)
            }
            Cmd::SetVim(on) => {
                self.keys.clear();
                self.set_prefs(|p| p.vim = on)
            }
            Cmd::SetCloseAction(a) => self.set_prefs(|p| p.close = a),
            Cmd::SetSoundOn(on) => {
                if !on {
                    self.sound = None;
                }
                self.set_prefs(|p| p.sound_on = on)
            }
            Cmd::Volume(delta) => self.set_prefs(|p| {
                let v = (p.volume as i64 + delta * VOLUME_STEP).clamp(0, 100);
                // Snap to the 10% steps (even if the database file holds another value)
                p.volume = ((v + VOLUME_STEP / 2) / VOLUME_STEP * VOLUME_STEP).clamp(0, 100) as u32;
            }),
            Cmd::SetVoice { cue, voice } => {
                self.set_prefs(|p| match cue {
                    SoundCue::FocusDone => p.focus_voice = voice,
                    SoundCue::BreakDone => p.break_voice = voice,
                })?;
                // Play it once as soon as it is chosen (the same as the preview)
                self.sound = Some(SoundRequest { voice, cue, volume: self.prefs.volume });
                Ok(())
            }
            Cmd::VoiceBy { cue, delta } => {
                let all = Voice::ALL;
                let i = all.iter().position(|v| *v == self.prefs.voice(cue)).unwrap_or(0) as i32;
                let voice = all[(i + delta).rem_euclid(all.len() as i32) as usize];
                self.apply(Cmd::SetVoice { cue, voice }, events)
            }
            Cmd::PreviewSound(cue) => {
                self.sound = Some(SoundRequest { voice: self.prefs.voice(cue), cue, volume: self.prefs.volume });
                Ok(())
            }
            Cmd::SetClickOn(on) => self.set_prefs(|p| p.click_on = on),
            Cmd::ToggleFloat => {
                if self.float_visible() {
                    self.float_dismissed = self.main_away;
                    self.set_prefs(|p| p.float_on = false)
                } else {
                    self.set_prefs(|p| p.float_on = true)
                }
            }
            Cmd::SetFloatAuto(on) => self.set_prefs(|p| p.float_auto = on),
            Cmd::Palette(on) => {
                self.palette = on.then(Palette::default);
                Ok(())
            }
            Cmd::PaletteEdit(input) => {
                if let Some(p) = &mut self.palette {
                    if p.input != input {
                        *p = Palette { input, ..Palette::default() };
                    }
                }
                Ok(())
            }
            Cmd::PaletteMove(delta) => {
                if let Some(p) = &mut self.palette {
                    let n = command::suggestions(&p.input).len() as i64;
                    if n > 0 {
                        // With nothing selected, ↓ goes to the first row and ↑ to the last
                        let cur = p.pick.map(|i| i as i64).unwrap_or(if delta > 0 { -1 } else { n });
                        p.pick = Some((cur + delta).rem_euclid(n) as usize);
                    }
                }
                Ok(())
            }
            Cmd::PalettePick { index, run } => {
                let Some(p) = &mut self.palette else { return Ok(()) };
                let Some(spec) = command::suggestions(&p.input).get(index.or(p.pick).unwrap_or(0)).copied() else { return Ok(()) };
                let line = command::fill(spec, &p.input);
                if run && spec.arg.is_none() {
                    return self.run_command(&line, events);
                }
                *p = Palette { input: line, ..Palette::default() };
                Ok(())
            }
            Cmd::PaletteRun(line) => {
                let Some(p) = &mut self.palette else { return Ok(()) };
                p.input = line.clone();
                let picked = p.pick.and_then(|i| command::suggestions(&line).get(i).copied());
                let Some(spec) = picked else { return self.run_command(&line, events) };
                let filled = command::fill(spec, &line);
                if !spec.arg.is_none() && filled.ends_with(' ') {
                    // The chosen command still needs something typed after it: fill it in and wait
                    *p = Palette { input: filled, ..Palette::default() };
                    return Ok(());
                }
                self.run_command(&filled, events)
            }
            Cmd::SetColor { target, color } => self.set_prefs(|p| p.colors.set(target, color)),
            Cmd::SetColorText { target, text: t } => {
                let c = Rgb::parse(&t).ok_or(text::bad_color())?;
                self.notices.retain(|n| !matches!(n, Notice::Other(s) if s == text::bad_color()));
                self.set_prefs(|p| p.colors.set(target, Some(c)))
            }
            Cmd::ResetColors => self.set_prefs(|p| p.colors = Default::default()),
            Cmd::ColorTarget(t) => {
                self.setting.color_target = t;
                Ok(())
            }
            Cmd::SettingCursor(row) => {
                if self.setting.row != row {
                    self.setting.row = row;
                    self.setting.button = 0;
                    self.hotkey_choosing = false;
                }
                Ok(())
            }
            Cmd::SetDiscord(on) => self.set_prefs(|p| p.discord_on = on),
            Cmd::SetDnd(on) => self.set_prefs(|p| p.dnd_on = on),
            Cmd::SetHotkeyOn(on) => {
                self.hotkey_choosing = false;
                self.set_prefs(|p| p.hotkey_on = on)
            }
            Cmd::ChooseHotkey(on) => {
                self.hotkey_choosing = on && self.prefs.hotkey_on;
                if self.hotkey_choosing {
                    self.setting.row = SettingRow::HotkeyKeys;
                    self.setting.button = 0;
                }
                Ok(())
            }
            Cmd::SetHotkey(combo) => {
                self.hotkey_choosing = false;
                self.set_prefs(|p| p.hotkey = combo)
            }
            Cmd::SetUpdateCheck(on) => {
                self.set_prefs(|p| p.update_on = on)?;
                if !on {
                    self.updates.turned_off();
                }
                Ok(())
            }
            Cmd::CheckUpdate => {
                self.updates.check_now(self.prefs.update_on);
                Ok(())
            }
            Cmd::SkipUpdate => {
                self.updates.skip(self.svc.store());
                Ok(())
            }
            Cmd::SetAutostart(on) => match &self.autostart {
                Some(a) => a.set(on).map_err(|e| text::autostart_failed(&e)),
                None => Ok(()),
            },
        }
    }

    /// One command line from the palette. On success the palette closes; on failure the reason is shown inside the palette (the
    /// notice line at the bottom of the window is covered).
    fn run_command(&mut self, line: &str, events: &mut Vec<Event>) -> Result<(), String> {
        let done = match command::parse(line) {
            Ok(None) => return Ok(()),
            Ok(Some(c)) => self.execute(c, events),
            Err(e) => Err(e),
        };
        match done {
            Ok(()) => self.palette = None,
            Err(e) => {
                if let Some(p) = &mut self.palette {
                    p.error = e;
                }
            }
        }
        Ok(())
    }

    /// Command → the same action as the button on screen. Discarding a running focus session goes through the same confirmation prompt.
    fn execute(&mut self, c: Command, events: &mut Vec<Event>) -> Result<(), String> {
        let snap = self.svc.snapshot();
        match c {
            Command::Timer(min) => {
                let ms = min * takt_core::settings::MINUTE_MS;
                self.dispatch(Action::SetNextFocusLength(Some(ms)), events)?;
                if !(snap.mode == Mode::Focus && snap.status == Status::Ready) {
                    let set = self.svc.snapshot().next_focus_ms;
                    self.notices.retain(|n| !matches!(n, Notice::NextFocus(..)));
                    let default_ms = self.svc.settings().focus_ms;
                    self.notify(Notice::NextFocus(set, default_ms));
                }
                Ok(())
            }
            Command::Add(title) => {
                self.apply(Cmd::AddTask(title), events)?;
                self.apply(Cmd::Page(Page::Tasks), events)
            }
            Command::Start if snap.status == Status::Running => Err(text::already_running().into()),
            Command::Start => {
                self.completed_unseen = false;
                self.dispatch(Action::Start, events)
            }
            Command::Stop if snap.status != Status::Running => Err(text::not_running().into()),
            Command::Stop => self.dispatch(Action::Pause, events),
            Command::Reset => self.apply(Cmd::Reset, events),
            Command::Settings => self.apply(Cmd::Page(Page::Settings), events),
            Command::Quit => {
                self.quit_requested = true;
                Ok(())
            }
        }
    }

    fn set_prefs(&mut self, f: impl FnOnce(&mut Prefs)) -> Result<(), String> {
        let mut p = self.prefs.clone();
        f(&mut p);
        if p == self.prefs {
            return Ok(());
        }
        p.save(self.svc.store())?;
        self.prefs = p;
        Ok(())
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    pub fn help_open(&self) -> bool {
        self.help
    }

    /// Takes the sound to play (returned only once).
    pub fn take_sound(&mut self) -> Option<SoundRequest> {
        self.sound.take()
    }

    /// Takes the button click sound to play (returned only once).
    pub fn take_click(&mut self) -> Option<ClickRequest> {
        self.click.take()
    }

    /// Takes the start or reset button that was just pressed (only once).
    pub fn take_pressed(&mut self) -> Option<ClickKey> {
        self.pressed.take()
    }

    /// Places the keyboard cursor can go to (in the order shown): tasks not completed, the button that expands the completed tasks
    /// if there are any ([`DONE_TOGGLE`]), and the completed tasks if they are expanded.
    fn cursor_rows(&self) -> Vec<(i64, bool)> {
        let all = self.svc.store().list_tasks(true).unwrap_or_default();
        let mut rows: Vec<(i64, bool)> = all.iter().filter(|t| !t.done).map(|t| (t.id, false)).collect();
        if all.iter().any(|t| t.done) {
            rows.push((DONE_TOGGLE, false));
        }
        if self.show_done {
            rows.extend(all.iter().filter(|t| t.done).map(|t| (t.id, true)));
        }
        rows
    }

    /// The current cursor (none if there is none or its task is gone).
    pub fn cursor(&self) -> Option<i64> {
        let id = self.cursor?;
        self.cursor_rows().iter().any(|(r, _)| *r == id).then_some(id)
    }

    fn move_cursor(&mut self, to: impl FnOnce(Option<usize>, usize) -> usize) {
        let rows = self.cursor_rows();
        if rows.is_empty() {
            self.cursor = None;
            return;
        }
        let cur = self.cursor().and_then(|id| rows.iter().position(|(r, _)| *r == id));
        let i = to(cur, rows.len()).min(rows.len() - 1);
        self.cursor = Some(rows[i].0);
    }

    /// When the cursor row leaves the list (deleted or completed), the cursor goes to the next row, or to the previous one if none follows.
    fn cursor_after_leave(&mut self, id: i64, rows_before: &[(i64, bool)]) {
        if self.cursor != Some(id) {
            return;
        }
        let rows = self.cursor_rows();
        let i = rows_before.iter().position(|(r, _)| *r == id).unwrap_or(0);
        // Go to the next task, never to the button (so that deleting or selecting can go on after a delete).
        let next = rows_before[i + 1..]
            .iter()
            .chain(rows_before[..i].iter().rev())
            .filter(|(r, _)| *r != DONE_TOGGLE)
            .find(|(r, _)| rows.iter().any(|(x, _)| x == r));
        self.cursor = next.map(|(r, _)| *r).or(self.cursor().filter(|c| *c != id));
    }

    /// The records the History screen shows now (in the order shown).
    fn record_rows(&self) -> Vec<i64> {
        self.svc.store().list_records(self.unassigned_only, RECORD_LIMIT).unwrap_or_default().iter().map(|r| r.id).collect()
    }

    /// Cursor of the History screen (none if there is none or its record left the list).
    pub fn record_cursor(&self) -> Option<i64> {
        let id = self.record_cursor?;
        self.record_rows().contains(&id).then_some(id)
    }

    /// The History screen always has a cursor (if there is at least one record), so that Enter can assign a task right after the
    /// screen is entered. The row it was on if that row is still there, otherwise the first row. The outline is shown only after the
    /// keyboard was used.
    fn keep_record_cursor(&mut self) {
        if self.record_cursor().is_none() {
            self.record_cursor = self.record_rows().first().copied();
        }
    }

    /// The task the record is assigned to now.
    fn record_task(&self, record: i64) -> Option<i64> {
        self.svc.store().list_records(false, RECORD_LIMIT).unwrap_or_default().iter().find(|r| r.id == record).and_then(|r| r.task_id)
    }

    /// What a record can be assigned to (in the order shown): tasks not completed, completed tasks, and at the very end Unassign
    /// (`None`) if it is already assigned.
    fn assign_choices(&self, record: i64) -> Vec<Option<i64>> {
        let all = self.svc.store().list_tasks(true).unwrap_or_default();
        let mut v: Vec<Option<i64>> = all.iter().filter(|t| !t.done).chain(all.iter().filter(|t| t.done)).map(|t| Some(t.id)).collect();
        if self.record_task(record).is_some() {
            v.push(None);
        }
        v
    }

    /// When the cursor row leaves the list (assigned or deleted), the cursor goes to the next row, or to the previous one if none follows.
    fn record_cursor_after_leave(&mut self, id: i64, rows_before: &[i64]) {
        if self.record_cursor != Some(id) {
            return;
        }
        let rows = self.record_rows();
        if rows.contains(&id) {
            return;
        }
        let i = rows_before.iter().position(|r| *r == id).unwrap_or(0);
        self.record_cursor = rows_before[i + 1..].iter().chain(rows_before[..i].iter().rev()).find(|r| rows.contains(r)).copied();
    }

    /// The current area: 0 tasks, 1 unassigned records, 2 all records. The Settings and About screens are not areas.
    fn area(&self) -> Option<usize> {
        match (self.page, self.unassigned_only) {
            (Page::Tasks, _) => Some(0),
            (Page::Records, true) => Some(1),
            (Page::Records, false) => Some(2),
            _ => None,
        }
    }

    /// Moves to another area with the keys.
    fn go_area(&mut self, area: usize) -> Vec<Event> {
        let mut ev = self.handle(Cmd::Page(if area == 0 { Page::Tasks } else { Page::Records }));
        if area > 0 {
            ev.extend(self.handle(Cmd::RecordFilter { unassigned_only: area == 1 }));
        }
        ev
    }

    /// The Settings rows the cursor can stop on now (in the order shown). A setting that this run cannot manage is not on screen either.
    fn setting_rows(&self) -> Vec<SettingRow> {
        SettingRow::ALL
            .into_iter()
            .filter(|r| match r {
                SettingRow::UpdateFound => self.updates.shown().is_some(),
                SettingRow::Autostart => self.autostart.is_some(),
                SettingRow::Discord => self.discord_known,
                SettingRow::Dnd => self.dnd_known,
                SettingRow::HotkeyKeys => self.prefs.hotkey_on,
                SettingRow::UpdateCheck | SettingRow::UpdateNow => self.updates.known(),
                _ => true,
            })
            .collect()
    }

    /// Cursor of the Settings screen. If its row is gone (the update notice was skipped, for example), the first row after it.
    pub fn setting(&self) -> SettingView {
        let rows = self.setting_rows();
        let mut v = self.setting;
        if !rows.contains(&v.row) {
            let at = SettingRow::ALL.iter().position(|r| *r == v.row).unwrap_or(0);
            v.row = SettingRow::ALL[at..].iter().find(|r| rows.contains(r)).or(rows.last()).copied().unwrap_or_default();
            v.button = 0;
        }
        v
    }

    /// One key in Normal state (outside text fields). The UI moves keyboard focus according to `outcome`.
    pub fn key(&mut self, input: &KeyInput) -> (KeyOutcome, Vec<Event>) {
        let Some(chord) = keymap::chord(input) else { return (KeyOutcome::Ignored, Vec::new()) };
        // A new combination is being chosen: the window takes the usable ones before they get here ([`Cmd::SetHotkey`]).
        if self.hotkey_choosing {
            if chord == "Esc" {
                self.hotkey_choosing = false;
            }
            return (KeyOutcome::Handled, Vec::new());
        }
        // While the confirmation prompt is shown, only the keys of its buttons are heard (the keys of the help if the help covers it).
        if self.confirm.is_some() && !self.help && self.palette.is_none() {
            self.keys.clear();
            return self.confirm_key(&chord);
        }
        let now = self.svc.now().mono_ms;
        match self.keys.press(&chord, self.prefs.vim, now) {
            Press::Unhandled => (KeyOutcome::Ignored, Vec::new()),
            Press::Pending => (KeyOutcome::Handled, Vec::new()),
            Press::Action(a) => self.key_action(a),
        }
    }

    /// Keys of the confirmation prompt: left/right and Tab move between the buttons, Enter and Space press one. y discards, n and
    /// Esc keep going. Other keys do nothing (so that no other action slips in before the question is answered).
    fn confirm_key(&mut self, chord: &str) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let discard = self.confirm.as_ref().is_some_and(|c| c.discard);
        match chord {
            "←" | "→" | "Tab" | "Shift+Tab" => {}
            "h" | "l" if self.prefs.vim => {}
            "y" => return (Refocus, self.handle(Cmd::ConfirmYes)),
            "n" | "Esc" => return (Refocus, self.handle(Cmd::ConfirmNo)),
            "Enter" | "Space" => return (Refocus, self.handle(if discard { Cmd::ConfirmYes } else { Cmd::ConfirmNo })),
            _ => return (Handled, Vec::new()),
        }
        if let Some(c) = &mut self.confirm {
            c.discard = !c.discard;
        }
        (Handled, Vec::new())
    }

    /// Key action → the same Cmd as the mouse.
    pub fn key_action(&mut self, a: KeyAction) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let scroll = |a: KeyAction| match a {
            KeyAction::CursorDown => Some(1),
            KeyAction::CursorUp => Some(-1),
            KeyAction::CursorFirst => Some(-10_000),
            KeyAction::CursorLast => Some(10_000),
            _ => None,
        };
        // While the help is shown, only the keys that scroll up and down and the keys that close it are heard.
        if self.help {
            if matches!(a, KeyAction::Help | KeyAction::Escape | KeyAction::Select) {
                self.help = false;
            }
            return (scroll(a).map_or(Handled, Scroll), Vec::new());
        }
        // A key that came from outside the input field while the palette is open (normally the input field gets it): closing key only.
        if self.palette.is_some() {
            if a == KeyAction::Escape {
                return (Refocus, self.handle(Cmd::Palette(false)));
            }
            return (FocusPalette, Vec::new());
        }
        if self.assign.is_some() {
            return self.assign_key(a);
        }
        let run = |c: &mut Self, cmd: Cmd, out: KeyOutcome| (out, c.handle(cmd));
        // Keys that are the same on every screen
        match a {
            KeyAction::AddTask => {
                if self.page != Page::Tasks {
                    self.handle(Cmd::Page(Page::Tasks));
                }
                self.edit = None;
                return (FocusAdd, Vec::new());
            }
            KeyAction::Undo => return run(self, Cmd::Undo, Handled),
            KeyAction::Records => {
                if self.page == Page::Records {
                    return run(self, Cmd::Page(Page::Tasks), Refocus);
                }
                let area = if self.unassigned_only { 1 } else { 2 };
                return (Refocus, self.go_area(area));
            }
            KeyAction::Settings => {
                let p = if self.page == Page::Settings { Page::Tasks } else { Page::Settings };
                return run(self, Cmd::Page(p), Refocus);
            }
            KeyAction::Float => return run(self, Cmd::ToggleFloat, Handled),
            KeyAction::Palette => return run(self, Cmd::Palette(true), FocusPalette),
            KeyAction::Help => {
                self.help = true;
                return (Handled, Vec::new());
            }
            KeyAction::Escape => {
                // Close → Tasks screen → deselect → hide the cursor (docs/behavior.md)
                if self.confirm.is_some() {
                    return run(self, Cmd::ConfirmNo, Refocus);
                }
                if self.page != Page::Tasks {
                    return run(self, Cmd::Page(Page::Tasks), Refocus);
                }
                if let Some(id) = self.svc.snapshot().selected_task {
                    return run(self, Cmd::ClickTask(id), Refocus);
                }
                if self.cursor.take().is_some() {
                    return (Refocus, Vec::new());
                }
                return (Ignored, Vec::new());
            }
            _ => {}
        }
        match self.page {
            Page::Settings => return self.setting_key(a),
            // About screen: scrolling up and down only. Buttons are reached with Tab and then pressed.
            Page::About => return (scroll(a).map_or(Ignored, Scroll), Vec::new()),
            Page::Tasks | Page::Records => {}
        }
        // Screens that show the timer (Tasks, History)
        match a {
            KeyAction::Toggle => return run(self, Cmd::Press(ClickKey::Start), Handled),
            KeyAction::Reset => return run(self, Cmd::Press(ClickKey::Reset), Handled),
            KeyAction::ModeFocus | KeyAction::ModeShort | KeyAction::ModeLong => {
                let m = match a {
                    KeyAction::ModeFocus => Mode::Focus,
                    KeyAction::ModeShort => Mode::ShortBreak,
                    _ => Mode::LongBreak,
                };
                if self.svc.snapshot().mode == m {
                    return (Handled, Vec::new());
                }
                return run(self, Cmd::SwitchMode(m), Handled);
            }
            KeyAction::LengthDown => return run(self, Cmd::AdjustLength(-1), Handled),
            KeyAction::LengthUp => return run(self, Cmd::AdjustLength(1), Handled),
            KeyAction::AreaPrev | KeyAction::AreaNext => {
                let now = self.area().unwrap_or(0);
                let to = if a == KeyAction::AreaPrev { now.saturating_sub(1) } else { (now + 1).min(2) };
                if to == now {
                    return (Handled, Vec::new());
                }
                return (Refocus, self.go_area(to));
            }
            _ => {}
        }
        if self.page == Page::Records {
            return self.record_key(a);
        }
        let cursor = self.cursor();
        // The cursor on a task row (the position of the "Show completed tasks" button is left out)
        let task = cursor.filter(|id| *id != DONE_TOGGLE);
        match a {
            KeyAction::CursorUp | KeyAction::CursorDown | KeyAction::CursorFirst | KeyAction::CursorLast => {
                let rows = self.cursor_rows();
                // End goes to the last task (even if the button is the very last position).
                let last = rows.iter().rposition(|(id, _)| *id != DONE_TOGGLE).unwrap_or(rows.len().saturating_sub(1));
                self.move_cursor(|cur, n| match (a, cur) {
                    (KeyAction::CursorFirst, _) => 0,
                    (KeyAction::CursorLast, _) => last,
                    (_, None) => 0,
                    (KeyAction::CursorDown, Some(i)) => (i + 1).min(n - 1),
                    (_, Some(i)) => i.saturating_sub(1),
                });
                (Refocus, Vec::new())
            }
            KeyAction::Select => match cursor {
                Some(DONE_TOGGLE) => run(self, Cmd::ShowDone(!self.show_done), Refocus),
                Some(id) => run(self, Cmd::ClickTask(id), Refocus),
                None => (Ignored, Vec::new()),
            },
            KeyAction::EditTask => match task {
                Some(id) => {
                    let ev = self.handle(Cmd::BeginEdit(id));
                    (if self.last_ok { FocusEdit } else { Handled }, ev)
                }
                None => (Ignored, Vec::new()),
            },
            KeyAction::DeleteTask => match task {
                Some(id) => {
                    let before = self.cursor_rows();
                    let ev = self.handle(Cmd::DeleteTask(id));
                    self.cursor_after_leave(id, &before);
                    (Refocus, ev)
                }
                None => (Ignored, Vec::new()),
            },
            KeyAction::ToggleDone => match task {
                Some(id) => {
                    let done = self.find_task(id).map(|t| t.done).unwrap_or(false);
                    let before = self.cursor_rows();
                    let ev = self.handle(Cmd::SetDone(id, !done));
                    if !self.show_done {
                        self.cursor_after_leave(id, &before);
                    }
                    (Refocus, ev)
                }
                None => (Ignored, Vec::new()),
            },
            KeyAction::MoveUp | KeyAction::MoveDown => match task {
                Some(id) => run(self, Cmd::MoveTask { id, up: a == KeyAction::MoveUp }, Refocus),
                None => (Ignored, Vec::new()),
            },
            _ => (Ignored, Vec::new()),
        }
    }

    /// Keys of the History screen: up/down move between the records, Enter chooses the task to assign, Delete deletes.
    fn record_key(&mut self, a: KeyAction) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let cursor = self.record_cursor();
        match a {
            KeyAction::CursorUp | KeyAction::CursorDown | KeyAction::CursorFirst | KeyAction::CursorLast => {
                let rows = self.record_rows();
                if rows.is_empty() {
                    self.record_cursor = None;
                    return (Handled, Vec::new());
                }
                let n = rows.len();
                let i = match (a, cursor.and_then(|id| rows.iter().position(|r| *r == id))) {
                    (KeyAction::CursorFirst, _) => 0,
                    (KeyAction::CursorLast, _) => n - 1,
                    (_, None) => 0,
                    (KeyAction::CursorDown, Some(i)) => (i + 1).min(n - 1),
                    (_, Some(i)) => i.saturating_sub(1),
                };
                self.record_cursor = Some(rows[i]);
                (Refocus, Vec::new())
            }
            KeyAction::Select => match cursor {
                Some(id) => (Refocus, self.handle(Cmd::AssignOpen(id))),
                None => (Ignored, Vec::new()),
            },
            KeyAction::DeleteTask => match cursor {
                Some(id) => (Refocus, self.handle(Cmd::DeleteRecord(id))),
                None => (Ignored, Vec::new()),
            },
            _ => (Ignored, Vec::new()),
        }
    }

    /// While the task picker list is open: up/down choose, Enter assigns, Esc closes. Other keys are not heard.
    fn assign_key(&mut self, a: KeyAction) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let Some(now) = self.assign.clone() else { return (Ignored, Vec::new()) };
        let last = self.assign_choices(now.record).len().saturating_sub(1);
        let to = match a {
            KeyAction::CursorDown => (now.pick + 1).min(last),
            KeyAction::CursorUp => now.pick.saturating_sub(1),
            KeyAction::CursorFirst => 0,
            KeyAction::CursorLast => last,
            KeyAction::Select => return (Refocus, self.handle(Cmd::AssignChoose(now.pick))),
            KeyAction::Escape => return (Refocus, self.handle(Cmd::AssignClose)),
            _ => return (Handled, Vec::new()),
        };
        self.assign = Some(Assign { pick: to, ..now });
        (Handled, Vec::new())
    }

    /// Keys of the Settings screen: up/down move between the rows, left/right (and −, +) change the value, Enter and Space turn a
    /// setting on or off or press a button. Timer keys (reset, mode) are not heard, so that the covered timer does not change unnoticed.
    fn setting_key(&mut self, a: KeyAction) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        match a {
            KeyAction::CursorUp | KeyAction::CursorDown | KeyAction::CursorFirst | KeyAction::CursorLast => {
                let rows = self.setting_rows();
                let n = rows.len();
                let i = match (a, rows.iter().position(|r| *r == self.setting().row)) {
                    (KeyAction::CursorFirst, _) => 0,
                    (KeyAction::CursorLast, _) => n - 1,
                    (_, None) => 0,
                    (KeyAction::CursorDown, Some(i)) => (i + 1).min(n - 1),
                    (_, Some(i)) => i.saturating_sub(1),
                };
                if self.setting.row != rows[i] {
                    self.setting.row = rows[i];
                    self.setting.button = 0;
                }
                (Refocus, Vec::new())
            }
            KeyAction::AreaPrev | KeyAction::LengthDown => self.setting_adjust(-1),
            KeyAction::AreaNext | KeyAction::LengthUp => self.setting_adjust(1),
            KeyAction::Select | KeyAction::Toggle => self.setting_activate(),
            _ => (Ignored, Vec::new()),
        }
    }

    /// Decreases (-1) or increases (+1) the value of the cursor row by one step. An on/off row is turned off or on; in a row with
    /// several buttons the selection moves between the buttons.
    fn setting_adjust(&mut self, d: i64) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let now = self.setting();
        self.setting = now;
        let on = d > 0;
        let step = |i: usize, n: usize| (i as i64 + d).clamp(0, n as i64 - 1) as usize;
        let cmd = match now.row {
            SettingRow::FocusLen => Cmd::SettingLength { mode: Mode::Focus, delta_min: d },
            SettingRow::ShortLen => Cmd::SettingLength { mode: Mode::ShortBreak, delta_min: d },
            SettingRow::LongLen => Cmd::SettingLength { mode: Mode::LongBreak, delta_min: d },
            SettingRow::Interval => Cmd::SettingInterval(d),
            SettingRow::AutoBreaks => Cmd::SettingAutoBreaks(on),
            SettingRow::AutoFocus => Cmd::SettingAutoFocus(on),
            SettingRow::Theme => {
                let all = [ThemePref::System, ThemePref::Light, ThemePref::Dark];
                let i = all.iter().position(|t| *t == self.prefs.theme).unwrap_or(0);
                Cmd::SetTheme(all[step(i, all.len())])
            }
            SettingRow::Lang => Cmd::LangBy(d as i32),
            SettingRow::Vim => Cmd::SetVim(on),
            SettingRow::CloseQuits => Cmd::SetCloseAction(if on { CloseAction::Quit } else { CloseAction::Tray }),
            SettingRow::Float if self.float_visible() == on => return (Handled, Vec::new()),
            SettingRow::Float => Cmd::ToggleFloat,
            SettingRow::FloatAuto => Cmd::SetFloatAuto(on),
            SettingRow::Autostart => Cmd::SetAutostart(on),
            SettingRow::Discord => Cmd::SetDiscord(on),
            SettingRow::Dnd => Cmd::SetDnd(on),
            SettingRow::Hotkey => Cmd::SetHotkeyOn(on),
            SettingRow::SoundOn => Cmd::SetSoundOn(on),
            SettingRow::Volume => Cmd::Volume(d),
            SettingRow::FocusVoice => Cmd::VoiceBy { cue: SoundCue::FocusDone, delta: d as i32 },
            SettingRow::BreakVoice => Cmd::VoiceBy { cue: SoundCue::BreakDone, delta: d as i32 },
            SettingRow::Click => Cmd::SetClickOn(on),
            SettingRow::UpdateCheck => Cmd::SetUpdateCheck(on),
            SettingRow::ColorTarget => {
                let i = Target::ALL.iter().position(|t| *t == now.color_target).unwrap_or(0);
                Cmd::ColorTarget(Target::ALL[step(i, Target::ALL.len())])
            }
            SettingRow::ColorPreset => {
                self.setting.preset = step(now.preset.min(crate::colors::PRESETS.len() - 1), crate::colors::PRESETS.len());
                return (Handled, Vec::new());
            }
            SettingRow::UpdateFound | SettingRow::ColorValue => {
                self.setting.button = step(now.button, now.row.buttons());
                return (Handled, Vec::new());
            }
            SettingRow::HotkeyKeys | SettingRow::ColorReset | SettingRow::UpdateNow | SettingRow::About => return (Handled, Vec::new()),
        };
        (Handled, self.handle(cmd))
    }

    /// Presses the cursor row: turn on or off, play, use the swatch color, button.
    fn setting_activate(&mut self) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let now = self.setting();
        self.setting = now;
        let s = self.svc.settings().clone();
        let cmd = match now.row {
            SettingRow::AutoBreaks => Cmd::SettingAutoBreaks(!s.auto_start_breaks),
            SettingRow::AutoFocus => Cmd::SettingAutoFocus(!s.auto_start_focus),
            SettingRow::Vim => Cmd::SetVim(!self.prefs.vim),
            SettingRow::CloseQuits => Cmd::SetCloseAction(if self.prefs.close == CloseAction::Quit { CloseAction::Tray } else { CloseAction::Quit }),
            SettingRow::Float => Cmd::ToggleFloat,
            SettingRow::FloatAuto => Cmd::SetFloatAuto(!self.prefs.float_auto),
            SettingRow::Autostart => Cmd::SetAutostart(!self.autostart.as_ref().is_some_and(|a| a.is_enabled())),
            SettingRow::Discord => Cmd::SetDiscord(!self.prefs.discord_on),
            SettingRow::Dnd => Cmd::SetDnd(!self.prefs.dnd_on),
            SettingRow::Hotkey => Cmd::SetHotkeyOn(!self.prefs.hotkey_on),
            SettingRow::HotkeyKeys => Cmd::ChooseHotkey(true),
            SettingRow::SoundOn => Cmd::SetSoundOn(!self.prefs.sound_on),
            SettingRow::Click => Cmd::SetClickOn(!self.prefs.click_on),
            SettingRow::UpdateCheck => Cmd::SetUpdateCheck(!self.prefs.update_on),
            SettingRow::FocusVoice => Cmd::PreviewSound(SoundCue::FocusDone),
            SettingRow::BreakVoice => Cmd::PreviewSound(SoundCue::BreakDone),
            SettingRow::ColorPreset => match crate::colors::PRESETS.get(now.preset) {
                Some((_, c)) => Cmd::SetColor { target: now.color_target, color: Some(*c) },
                None => return (Handled, Vec::new()),
            },
            SettingRow::ColorValue if now.button == 0 => return (FocusColor, Vec::new()),
            SettingRow::ColorValue => Cmd::SetColor { target: now.color_target, color: None },
            SettingRow::ColorReset => Cmd::ResetColors,
            SettingRow::UpdateFound if now.button == 0 => return (OpenRelease, Vec::new()),
            SettingRow::UpdateFound => Cmd::SkipUpdate,
            SettingRow::UpdateNow => Cmd::CheckUpdate,
            SettingRow::About => return (Refocus, self.handle(Cmd::Page(Page::About))),
            // Number and list rows are changed with left/right
            SettingRow::FocusLen
            | SettingRow::ShortLen
            | SettingRow::LongLen
            | SettingRow::Interval
            | SettingRow::Theme
            | SettingRow::Lang
            | SettingRow::Volume
            | SettingRow::ColorTarget => return (Handled, Vec::new()),
        };
        let events = self.handle(cmd);
        // If the pressed row is gone (skip this version), keyboard focus also moves to the row the cursor went to.
        (if self.setting().row == now.row { Handled } else { Refocus }, events)
    }

    fn update_settings(&mut self, s: Settings, events: &mut Vec<Event>) -> Result<(), String> {
        if &s == self.svc.settings() {
            return Ok(());
        }
        self.dispatch(Action::UpdateSettings(s), events)
    }

    /// Makes the pending undo final (right before something else is deleted, and when the period is over).
    fn finalize_undo(&mut self) {
        if self.undo.take().is_some() {
            self.purge_deleted();
        }
    }

    fn set_undo(&mut self, kind: UndoKind) {
        let now = self.svc.now();
        self.undo = Some(UndoSlot { kind, expires_mono: now.mono_ms + UNDO_MS });
    }

    /// Really deletes what is marked as deleted. Called only when no undo is pending (so it deletes everything).
    /// When a task is deleted, its records stay as unassigned (docs/behavior.md).
    fn purge_deleted(&mut self) {
        debug_assert!(self.undo.is_none());
        let store = self.svc.store_mut();
        let _ = store.purge_deleted_tasks(i64::MAX);
        let _ = store.purge_deleted_records(i64::MAX);
    }

    fn find_task(&self, id: i64) -> Option<Task> {
        self.svc.store().list_tasks(true).ok()?.into_iter().find(|t| t.id == id)
    }

    fn absorb(&mut self, events: &[Event]) {
        for e in events {
            match e {
                Event::Completed { .. } => {
                    self.completed_unseen = true;
                    // If the focus session that was waiting for confirmation ended, the prompt is withdrawn.
                    if let Some(p) = &self.confirm {
                        if self.svc.snapshot().session_id != p.session_id {
                            self.confirm = None;
                        }
                    }
                }
                Event::SleepDetected { .. } => self.notify(Notice::SleepDetected),
                Event::StoreError(m) => self.notify(Notice::StoreError(m.clone())),
                Event::Sound(cue) => {
                    // One sound per completion. With several completions in one pass (completions that piled up before a wake-up),
                    // only the last one.
                    if self.prefs.sound_on && self.prefs.volume > 0 {
                        self.sound = Some(SoundRequest { voice: self.prefs.voice(*cue), cue: *cue, volume: self.prefs.volume });
                    }
                }
                Event::CycleReset(_) => {}
            }
        }
        // If the session changed and there is nothing left to ask, the prompt is withdrawn.
        if let Some(p) = &self.confirm {
            if !self.svc.needs_confirmation(&p.action) {
                self.confirm = None;
            }
        }
    }

    /// Reports that the records from before the app was renamed were carried over.
    pub fn imported(&mut self, from: PathBuf) {
        self.notify(Notice::Imported(from));
    }

    pub fn push_notice(&mut self, msg: String) {
        self.notify(Notice::Other(msg));
    }

    fn notify(&mut self, n: Notice) {
        if !self.notices.contains(&n) {
            self.notices.push(n);
        }
    }

    /// What to show on Discord. None when the setting is off or the timer is ready. Does not read the database file.
    pub fn activity(&mut self) -> Option<Activity> {
        if !self.prefs.discord_on {
            return None;
        }
        let snap = self.svc.snapshot();
        let wall = self.svc.now().wall_ms;
        presence::activity(&snap, wall)
    }

    pub fn timer_view(&mut self) -> TimerView {
        let snap = self.svc.snapshot();
        TimerView {
            status: snap.status,
            time: text::clock(snap.remaining_ms),
            title: text::window_title(snap.mode, snap.status, snap.remaining_ms),
            tray_tip: text::tray_tip(snap.mode, snap.status, snap.remaining_ms, snap.last_completed),
            tray_status: text::tray_status(snap.mode, snap.status, snap.remaining_ms),
        }
    }

    pub fn has_close_hint(&self) -> bool {
        self.notices.first() == Some(&Notice::CloseHint)
    }

    /// What to draw on screen now.
    pub fn view(&mut self) -> View {
        let snap = self.svc.snapshot();
        let settings = self.svc.settings().clone();
        let all = self.svc.store().list_tasks(true).unwrap_or_default();
        let open: Vec<&Task> = all.iter().filter(|t| !t.done).collect();
        let n_open = open.len();
        let cursor = self.cursor();
        let row = |t: &Task, i: usize| TaskRow {
            id: t.id,
            title: t.title.clone(),
            done: t.done,
            selected: snap.selected_task == Some(t.id),
            estimate: t.estimate,
            count: t.focus_count,
            progress: text::task_progress(t.focus_count, t.estimate),
            time: if t.focus_ms > 0 { text::duration(t.focus_ms) } else { String::new() },
            can_up: !t.done && i > 0,
            can_down: !t.done && i + 1 < n_open,
            cursor: cursor == Some(t.id),
        };
        let tasks: Vec<TaskRow> = open.iter().enumerate().map(|(i, t)| row(t, i)).collect();
        let done_tasks: Vec<TaskRow> = all.iter().filter(|t| t.done).map(|t| row(t, 0)).collect();
        let selected_title = snap.selected_task.and_then(|id| all.iter().find(|t| t.id == id)).map(|t| t.title.as_str());

        let unassigned = self.svc.store().list_records(true, RECORD_LIMIT).unwrap_or_default();
        let unassigned_count = unassigned.len();
        let records = if self.page == Page::Records {
            let rows: Vec<RecordRow> =
                if self.unassigned_only { unassigned } else { self.svc.store().list_records(false, RECORD_LIMIT).unwrap_or_default() };
            let today = (self.to_local)(self.svc.now().wall_ms);
            rows.iter()
                .map(|r| RecordView {
                    id: r.id,
                    when: text::record_when((self.to_local)(r.completed_at_utc), today),
                    length: text::duration(r.duration_ms),
                    task_id: r.task_id,
                    task_title: r
                        .task_id
                        .and_then(|id| all.iter().find(|t| t.id == id))
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| text::unassigned().to_string()),
                    cursor: self.record_cursor == Some(r.id),
                })
                .collect()
        } else {
            Vec::new()
        };
        // Tasks that can be assigned: not completed first, completed ones after them (so that past work can be assigned afterwards).
        let mut choices: Vec<Choice> = open.iter().map(|t| Choice { task_id: t.id, title: t.title.clone() }).collect();
        choices.extend(all.iter().filter(|t| t.done).map(|t| Choice { task_id: t.id, title: text::done_choice(&t.title) }));

        // If the record being assigned left the list (deleted elsewhere, for example), the picker is withdrawn too.
        if self.assign.as_ref().is_some_and(|a| !records.iter().any(|r| r.id == a.record)) {
            self.assign = None;
        }
        let assign = self.assign.as_ref().and_then(|a| {
            let r = records.iter().find(|r| r.id == a.record)?;
            let rows = self
                .assign_choices(a.record)
                .iter()
                .enumerate()
                .map(|(i, c)| AssignRow {
                    title: match c {
                        Some(id) => choices.iter().find(|x| x.task_id == *id).map(|x| x.title.clone()).unwrap_or_default(),
                        None => text::unassign().to_string(),
                    },
                    picked: i == a.pick,
                    unassign: c.is_none(),
                })
                .collect();
            Some(AssignView { record: a.record, title: format!("{} · {}", r.when, r.length), rows })
        });

        let editing = self.edit.as_ref().and_then(|e| all.iter().find(|t| t.id == e.id).map(|t| (e.id, t.title.clone(), e.estimate)));
        let default_len = settings.length(snap.mode);
        View {
            mode: snap.mode,
            status: snap.status,
            remaining_ms: snap.remaining_ms,
            time: text::clock(snap.remaining_ms),
            status_line: text::status_line(snap.mode, snap.status, snap.last_completed),
            primary: text::primary_button(snap.status).into(),
            can_adjust_length: snap.status == Status::Ready,
            length_note: match snap.next_focus_ms {
                _ if snap.status == Status::Ready && snap.target_ms != default_len => text::length_note(snap.target_ms, default_len),
                Some(ms) => text::next_focus_note(ms, settings.focus_ms),
                None => String::new(),
            },
            cycle: text::cycle(snap.cycle_count, snap.long_break_interval),
            next_break: text::next_break(snap.cycle_count, snap.long_break_interval, snap.mode),
            session_target: text::session_target(snap.mode, selected_title),
            tasks,
            done_tasks,
            show_done: self.show_done,
            editing,
            page: self.page,
            records,
            unassigned_only: self.unassigned_only,
            unassigned_count,
            choices,
            assign,
            done_toggle_cursor: cursor == Some(DONE_TOGGLE),
            setting: (self.page == Page::Settings).then(|| self.setting()),
            confirm: self.confirm.as_ref().map(|_| text::confirm_discard_focus().to_string()),
            confirm_discard: self.confirm.as_ref().is_some_and(|c| c.discard),
            undo: self.undo.as_ref().map(|u| match &u.kind {
                UndoKind::Task { title, .. } => text::undo_task(title),
                UndoKind::Record { .. } => text::undo_record().into(),
            }),
            notice: self.notices.first().map(Notice::text),
            restore_offer: match (&self.restore_offer, self.notices.first()) {
                (Some(p), Some(Notice::Quarantined(_))) => backup_date(p).map(|d| text::restore_button(&d)),
                _ => None,
            },
            settings,
            title: text::window_title(snap.mode, snap.status, snap.remaining_ms),
            tray_tip: text::tray_tip(snap.mode, snap.status, snap.remaining_ms, snap.last_completed),
            tray_status: text::tray_status(snap.mode, snap.status, snap.remaining_ms),
            prefs: self.prefs.clone(),
            help: self.help.then(|| keymap::help_rows(self.prefs.hotkey_on.then_some(self.prefs.hotkey))),
            palette: self.palette.as_ref().map(|p| PaletteView {
                input: p.input.clone(),
                rows: command::suggestions(&p.input)
                    .iter()
                    .enumerate()
                    .map(|(i, s)| PaletteRow { usage: s.usage(), help: s.help.get().into(), picked: p.pick == Some(i) })
                    .collect(),
                error: p.error.clone(),
            }),
            float_visible: self.float_visible(),
            autostart: self.autostart.as_ref().filter(|_| self.page == Page::Settings).map(|a| a.is_enabled()),
            dnd_failed: self.prefs.dnd_on && self.dnd_failed,
            hotkey_failed: self.prefs.hotkey_on && self.hotkey_failed,
            hotkey_choosing: self.hotkey_choosing,
            // A paused focus session has not ended either.
            update: self.updates.view(self.prefs.update_on, snap.mode == Mode::Focus && snap.status != Status::Ready),
        }
    }
}

/// `takt-YYYY-MM-DD.db` → the date.
fn backup_date(p: &Path) -> Option<String> {
    let name = p.file_name()?.to_str()?;
    let d = name.strip_prefix("takt-")?.strip_suffix(".db")?;
    let ok = d.len() == 10 && d.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    ok.then(|| d.to_string())
}

fn path_with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn remove_db_files(p: &Path) {
    for side in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(path_with_suffix(p, side));
    }
    // If the check copy was quarantined as damaged, that is deleted too.
    if let (Some(dir), Some(stem)) = (p.parent(), p.file_stem().and_then(|s| s.to_str())) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with(&format!("{}.corrupt-", stem)) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

fn service_msg(e: ServiceError) -> String {
    e.to_string()
}

/// What was learned on opening → notices.
pub fn open_notices(info: &OpenInfo) -> Vec<Notice> {
    let mut v = Vec::new();
    if let Some(q) = &info.report.quarantined {
        v.push(Notice::Quarantined(q.clone()));
    }
    if info.recovered_from_running {
        v.push(Notice::Recovered);
    }
    if let Some(e) = &info.backup_error {
        v.push(Notice::BackupError(e.clone()));
    }
    v
}
