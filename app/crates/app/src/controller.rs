//! 화면 동작 로직(4-2~4-4, 5단계). Slint와 무관하다: 화면은 [`Cmd`]를 보내고 [`View`]를 그리기만 한다.
//!
//! - 타이머 규칙은 takt-service(core)가 정한다. 여기서는 화면에만 있는 상태를 다룬다:
//!   확인 질문(P-03), 실행 취소 한 칸, 완료 항목 접기, 기록 화면 필터, 안내 문구, 첫 닫기 안내,
//!   키보드 커서(01 문서 3.2절), 키 도움말, 화면 설정(테마·Vim·닫기·알림음·색), 울릴 소리,
//!   플로팅 타이머를 보일지(6-1), 명령어 팔레트(6-2), 기록 화면의 커서와 할 일 고르기, 설정 화면의 커서,
//!   확인 질문에서 고른 단추(docs/15-keyboard-only.md).
//! - 키는 [`crate::keymap`]이 동작으로 바꾸고, [`Controller::key`]가 그 동작을 마우스와 같은 [`Cmd`]로 보낸다(NFR-03).
//! - 화면을 Tauri로 바꾸더라도 이 모듈은 그대로 쓴다(D-11의 조건).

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
use takt_platform::sound::{ClickKey, Voice};
use takt_service::{Clock, Event, OpenInfo, Service, ServiceError};
use takt_store::{RecordRow, StoreError, Task};

/// 실행 취소를 받는 시간(01 문서 1.5절 "몇 초간").
pub const UNDO_MS: i64 = 10_000;
/// 기록 화면에 한 번에 보여 주는 줄 수.
pub const RECORD_LIMIT: usize = 300;
/// 설정 키(settings 표, 스키마 변경 없음).
pub const K_CLOSE_HINT_SHOWN: &str = "ui.close_hint_shown";
/// 플로팅 창의 마지막 자리([`FloatPlace::to_setting`]).
pub const K_FLOAT_PLACE: &str = "float.place";

