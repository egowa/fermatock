//! Discord 활동 상태로 보낼 내용(docs/12). 보내는 일은 `takt_platform::discord`가 한다.
//!
//! 보내는 것은 모드(집중·휴식·긴 휴식), 일시정지인지, 마친 집중 수, 끝나는 시각뿐이다. 할 일 이름과 기록은 여기까지 오지 않는다
//! ([`Snapshot`]에는 할 일의 번호만 있고, 그것도 쓰지 않는다).

use takt_core::lang::{msg, Msg};
use takt_core::{tr, Mode, Status};
use takt_platform::discord::{Activity, Config, PIPE_PREFIX};
use takt_service::Snapshot;

/// Discord 개발자 페이지에 등록한 앱의 Application ID. 바꿀 때는 여기만 고친다. 비워 두면 기능과 설정이 사라진다.
/// 비밀값이 아니다(Discord에 그대로 건네는 공개 번호). Client Secret은 쓰지 않는다. 친구에게 보이는 앱 이름은 그 등록에 적은 이름이다.
pub const DISCORD_APP_ID: &str = "1584845899580833846";

/// 시험용: 진짜 Discord 대신 이 이름으로 시작하는 파이프에 보낸다.
pub const ENV_PIPE: &str = "TAKT_DISCORD_PIPE";
/// 시험용: 다른 앱 ID(빈 글자면 ID가 없는 경우).
pub const ENV_APP_ID: &str = "TAKT_DISCORD_APP_ID";

/// 이 실행이 쓸 연결 설정. 앱 ID가 없으면 없음. `--data`로 돌리는 시험·시연은 시험용 파이프를 정해 주지 않으면 없음
/// (시험이 사용자의 Discord에 상태를 띄우지 않게).
pub fn config(other_data: bool, env: impl Fn(&str) -> Option<String>) -> Option<Config> {
    let id = env(ENV_APP_ID).unwrap_or_else(|| DISCORD_APP_ID.into());
    let pipe = match env(ENV_PIPE).filter(|p| !p.is_empty()) {
        Some(p) => p,
        None if other_data => return None,
        None => PIPE_PREFIX.into(),
    };
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| Config::new(&id, &pipe))
}

/// 첫 줄. 순서는 집중, 짧은 휴식, 긴 휴식.
const RUNNING: [Msg; 3] = [msg("집중 중", "Focusing"), msg("휴식 중", "On a break"), msg("긴 휴식 중", "On a long break")];
const PAUSED: [Msg; 3] =
    [msg("집중 일시정지", "Focus paused"), msg("휴식 일시정지", "Break paused"), msg("긴 휴식 일시정지", "Long break paused")];

/// 타이머 상태 → 보일 것(지금 화면 언어로). 준비 상태면 없음(지운다).
///
/// 끝나는 시각은 벽시계로 적는다. 부를 때마다 "지금 + 남은 시간"으로 다시 계산하므로 PC 시각이 바뀌어도 맞는다.
pub fn activity(s: &Snapshot, wall_ms: i64) -> Option<Activity> {
    let i = match s.mode {
        Mode::Focus => 0,
        Mode::ShortBreak => 1,
        Mode::LongBreak => 2,
    };
    let (details, end_unix_s) = match s.status {
        Status::Ready => return None,
        Status::Running => (RUNNING[i], Some((wall_ms + s.remaining_ms + 500).div_euclid(1000))),
        Status::Paused => (PAUSED[i], None),
    };
    // 앱 화면의 순환 표시("2 / 4")와 같은 수. 간격을 줄여 마친 수가 넘쳤을 때만 간격까지로 적는다.
    let of = s.long_break_interval;
    let state = tr!("{1}회 중 {0}회 완료", "{0} of {1} sessions done", s.cycle_count.min(of), of);
    Some(Activity { details: details.get().into(), state, end_unix_s })
}
