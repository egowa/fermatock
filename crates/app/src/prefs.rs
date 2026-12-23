//! Interface settings: floating timer, custom colors, theme, language, Vim keys, close behavior, notification sound, button click sound.
//! They are stored as text in the settings table of the database file (no schema change).
//! Unlike the timer settings (`takt_core::Settings`) they do not affect the timer rules, so the controller reads and writes them directly.

use crate::colors::{CustomColors, Rgb, Target};
use takt_core::{Lang, SoundCue};
use takt_platform::hotkey::Combo;
use takt_platform::sound::Voice;
use takt_store::Store;
pub use takt_store::K_VIM;

pub const K_THEME: &str = "ui.theme";
/// Interface language: `system` (default) or a language id (`ko`, `en`).
pub const K_LANG: &str = "ui.lang";
pub const K_CLOSE: &str = "ui.close";
pub const K_SOUND_ON: &str = "sound.on";
pub const K_VOLUME: &str = "sound.volume";
pub const K_FOCUS_VOICE: &str = "sound.focus";
pub const K_BREAK_VOICE: &str = "sound.break";
/// Click sound of the start and reset buttons. 1/0, default 1.
pub const K_CLICK: &str = "sound.click";
/// The floating timer is turned on. 1/0, default 0.
pub const K_FLOAT: &str = "float.on";
/// Show the floating timer when the window is minimized or closed. 1/0, default 0 (an optional behavior; see D-23 in docs/decisions.md).
pub const K_FLOAT_AUTO: &str = "float.auto";
/// Show the timer status on Discord. 1/0, default 0 (other people can see it, so it is on only when the user turns it on).
pub const K_DISCORD: &str = "discord.on";
/// Turn on Windows' Do not disturb while a focus session runs. 1/0, default 0 (it changes something outside the app, D-29).
pub const K_DND: &str = "focus.dnd";
/// The key that starts and pauses from any program: whether it is on (1/0, default 0), and the combination ([`Combo`]).
pub const K_HOTKEY: &str = "hotkey.on";
pub const K_HOTKEY_KEYS: &str = "hotkey.keys";
/// Check for a new version once a day. 1/0, default 1. When 0, the app never connects to the network.
pub const K_UPDATE: &str = "update.on";
/// Custom colors: `#rrggbb`, or an empty string for the default color. The order is [`Target::ALL`].
pub const K_COLORS: [&str; 4] = ["color.focus", "color.short_break", "color.long_break", "color.accent"];

/// Default sounds (see D-18 in docs/decisions.md).
pub const DEFAULT_FOCUS_VOICE: Voice = Voice::Soft;
pub const DEFAULT_BREAK_VOICE: Voice = Voice::Soft;
pub const DEFAULT_VOLUME: u32 = 70;
/// How much the volume changes in one step (%).
pub const VOLUME_STEP: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePref {
    /// Follows the Windows app mode (default).
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub fn id(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }
    pub fn from_id(s: &str) -> Option<ThemePref> {
        [ThemePref::System, ThemePref::Light, ThemePref::Dark].into_iter().find(|t| t.id() == s)
    }
    /// Whether to actually draw in dark. `system_dark` is the Windows app mode.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemePref::System => system_dark,
            ThemePref::Light => false,
            ThemePref::Dark => true,
        }
    }
}

/// What closing the window (X, Alt+F4) does (P-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CloseAction {
    /// Hide to the tray (default).
    #[default]
    Tray,
    /// Quit (a running session is saved as paused, as with any explicit quit).
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub theme: ThemePref,
    /// Interface language. `None` follows the system language (default).
    pub lang: Option<Lang>,
    /// Vim keys (D-05: off by default).
    pub vim: bool,
    pub close: CloseAction,
    pub sound_on: bool,
    /// 0~100.
    pub volume: u32,
    pub focus_voice: Voice,
    pub break_voice: Voice,
    /// Click sound of the start and reset buttons (on by default). Separate from the notification sound switch; the volume is shared.
    pub click_on: bool,
    pub float_on: bool,
    pub float_auto: bool,
    pub discord_on: bool,
    pub dnd_on: bool,
    pub hotkey_on: bool,
    pub hotkey: Combo,
    pub update_on: bool,
    pub colors: CustomColors,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            theme: ThemePref::System,
            lang: None,
            vim: false,
            close: CloseAction::Tray,
            sound_on: true,
            volume: DEFAULT_VOLUME,
            focus_voice: DEFAULT_FOCUS_VOICE,
            break_voice: DEFAULT_BREAK_VOICE,
            click_on: true,
            float_on: false,
            float_auto: false,
            discord_on: false,
            dnd_on: false,
            hotkey_on: false,
            hotkey: Combo::default(),
            update_on: true,
            colors: CustomColors::default(),
        }
    }
}