/// 화면이 보내는 동작. 마우스·키·트레이가 모두 이것 하나로 바뀐다(NFR-03).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    // 타이머(4-2)
    Toggle,
    Reset,
    /// 화면의 시작·초기화 단추를 누름(마우스, 또는 그 단추의 키 Space·Ctrl+R·r): Toggle·Reset과 같고 클릭음이 난다.
    /// 트레이 메뉴는 `Toggle`을 쓴다(단추를 누른 것이 아니라 소리 없음).
    Press(ClickKey),
    SwitchMode(Mode),
    /// D-06: 이번 세션 길이를 분 단위로 더하고 뺀다(Ready에서만).
    AdjustLength(i64),
    /// 이번 세션 길이를 기본값으로.
    DefaultLength,
    ResetCycle,
    ConfirmYes,
    ConfirmNo,
    // 할 일(4-3)
    AddTask(String),
    /// 수정 시작·끝. 끝은 `SaveEdit` 또는 `CancelEdit`.
    BeginEdit(i64),
    SaveEdit { title: String },
    CancelEdit,
    /// 수정 중 예상 세션 수 조정(+1/-1). 0이면 "예상 없음".
    EditEstimate(i64),
    SetDone(i64, bool),
    DeleteTask(i64),
    MoveTask { id: i64, up: bool },
    /// 할 일 줄을 누름: 이번 세션 대상으로 선택하거나, 이미 선택돼 있으면 해제.
    ClickTask(i64),
    ShowDone(bool),
    Undo,
    // 기록(4-4)
    Page(Page),
    RecordFilter { unassigned_only: bool },
    AssignRecord { record: i64, task: Option<i64> },
    DeleteRecord(i64),
    /// 기록 하나를 붙일 할 일을 고르는 목록 열기(마우스의 "할당" 단추, 키의 Enter).
    AssignOpen(i64),
    /// 열린 목록의 한 줄을 골라 붙인다(마우스).
    AssignChoose(usize),
    AssignClose,
    /// 키보드 커서를 기록 하나에 둔다.
    SetRecordCursor(i64),
    // 설정(AC-02, AC-08에 필요한 최소)
    SettingLength { mode: Mode, delta_min: i64 },
    SettingInterval(i64),
    SettingAutoBreaks(bool),
    SettingAutoFocus(bool),
    // 그 밖
    DismissNotice,
    /// 창 닫기(X). 첫 번째는 안내만 보이고 창을 둔다.
    CloseRequested,
    /// 손상 파일을 격리한 뒤 최근 백업에서 되살리기(누를 때만).
    RestoreBackup,
    // 5단계: 키보드 커서, 키 도움말, 화면 설정
    /// 키보드 커서를 할 일 하나에 둔다(마우스로 줄을 누를 때도).
    SetCursor(i64),
    Help(bool),
    /// 입력 칸에서 Esc. Vim이면 확정하고 나가고(빈 칸이면 취소), 아니면 수정을 취소한다(01 문서 3.4절).
    EscapeInput { editing: bool, text: String },
    SetTheme(ThemePref),
    /// 화면 언어. `None`이면 시스템 언어를 따른다.
    SetLang(Option<Lang>),
    /// 언어 고르기를 한 칸씩: 시스템 → 가진 언어들 → 다시 시스템.
    LangBy(i32),
    SetVim(bool),
    SetCloseAction(CloseAction),
    SetSoundOn(bool),
    /// 음량을 한 칸(10%) 올리거나 내린다.
    Volume(i64),
    SetVoice { cue: SoundCue, voice: Voice },
    /// 음색을 한 칸씩(끝에서 처음으로 돈다).
    VoiceBy { cue: SoundCue, delta: i32 },
    /// 미리 듣기: 고른 음색을 지금 음량으로 한 번(소리를 꺼 두었어도).
    PreviewSound(SoundCue),
    /// 시작·초기화 단추 클릭음 켜고 끄기(기본 켜짐).
    SetClickOn(bool),
    // 6단계
    /// 플로팅 타이머 켜고 끄기(메인 화면·트레이·키).
    ToggleFloat,
    /// 최소화하거나 닫으면 플로팅 타이머를 띄울지.
    SetFloatAuto(bool),
    /// 명령어 팔레트 열고 닫기.
    Palette(bool),
    /// 팔레트에 적은 글자가 바뀜.
    PaletteEdit(String),
    /// 팔레트 목록에서 위아래로.
    PaletteMove(i64),
    /// 팔레트 목록의 한 줄(Tab, 마우스)을 입력 칸에 채운다. 뒤에 적을 것이 없는 명령을 누르면 바로 실행한다.
    PalettePick { index: Option<usize>, run: bool },
    /// 팔레트에서 Enter.
    PaletteRun(String),
    /// 사용자 정의 색. `None`이면 그 색만 기본으로.
    SetColor { target: Target, color: Option<Rgb> },
    /// 적은 색 값(`#2f6b5b`).
    SetColorText { target: Target, text: String },
    ResetColors,
    /// 설정 화면에서 색을 바꿀 대상 고르기.
    ColorTarget(Target),
    /// 설정 화면의 키보드 커서를 한 줄에 둔다(그 줄이 Tab으로 포커스를 받았을 때).
    SettingCursor(SettingRow),
    /// 로그인할 때 자동 실행(레지스트리, 6-4).
    SetAutostart(bool),
    /// Discord에 타이머 상태 보이기.
    SetDiscord(bool),
    // 새 버전 알림
    SetUpdateCheck(bool),
    /// 지금 확인. 확인을 꺼 두었으면 아무 일도 하지 않는다.
    CheckUpdate,
    /// 알리고 있는 버전 건너뛰기.
    SkipUpdate,
}

/// 키 하나를 처리한 뒤 화면이 할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// 쓰지 않는 키(화면이 Tab 이동 등에 쓴다).
    Ignored,
    /// 처리했다. 포커스는 그대로.
    Handled,
    /// 처리했다. 키보드 포커스를 목록(Normal)으로 옮긴다(단추에 있던 포커스 때문에 Enter가 엇갈리지 않게).
    Refocus,
    /// 할 일 추가 칸으로.
    FocusAdd,
    /// 수정 칸으로(수정 시작).
    FocusEdit,
    /// 명령어 팔레트의 입력 칸으로.
    FocusPalette,
    /// 설정의 색 값 칸으로.
    FocusColor,
    /// 새 버전의 릴리스 페이지를 연다(브라우저를 부르는 일은 화면이 한다).
    OpenRelease,
    /// 긴 화면(키 도움말, 앱 정보)을 위아래로 민다. 줄 수, 크면 맨 끝까지.
    Scroll(i32),
}

/// 설정 화면의 한 줄(키보드 커서가 서는 자리). 화면에 보이는 순서대로다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SettingRow {
    /// 새 버전 알림(있을 때만): 릴리스 페이지 열기, 건너뛰기.
    UpdateFound,
    #[default]
    FocusLen,
    ShortLen,
    LongLen,
    Interval,
    AutoBreaks,
    AutoFocus,
    Theme,
    Lang,
    Vim,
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
    /// 색 값 칸, 이 색만 기본으로.
    ColorValue,
    ColorReset,
    UpdateCheck,
    UpdateNow,
    About,
}

