//! The content sent as the Discord Rich Presence activity (docs/discord-presence.md). `takt_platform::discord` does the sending.
//!
//! Only the mode (focus, short break, long break), whether it is paused, the number of finished focus sessions and the end time
//! are sent. Task titles and records never get this far ([`Snapshot`] holds only the task's id, and even that is not used).

use takt_core::lang::{msg, Msg};
use takt_core::{tr, Mode, Status};
use takt_platform::discord::{Activity, Config, PIPE_PREFIX};
use takt_platform::dnd::Source;
use takt_service::Snapshot;

/// The Application ID of the app registered on the Discord developer portal. To change it, edit only this line. If it is left empty,
/// the feature and its setting disappear. It is not a secret (a public number handed to Discord as is). The Client Secret is not used.
/// The app name friends see is the one entered in that registration.
pub const DISCORD_APP_ID: &str = "1584845899580833846";

/// For tests: send to a pipe whose name starts with this instead of the real Discord.
pub const ENV_PIPE: &str = "TAKT_DISCORD_PIPE";
/// For tests: a different app ID (an empty string means there is no ID).
pub const ENV_APP_ID: &str = "TAKT_DISCORD_APP_ID";

/// The connection settings for this run. None without an app ID. None for tests and demos run with `--data` unless a test pipe is given
/// (so that tests do not show a status on the user's Discord).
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

/// Where the Do not disturb setting acts (docs/do-not-disturb.md). For tests, this variable names a text file that stands in for
/// Windows, or is `windows` for the real thing. A test or demo run with `--data` has no such setting without it, so that tests do not
/// change the user's Windows.
pub const ENV_DND: &str = "TAKT_DND";

pub fn dnd_source(other_data: bool, env: impl Fn(&str) -> Option<String>) -> Option<Source> {
    match env(ENV_DND).filter(|v| !v.is_empty()) {
        Some(v) if v == "windows" => Some(Source::Windows),
        Some(v) => Some(Source::File(v.into())),
        None => (!other_data).then_some(Source::Windows),
    }
}

/// The first line. The order is focus, short break, long break.
const RUNNING: [Msg; 3] = [msg("집중 중", "Focusing"), msg("휴식 중", "On a break"), msg("긴 휴식 중", "On a long break")];
const PAUSED: [Msg; 3] =
    [msg("집중 일시정지", "Focus paused"), msg("휴식 일시정지", "Break paused"), msg("긴 휴식 일시정지", "Long break paused")];

/// Timer state → what to show (in the current interface language). None when ready (the activity is cleared).
///
/// The end time is written in wall-clock time. Every call recomputes it as "now + remaining time", so it stays right when the PC
/// clock changes.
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
    // The same numbers as the cycle display in the app ("2 / 4"). The finished count is capped at the interval only when the interval
    // was reduced below it.
    let of = s.long_break_interval;
    let state = tr!("{1}회 중 {0}회 완료", "{0} of {1} sessions done", s.cycle_count.min(of), of);
    Some(Activity { details: details.get().into(), state, end_unix_s })
}