impl Prefs {
    /// Reads from the database file. A missing or unknown value becomes the default.
    pub fn load(store: &Store) -> Prefs {
        let d = Prefs::default();
        let get = |k: &str| store.get_setting(k).ok().flatten();
        let flag = |k: &str, def: bool| match get(k).as_deref() {
            Some("1") => true,
            Some("0") => false,
            _ => def,
        };
        let mut colors = CustomColors::default();
        for (t, k) in Target::ALL.into_iter().zip(K_COLORS) {
            colors.set(t, get(k).and_then(|v| Rgb::parse(&v)));
        }
        Prefs {
            theme: get(K_THEME).and_then(|v| ThemePref::from_id(&v)).unwrap_or(d.theme),
            lang: get(K_LANG).and_then(|v| Lang::from_id(&v)),
            // A new database file has 0 written from the start (takt_store). A file without the value was created when the default
            // was on, so it stays on as the user had it.
            vim: flag(K_VIM, true),
            close: match get(K_CLOSE).as_deref() {
                Some("quit") => CloseAction::Quit,
                Some("tray") => CloseAction::Tray,
                _ => d.close,
            },
            sound_on: flag(K_SOUND_ON, d.sound_on),
            volume: get(K_VOLUME).and_then(|v| v.parse::<u32>().ok()).map(|v| v.min(100)).unwrap_or(d.volume),
            focus_voice: get(K_FOCUS_VOICE).and_then(|v| Voice::from_id(&v)).unwrap_or(d.focus_voice),
            break_voice: get(K_BREAK_VOICE).and_then(|v| Voice::from_id(&v)).unwrap_or(d.break_voice),
            click_on: flag(K_CLICK, d.click_on),
            float_on: flag(K_FLOAT, d.float_on),
            float_auto: flag(K_FLOAT_AUTO, d.float_auto),
            discord_on: flag(K_DISCORD, d.discord_on),
            dnd_on: flag(K_DND, d.dnd_on),
            hotkey_on: flag(K_HOTKEY, d.hotkey_on),
            hotkey: get(K_HOTKEY_KEYS).and_then(|v| Combo::parse(&v)).unwrap_or(d.hotkey),
            update_on: flag(K_UPDATE, d.update_on),
            colors,
        }
    }

    /// Saves everything (it does not pick out only what changed: the data is small and saving is rare).
    pub fn save(&self, store: &Store) -> Result<(), String> {
        let b = |v: bool| if v { "1" } else { "0" };
        let pairs = [
            (K_THEME, self.theme.id().to_string()),
            (K_LANG, self.lang.map(Lang::id).unwrap_or("system").to_string()),
            (K_VIM, b(self.vim).to_string()),
            (
                K_CLOSE,
                match self.close {
                    CloseAction::Tray => "tray",
                    CloseAction::Quit => "quit",
                }
                .to_string(),
            ),
            (K_SOUND_ON, b(self.sound_on).to_string()),
            (K_VOLUME, self.volume.to_string()),
            (K_FOCUS_VOICE, self.focus_voice.id().to_string()),
            (K_BREAK_VOICE, self.break_voice.id().to_string()),
            (K_CLICK, b(self.click_on).to_string()),
            (K_FLOAT, b(self.float_on).to_string()),
            (K_FLOAT_AUTO, b(self.float_auto).to_string()),
            (K_DISCORD, b(self.discord_on).to_string()),
            (K_DND, b(self.dnd_on).to_string()),
            (K_HOTKEY, b(self.hotkey_on).to_string()),
            (K_HOTKEY_KEYS, self.hotkey.to_string()),
            (K_UPDATE, b(self.update_on).to_string()),
        ];
        let colors = Target::ALL.into_iter().zip(K_COLORS).map(|(t, k)| (k, self.colors.get(t).map(Rgb::hex).unwrap_or_default()));
        for (k, v) in pairs.into_iter().chain(colors) {
            store.set_setting(k, &v).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn voice(&self, cue: SoundCue) -> Voice {
        match cue {
            SoundCue::FocusDone => self.focus_voice,
            SoundCue::BreakDone => self.break_voice,
        }
    }
}