impl SettingRow {
    pub const ALL: [SettingRow; 27] = [
        SettingRow::UpdateFound,
        SettingRow::FocusLen,
        SettingRow::ShortLen,
        SettingRow::LongLen,
        SettingRow::Interval,
        SettingRow::AutoBreaks,
        SettingRow::AutoFocus,
        SettingRow::Theme,
        SettingRow::Lang,
        SettingRow::Vim,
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

    /// 한 줄에 단추가 여럿이면 그 수(좌우로 단추를 옮기고 Enter로 누른다). 값이 있는 줄은 1.
    fn buttons(self) -> usize {
        match self {
            SettingRow::UpdateFound | SettingRow::ColorValue => 2,
            _ => 1,
        }
    }
}

/// 설정 화면의 키보드 커서.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SettingView {
    pub row: SettingRow,
    /// 단추가 여럿인 줄에서 고른 단추.
    pub button: usize,
    /// 색을 바꿀 대상.
    pub color_target: Target,
    /// 색 견본 줄에서 고른 견본.
    pub preset: usize,
}

/// 단추 클릭음 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickRequest {
    pub key: ClickKey,
    pub volume: u32,
}

/// 울릴 소리 하나.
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
    /// 앱 정보(7단계): 버전, 저장 폴더, 라이선스.
    About,
}

/// 창 닫기를 어떻게 할지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    /// 첫 닫기: 안내를 보이고 창은 그대로.
    ShowHint,
    /// 트레이로 숨김.
    Hide,
    /// 끝냄("닫으면 종료" 설정, P-12). 진행 중이면 일시정지로 저장한다(AC-10).
    Quit,
}

/// 열려 있는 명령어 팔레트.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Palette {
    input: String,
    /// ↑↓로 고른 줄. 고르지 않았으면 적은 글자대로 실행한다.
    pick: Option<usize>,
    error: String,
}

/// 팔레트 목록 한 줄.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PaletteRow {
    /// ":timer 분"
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
    /// 물을 때의 세션. 그 사이 세션이 끝났거나 바뀌었으면 버리지 않는다.
    session_id: Option<String>,
    /// 키로 고른 단추가 "버리기"인지. 물을 때는 안전한 쪽("계속하기")이다.
    discard: bool,
}

/// 기록 하나를 붙일 할 일을 고르는 중.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Assign {
    record: i64,
    pick: usize,
}

/// 할 일 고르기 목록의 한 줄.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AssignRow {
    pub title: String,
    pub picked: bool,
    /// "할당 해제" 줄.
    pub unassign: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AssignView {
    pub record: i64,
    /// 어느 기록인지("오늘 14:00 · 25분").
    pub title: String,
    pub rows: Vec<AssignRow>,
}

/// 할 일 목록에서 "완료한 할 일 보기" 단추의 커서 자리(할 일 id는 1부터다).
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
    /// 키보드 커서가 이 줄에 있다(선택과 다른 모양으로 그린다, 01 문서 3.2절).
    pub cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RecordView {
    pub id: i64,
    pub when: String,
    pub length: String,
    pub task_id: Option<i64>,
    pub task_title: String,
    /// 키보드 커서가 이 줄에 있다.
    pub cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Choice {
    pub task_id: i64,
    pub title: String,
}

/// 화면이 그리는 것 전부(한 번에 계산).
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
    /// 기록을 붙일 할 일을 고르는 중이면 그 목록.
    pub assign: Option<AssignView>,
    /// 키보드 커서가 "완료한 할 일 보기" 단추에 있다.
    pub done_toggle_cursor: bool,
    /// 설정 화면의 키보드 커서(설정 화면일 때만).
    pub setting: Option<SettingView>,
    pub confirm: Option<String>,
    /// 확인 질문에서 키로 고른 단추가 "버리기"인지.
    pub confirm_discard: bool,
    pub undo: Option<String>,
    pub notice: Option<String>,
    /// 되살리기 버튼 글자("백업(2026-12-20)에서 되살리기"). 손상 격리 뒤 백업이 있을 때만.
    pub restore_offer: Option<String>,
    pub settings: Settings,
    pub title: String,
    pub tray_tip: String,
    pub tray_status: String,
    pub prefs: Prefs,
    /// 키 도움말을 보이는 중이면 그 줄들(keymap 표에서 만든다).
    pub help: Option<Vec<keymap::HelpRow>>,
    pub palette: Option<PaletteView>,
    /// 플로팅 타이머를 보일 때인지.
    pub float_visible: bool,
    /// 자동 실행이 켜져 있는지. 설정 화면이 아니거나 이 실행에서 다룰 수 없으면 `None`.
    pub autostart: Option<bool>,
    /// 새 버전 알림. 이 실행에서 다룰 수 없으면 `None`.
    pub update: Option<UpdateView>,
}

/// 초마다 바뀌는 부분만(창이 보일 때 1초마다 그린다. 저장 파일을 읽지 않는다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerView {
    pub status: Status,
    pub time: String,
    pub title: String,
    pub tray_tip: String,
    pub tray_status: String,
}

