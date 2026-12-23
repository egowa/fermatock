//! 화면 설정(5단계, 6단계): 플로팅 타이머, 사용자 정의 색, 테마, 언어, Vim 키, 닫기 동작, 알림음, 단추 클릭음. 저장 파일의 settings 표에 글자로 둔다(스키마 변경 없음).
//! 타이머 설정(`takt_core::Settings`)과 달리 타이머 규칙에 영향이 없어 controller가 직접 읽고 쓴다.

use crate::colors::{CustomColors, Rgb, Target};
use takt_core::{Lang, SoundCue};
use takt_platform::sound::Voice;
use takt_store::Store;
pub use takt_store::K_VIM;

pub const K_THEME: &str = "ui.theme";
/// 화면 언어: `system`(기본) 또는 언어 이름(`ko`, `en`).
pub const K_LANG: &str = "ui.lang";
pub const K_CLOSE: &str = "ui.close";
pub const K_SOUND_ON: &str = "sound.on";
pub const K_VOLUME: &str = "sound.volume";
pub const K_FOCUS_VOICE: &str = "sound.focus";
pub const K_BREAK_VOICE: &str = "sound.break";
/// 시작·초기화 단추 클릭음. 1/0, 기본 1.
pub const K_CLICK: &str = "sound.click";
/// 플로팅 타이머를 켜 둠(6-1). 1/0, 기본 0.
pub const K_FLOAT: &str = "float.on";
/// 최소화하거나 닫으면 플로팅 타이머를 띄움(6-1). 1/0, 기본 0(PRD FR-U03 "선택적으로", decisions.md D-23).
pub const K_FLOAT_AUTO: &str = "float.auto";
/// Discord에 타이머 상태 보이기. 1/0, 기본 0(다른 사람에게 보이는 것이라 직접 켤 때만).
pub const K_DISCORD: &str = "discord.on";
/// 하루에 한 번 새 버전 확인. 1/0, 기본 1. 0이면 네트워크에 전혀 접속하지 않는다.
pub const K_UPDATE: &str = "update.on";
/// 사용자 정의 색(6-3): `#rrggbb`, 기본색이면 빈 글자. 순서는 [`Target::ALL`].
pub const K_COLORS: [&str; 4] = ["color.focus", "color.short_break", "color.long_break", "color.accent"];

/// 기본 음색(decisions.md D-18).
pub const DEFAULT_FOCUS_VOICE: Voice = Voice::Soft;
pub const DEFAULT_BREAK_VOICE: Voice = Voice::Soft;
pub const DEFAULT_VOLUME: u32 = 70;
/// 음량을 한 번에 바꾸는 폭(%).
pub const VOLUME_STEP: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePref {
    /// Windows 앱 모드를 따른다(기본).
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
    /// 실제로 다크로 그릴지. `system_dark`는 Windows 앱 모드.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemePref::System => system_dark,
            ThemePref::Light => false,
            ThemePref::Dark => true,
        }
    }
}

/// 창 닫기(X, Alt+F4)를 어떻게 할지(P-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CloseAction {
    /// 트레이로 숨김(기본).
    #[default]
    Tray,
    /// 끝냄(진행 중이면 일시정지로 저장, AC-10과 같음).
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub theme: ThemePref,
    /// 화면 언어. `None`이면 시스템 언어를 따른다(기본).
    pub lang: Option<Lang>,
    /// Vim 키(D-05: 기본 꺼짐).
    pub vim: bool,
    pub close: CloseAction,
    pub sound_on: bool,
    /// 0~100.
    pub volume: u32,
    pub focus_voice: Voice,
    pub break_voice: Voice,
    /// 시작·초기화 단추 클릭음(기본 켜짐). 알림음 켜기와 따로, 음량은 같이 쓴다.
    pub click_on: bool,
    pub float_on: bool,
    pub float_auto: bool,
    pub discord_on: bool,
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
            update_on: true,
            colors: CustomColors::default(),
        }
    }
}

impl Prefs {
    /// 저장 파일에서 읽는다. 없거나 알 수 없는 값은 기본값.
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
            // 새 저장 파일에는 처음부터 0이 적혀 있다(takt_store). 값이 없는 파일은 기본이 켜짐이던 때 만든 것이라
            // 쓰던 대로 켜 둔다.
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
            update_on: flag(K_UPDATE, d.update_on),
            colors,
        }
    }

    /// 전부 저장한다(바뀐 것만 골라 쓰지 않는다: 작고 드물다).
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