/// 현지 시각 변환(시험에서는 고정 시간대로 바꿔 끼운다).
pub type ToLocal = fn(i64) -> takt_platform::LocalTime;

pub struct Controller<C: Clock + Clone> {
    svc: Service<C>,
    db_path: PathBuf,
    clock: C,
    opts: takt_service::Options,
    /// 손상 격리 뒤 제안할 백업 파일.
    restore_offer: Option<PathBuf>,
    to_local: ToLocal,
    page: Page,
    show_done: bool,
    unassigned_only: bool,
    confirm: Option<PendingConfirm>,
    undo: Option<UndoSlot>,
    edit: Option<Edit>,
    notices: Vec<Notice>,
    /// 마지막 동작이 오류 없이 끝났는지(입력 칸 비우기 등에 쓴다).
    pub last_ok: bool,
    /// 화면 밖에서 완료가 일어났다(트레이 아이콘 모양 바꾸기, D-08). 창을 보이거나 시작하면 지운다.
    pub completed_unseen: bool,
    prefs: Prefs,
    keys: Keymap,
    cursor: Option<i64>,
    help: bool,
    /// 울릴 소리(화면이 꺼내 간다). 한 번에 하나: 같은 처리에서 여러 완료가 나와도 마지막 것만(AC-18).
    sound: Option<SoundRequest>,
    /// 단추 클릭음(화면이 꺼내 간다).
    click: Option<ClickRequest>,
    /// 방금 누른 시작·초기화 단추(소리 설정과 무관). 키로 눌렀으면 화면이 그 단추를 잠깐 눌린 모양으로 보인다.
    pressed: Option<ClickKey>,
    /// 메인 창이 최소화됐거나 닫혀 트레이에 있다(화면이 알려 준다). `--tray`로 시작한 것은 아니다.
    main_away: bool,
    /// 저절로 뜬 플로팅 창을 껐다. 메인 창이 돌아오면 잊는다.
    float_dismissed: bool,
    palette: Option<Palette>,
    /// 팔레트에서 `:quit`을 실행했다(화면이 꺼내 가서 끝낸다).
    quit_requested: bool,
    autostart: Option<Autostart>,
    updates: Updates,
    /// 기록 화면의 키보드 커서(기록 id).
    record_cursor: Option<i64>,
    assign: Option<Assign>,
    /// 마지막으로 기록을 붙인 할 일. 다음에 고를 때 그 줄에서 시작한다(같은 할 일에 잇달아 붙이기 쉽게).
    last_assigned: Option<i64>,
    setting: SettingView,
    /// Discord 설정을 이 실행에서 다룰 수 있는지(화면이 알려 준다).
    discord_known: bool,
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
        };
        c.prefs = Prefs::load(c.svc.store());
        c.apply_lang();
        let info = c.svc.open_info().clone();
        c.notices.extend(open_notices(&info));
        if info.report.quarantined.is_some() {
            c.restore_offer = c.latest_backup();
        }
        // 실행 취소 기간이 지난 삭제 표시는 지금 정리한다(지난 실행에서 남은 것).
        c.purge_deleted();
        Ok(c)
    }

    /// 백업 폴더에서 가장 최근 백업(`takt-YYYY-MM-DD.db`).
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

    /// 최근 백업에서 되살린다. 지금 파일은 `takt.before-restore-<ms>.db`로 보관한다(D-15).
    /// 백업이 망가져 있으면 아무것도 바꾸지 않고 오류를 돌려준다.
    fn restore_backup(&mut self) -> Result<(), String> {
        let Some(backup) = self.restore_offer.clone() else { return Ok(()) };
        let dir = self.db_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let wall = self.svc.now().wall_ms;
        // 1) 백업이 열리는지 사본으로 먼저 확인한다(원본 백업은 건드리지 않음).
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
        // 2) 지금 파일을 닫는다(잠깐 빈 임시 파일로 바꿔 끼움).
        let scratch = dir.join(format!("takt.scratch-{}.db", wall));
        let tmp = Service::open(&scratch, self.clock.clone(), takt_service::Options::default()).map_err(|e| text::restore_failed(&e.to_string()))?;
        let old = std::mem::replace(&mut self.svc, tmp);
        drop(old);
        // 3) 지금 파일 보관 → 백업 복사 → 다시 열기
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
                // 실패: 보관한 파일을 되돌려 놓고 다시 연다.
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

    /// 고른 언어로 문구를 만든다. "시스템"이면 실행 파일이 정한다(여기서는 시스템 설정을 읽지 않는다).
    fn apply_lang(&self) {
        if let Some(l) = self.prefs.lang {
            takt_core::lang::set(l);
        }
    }

    /// 자동 실행 항목을 정한다(실행 파일이 시작할 때 한 번). 정하지 않으면 설정이 보이지 않는다.
    pub fn set_autostart_entry(&mut self, entry: Option<Autostart>) {
        self.autostart = entry;
    }

    /// Discord 설정을 다룰 수 있다고 알린다(실행 파일이 시작할 때 한 번). 부르지 않으면 설정의 그 줄에 커서가 서지 않는다.
    pub fn set_discord_known(&mut self, known: bool) {
        self.discord_known = known;
    }

    /// 새 버전을 물을 수 있게 한다(실행 파일이 시작할 때 한 번). 부르지 않으면 설정이 보이지 않고 묻지도 않는다.
    pub fn enable_updates(&mut self, first_delay_ms: i64) {
        self.updates.enable(first_delay_ms);
    }

    /// 새 버전을 물을 때인지([`Updates::next`]).
    pub fn next_update(&mut self) -> Next {
        self.updates.next(self.prefs.update_on, self.svc.store(), self.clock.now())
    }

    /// 물은 결과. 실패면 `None`.
    pub fn update_finished(&mut self, got: Option<Release>) {
        self.updates.finish(self.prefs.update_on, self.svc.store(), got);
    }

    /// 메인 창이 최소화·닫힘으로 자리를 비웠는지, 돌아왔는지.
    pub fn set_main_away(&mut self, away: bool) {
        self.main_away = away;
        if !away {
            self.float_dismissed = false;
        }
    }

    /// 플로팅 타이머를 보일 때인지: 켜 두었거나, 메인 창이 자리를 비워 저절로 뜰 때.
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

    /// 팔레트의 `:quit`(한 번만 참).
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit_requested)
    }

    pub fn service(&mut self) -> &mut Service<C> {
        &mut self.svc
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// 깨어날 때. 완료·절전 감지·checkpoint, 실행 취소 기간 만료.
    pub fn tick(&mut self) -> Vec<Event> {
        let events = self.svc.tick();
        self.absorb(&events);
        let now = self.svc.now();
        if self.undo.as_ref().is_some_and(|u| now.mono_ms >= u.expires_mono) {
            self.finalize_undo();
        }
        events
    }

    /// 절전·종료 통지(platform → Action).
    pub fn system(&mut self, action: Action) -> Vec<Event> {
        let events = self.svc.dispatch(action).unwrap_or_default();
        self.absorb(&events);
        events
    }

    /// 명시적 종료: 일시정지로 저장(AC-10).
    pub fn shutdown(&mut self) -> Vec<Event> {
        let events = self.svc.shutdown();
        self.absorb(&events);
        events
    }

    /// 다음에 깨어날 때까지 ms. `visible`이면 초가 바뀌는 순간마다(화면 표시), 아니면 완료·checkpoint 때만.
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

    /// 동작 하나. 돌려준 사건(완료·소리 등)은 화면이 트레이 아이콘 등에 쓴다.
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

    /// 창 닫기(X, Alt+F4). P-12: 처음 한 번만 안내.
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
            // 확인을 기다리는 동안 타이머는 계속 간다(01 문서 1.7절).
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
                // 단추를 눌렀으면 동작이 확인 질문으로 멈추더라도 소리는 난다(손이 누른 것에 대한 대답).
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
                // 묻는 사이에 그 집중이 끝났거나(완료 기록됨) 다른 세션이 됐으면 아무것도 버리지 않는다.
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
                    // 이번 세션에 거둘 것이 없으면 `:timer`로 정해 둔 다음 집중 길이를 거둔다(화면 안내와 같은 순서).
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
                    return Ok(()); // 빈 칸에서 Enter: 아무 일도 하지 않음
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
                // 제목을 비우면 바꾸지 않고 수정을 계속한다(오류 안내).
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
                        // 지우기 전에 선택돼 있었고 그 사이 다른 할 일을 고르지 않았다면 다시 선택한다.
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
                // 보이는 목록(완료 안 한 것) 안에서 한 칸. 저장 순서는 완료한 것까지 포함한 전체 순서다.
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
                    return Ok(()); // 완료한 할 일은 고를 수 없다(01 문서 5.3절)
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
                // 지금 붙어 있는 할 일, 없으면 마지막으로 붙인 할 일에서 시작한다.
                let pick = [assigned, self.last_assigned].iter().flatten().find_map(|t| choices.iter().position(|c| *c == Some(*t))).unwrap_or(0);
                self.assign = Some(Assign { record, pick });
                Ok(())
            }
            Cmd::AssignChoose(i) => {
                // 고를 것이 없으면(할 일이 하나도 없음) 닫기만 한다.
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
                        self.restore_offer = None; // 안내를 닫으면 제안도 거둔다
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
                        self.edit = None; // 빈 제목: 바꾸지 않고 나간다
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
                // 10% 칸에 맞춘다(저장 파일에 다른 값이 있어도)
                p.volume = ((v + VOLUME_STEP / 2) / VOLUME_STEP * VOLUME_STEP).clamp(0, 100) as u32;
            }),
            Cmd::SetVoice { cue, voice } => {
                self.set_prefs(|p| match cue {
                    SoundCue::FocusDone => p.focus_voice = voice,
                    SoundCue::BreakDone => p.break_voice = voice,
                })?;
                // 고르면 바로 한 번 들려준다(미리 듣기와 같음)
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
                        // 고르지 않은 상태에서 ↓는 첫 줄, ↑는 마지막 줄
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
                    // 고른 명령에 적을 것이 남았다: 채워 두고 기다린다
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
                }
                Ok(())
            }
            Cmd::SetDiscord(on) => self.set_prefs(|p| p.discord_on = on),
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

    /// 팔레트의 명령 한 줄. 되면 팔레트를 닫고, 안 되면 까닭을 팔레트 안에 보인다(창 아래 안내 줄은 가려져 있다).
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

    /// 명령 → 화면의 단추와 같은 동작(NFR-03). 진행 중 집중을 버리는 것은 같은 확인 질문을 거친다.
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

    /// 울릴 소리를 꺼낸다(한 번만 돌려준다).
    pub fn take_sound(&mut self) -> Option<SoundRequest> {
        self.sound.take()
    }

    /// 울릴 단추 클릭음을 꺼낸다(한 번만 돌려준다).
    pub fn take_click(&mut self) -> Option<ClickRequest> {
        self.click.take()
    }

    /// 방금 누른 시작·초기화 단추를 꺼낸다(한 번만).
    pub fn take_pressed(&mut self) -> Option<ClickKey> {
        self.pressed.take()
    }

    /// 키보드 커서가 갈 수 있는 자리(보이는 순서): 완료 안 한 할 일, 완료한 할 일이 있으면 그것을 펼치는 단추
    /// ([`DONE_TOGGLE`]), 펼쳐 두었으면 완료한 할 일.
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

    /// 지금 커서(없거나 사라진 할 일이면 없음).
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

    /// 커서 줄이 목록에서 빠질 때(삭제·완료) 커서를 다음 줄로, 없으면 앞 줄로.
    fn cursor_after_leave(&mut self, id: i64, rows_before: &[(i64, bool)]) {
        if self.cursor != Some(id) {
            return;
        }
        let rows = self.cursor_rows();
        let i = rows_before.iter().position(|(r, _)| *r == id).unwrap_or(0);
        // 다음 할 일로 간다. 단추 자리로는 가지 않는다(지운 뒤 이어서 지우거나 고를 수 있게).
        let next = rows_before[i + 1..]
            .iter()
            .chain(rows_before[..i].iter().rev())
            .filter(|(r, _)| *r != DONE_TOGGLE)
            .find(|(r, _)| rows.iter().any(|(x, _)| x == r));
        self.cursor = next.map(|(r, _)| *r).or(self.cursor().filter(|c| *c != id));
    }

    /// 지금 기록 화면에 보이는 기록들(보이는 순서).
    fn record_rows(&self) -> Vec<i64> {
        self.svc.store().list_records(self.unassigned_only, RECORD_LIMIT).unwrap_or_default().iter().map(|r| r.id).collect()
    }

    /// 기록 화면의 커서(없거나 목록에서 빠진 기록이면 없음).
    pub fn record_cursor(&self) -> Option<i64> {
        let id = self.record_cursor?;
        self.record_rows().contains(&id).then_some(id)
    }

    /// 기록 화면에는 늘 커서가 있다(기록이 하나라도 있으면): 화면에 들어서자마자 Enter로 할 일을 붙일 수 있게.
    /// 전에 있던 줄이 남아 있으면 그 줄, 아니면 첫 줄. 테두리는 키보드를 쓴 뒤에만 보인다.
    fn keep_record_cursor(&mut self) {
        if self.record_cursor().is_none() {
            self.record_cursor = self.record_rows().first().copied();
        }
    }

    /// 기록에 지금 붙어 있는 할 일.
    fn record_task(&self, record: i64) -> Option<i64> {
        self.svc.store().list_records(false, RECORD_LIMIT).unwrap_or_default().iter().find(|r| r.id == record).and_then(|r| r.task_id)
    }

    /// 기록에 붙일 수 있는 것(보이는 순서): 완료 안 한 할 일, 완료한 할 일, 이미 붙어 있으면 맨 끝에 할당 해제(`None`).
    fn assign_choices(&self, record: i64) -> Vec<Option<i64>> {
        let all = self.svc.store().list_tasks(true).unwrap_or_default();
        let mut v: Vec<Option<i64>> = all.iter().filter(|t| !t.done).chain(all.iter().filter(|t| t.done)).map(|t| Some(t.id)).collect();
        if self.record_task(record).is_some() {
            v.push(None);
        }
        v
    }

    /// 커서 줄이 목록에서 빠질 때(할당·삭제) 커서를 다음 줄로, 없으면 앞 줄로.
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

    /// 지금 있는 영역: 0 할 일, 1 미할당 기록, 2 전체 기록. 설정·정보 화면은 영역이 아니다.
    fn area(&self) -> Option<usize> {
        match (self.page, self.unassigned_only) {
            (Page::Tasks, _) => Some(0),
            (Page::Records, true) => Some(1),
            (Page::Records, false) => Some(2),
            _ => None,
        }
    }

    /// 키로 영역을 옮긴다.
    fn go_area(&mut self, area: usize) -> Vec<Event> {
        let mut ev = self.handle(Cmd::Page(if area == 0 { Page::Tasks } else { Page::Records }));
        if area > 0 {
            ev.extend(self.handle(Cmd::RecordFilter { unassigned_only: area == 1 }));
        }
        ev
    }

    /// 설정 화면에서 지금 커서가 설 수 있는 줄(보이는 순서). 이 실행에서 다룰 수 없는 설정은 화면에도 없다.
    fn setting_rows(&self) -> Vec<SettingRow> {
        SettingRow::ALL
            .into_iter()
            .filter(|r| match r {
                SettingRow::UpdateFound => self.updates.shown().is_some(),
                SettingRow::Autostart => self.autostart.is_some(),
                SettingRow::Discord => self.discord_known,
                SettingRow::UpdateCheck | SettingRow::UpdateNow => self.updates.known(),
                _ => true,
            })
            .collect()
    }

    /// 설정 화면의 커서. 그 줄이 사라졌으면(새 버전 알림을 건너뜀 등) 그 뒤의 첫 줄.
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

    /// Normal 상태의 키 하나(입력 칸 밖). 화면은 `outcome`에 따라 포커스를 옮긴다.
    pub fn key(&mut self, input: &KeyInput) -> (KeyOutcome, Vec<Event>) {
        let Some(chord) = keymap::chord(input) else { return (KeyOutcome::Ignored, Vec::new()) };
        // 확인 질문이 보이는 동안에는 그 단추들의 키만 듣는다(도움말이 가리고 있으면 도움말의 키).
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

    /// 확인 질문의 키: 좌우·Tab으로 단추를 옮기고 Enter·Space로 누른다. y는 버리기, n과 Esc는 계속하기.
    /// 그 밖의 키는 아무 일도 하지 않는다(질문에 답하기 전에 다른 동작이 끼어들지 않게).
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

    /// 키 동작 → 마우스와 같은 Cmd.
    pub fn key_action(&mut self, a: KeyAction) -> (KeyOutcome, Vec<Event>) {
        use KeyOutcome::*;
        let scroll = |a: KeyAction| match a {
            KeyAction::CursorDown => Some(1),
            KeyAction::CursorUp => Some(-1),
            KeyAction::CursorFirst => Some(-10_000),
            KeyAction::CursorLast => Some(10_000),
            _ => None,
        };
        // 도움말을 보는 동안에는 위아래로 넘기는 키와 닫는 키만 듣는다.
        if self.help {
            if matches!(a, KeyAction::Help | KeyAction::Escape | KeyAction::Select) {
                self.help = false;
            }
            return (scroll(a).map_or(Handled, Scroll), Vec::new());
        }
        // 팔레트가 열려 있는데 입력 칸 밖에서 온 키(보통은 입력 칸이 받는다): 닫는 키만.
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
        // 어느 화면에서나 같은 키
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
                // 닫기 → 할 일 화면 → 선택 풀기 → 커서 숨기기(01 문서 3.3절)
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
            // 정보 화면: 위아래로 넘기기만. 단추는 Tab으로 가서 누른다.
            Page::About => return (scroll(a).map_or(Ignored, Scroll), Vec::new()),
            Page::Tasks | Page::Records => {}
        }
        // 타이머가 보이는 화면(할 일, 기록)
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
        // 할 일 줄에 있는 커서("완료한 할 일 보기" 단추 자리는 뺀다)
        let task = cursor.filter(|id| *id != DONE_TOGGLE);
        match a {
            KeyAction::CursorUp | KeyAction::CursorDown | KeyAction::CursorFirst | KeyAction::CursorLast => {
                let rows = self.cursor_rows();
                // End는 마지막 할 일로 간다(단추 자리가 맨 끝이어도).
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

    /// 기록 화면의 키: 위아래로 기록을 옮겨 다니고, Enter로 붙일 할 일을 고르고, Delete로 지운다.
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

    /// 할 일 고르기 목록이 열려 있을 때: 위아래로 고르고 Enter로 붙이고 Esc로 닫는다. 그 밖의 키는 듣지 않는다.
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

    /// 설정 화면의 키: 위아래로 줄을 옮기고, 좌우(와 −, +)로 값을 바꾸고, Enter·Space로 켜고 끄거나 단추를 누른다.
    /// 타이머 키(초기화, 모드)는 듣지 않는다: 가려진 타이머가 모르는 사이에 바뀌지 않게.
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

    /// 커서 줄의 값을 한 칸 줄이거나(-1) 늘린다(+1). 켜고 끄는 줄은 끄기·켜기, 단추가 여럿인 줄은 단추 옮기기.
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
            SettingRow::ColorReset | SettingRow::UpdateNow | SettingRow::About => return (Handled, Vec::new()),
        };
        (Handled, self.handle(cmd))
    }

    /// 커서 줄을 누른다: 켜고 끄기, 들어 보기, 견본 색 쓰기, 단추.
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
            // 숫자·목록 줄은 좌우로 바꾼다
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
        // 누른 줄이 사라졌으면(새 버전 건너뛰기) 커서가 옮겨 간 줄로 포커스도 옮긴다.
        (if self.setting().row == now.row { Handled } else { Refocus }, events)
    }

    fn update_settings(&mut self, s: Settings, events: &mut Vec<Event>) -> Result<(), String> {
        if &s == self.svc.settings() {
            return Ok(());
        }
        self.dispatch(Action::UpdateSettings(s), events)
    }

    /// 기다리던 실행 취소를 확정한다(다른 것을 지우기 직전, 기간 만료 때).
    fn finalize_undo(&mut self) {
        if self.undo.take().is_some() {
            self.purge_deleted();
        }
    }

    fn set_undo(&mut self, kind: UndoKind) {
        let now = self.svc.now();
        self.undo = Some(UndoSlot { kind, expires_mono: now.mono_ms + UNDO_MS });
    }

    /// 삭제 표시를 실제로 지운다. 실행 취소를 기다리는 것이 없을 때만 부른다(그래서 전부 지운다).
    /// 할 일을 지우면 그 할 일의 기록은 미할당으로 남는다(01 문서 5.3절).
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
                    // 확인을 기다리던 집중이 끝났다면 질문을 거둔다.
                    if let Some(p) = &self.confirm {
                        if self.svc.snapshot().session_id != p.session_id {
                            self.confirm = None;
                        }
                    }
                }
                Event::SleepDetected { .. } => self.notify(Notice::SleepDetected),
                Event::StoreError(m) => self.notify(Notice::StoreError(m.clone())),
                Event::Sound(cue) => {
                    // 완료 한 번에 소리 한 번(AC-18). 같은 처리에서 완료가 여럿이면(깨어날 때 밀린 완료) 마지막 것만.
                    if self.prefs.sound_on && self.prefs.volume > 0 {
                        self.sound = Some(SoundRequest { voice: self.prefs.voice(*cue), cue: *cue, volume: self.prefs.volume });
                    }
                }
                Event::CycleReset(_) => {}
            }
        }
        // 세션이 바뀌어 더는 물을 것이 없으면 질문을 거둔다.
        if let Some(p) = &self.confirm {
            if !self.svc.needs_confirmation(&p.action) {
                self.confirm = None;
            }
        }
    }

    /// 앱 이름이 바뀌기 전의 기록을 이어받았다고 알린다.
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

    /// Discord에 보일 것. 설정이 꺼져 있거나 준비 상태면 없음. 저장 파일을 읽지 않는다.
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

    /// 지금 화면에 그릴 것.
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
        // 할당할 수 있는 할 일: 완료 안 한 것 먼저, 완료한 것은 뒤에(지난 작업을 사후 할당할 수 있게).
        let mut choices: Vec<Choice> = open.iter().map(|t| Choice { task_id: t.id, title: t.title.clone() }).collect();
        choices.extend(all.iter().filter(|t| t.done).map(|t| Choice { task_id: t.id, title: text::done_choice(&t.title) }));

        // 고르던 기록이 목록에서 빠졌으면(다른 곳에서 지움 등) 고르기도 거둔다.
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
            help: self.help.then(keymap::help_rows),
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
            // 일시정지한 집중도 끝난 것이 아니다.
            update: self.updates.view(self.prefs.update_on, snap.mode == Mode::Focus && snap.status != Status::Ready),
        }
    }
}

/// `takt-YYYY-MM-DD.db` → 날짜.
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
    // 확인용 사본이 손상으로 격리됐다면 그것도 지운다.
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

/// 열 때 알게 된 것 → 안내 문구.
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
