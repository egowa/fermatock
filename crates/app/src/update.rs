//! Update notice (docs/update-notice.md): asks GitHub only for the number of the latest stable release and, if it is newer, shows
//! a small notice in Settings. It does not download or install anything.
//!
//! - [`Updates`]: when to ask and what to show. It uses only the clock and the store and knows nothing about the network.
//! - [`fetch`]: does the actual asking. Call it off the UI thread. Every failure is the same `None` (passed over quietly and tried
//!   again the next day).

use takt_core::{Now, APP_NAME, APP_REPO};
use takt_platform::https::{self, Limits, Site};
use takt_store::Store;

const API_HOST: &str = "api.github.com";
const HOUR_MS: i64 = 3_600_000;
/// Interval between automatic checks. The same after a failure.
pub const EVERY_MS: i64 = 24 * HOUR_MS;
/// Time from startup to the first check. Avoids the moment when startup and other apps' connections pile up.
pub const FIRST_DELAY_MS: i64 = 3 * 60_000;
/// Release notes can be up to 120,000 characters long, so the limit is generous.
const LIMITS: Limits = Limits { step: std::time::Duration::from_secs(8), total: std::time::Duration::from_secs(20), body: 1 << 20 };
/// When the repository is renamed, GitHub redirects once to the new address.
const MAX_HOPS: usize = 2;

const K_CHECKED_AT: &str = "update.checked_at";
const K_LATEST: &str = "update.latest";
const K_SKIPPED: &str = "update.skipped";

/// The number of a stable release. It is created only when the tag is `v1.2.3` or `1.2.3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    num: [u32; 3],
    v: bool,
}

impl Release {
    pub fn parse(tag: &str) -> Option<Release> {
        let (v, digits) = tag.strip_prefix('v').map_or((false, tag), |d| (true, d));
        let mut it = digits.split('.').map(|p| {
            let ok = (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && (p == "0" || !p.starts_with('0'));
            ok.then(|| p.parse().ok()).flatten()
        });
        let num = [it.next()??, it.next()??, it.next()??];
        it.next().is_none().then_some(Release { num, v })
    }

    /// The version running now.
    pub fn current() -> Release {
        Release::parse(env!("CARGO_PKG_VERSION")).expect("the version in Cargo.toml has the form 1.2.3")
    }

    /// The number shown in the interface (`1.2.3`).
    pub fn number(&self) -> String {
        let [a, b, c] = self.num;
        format!("{}.{}.{}", a, b, c)
    }

    fn tag(&self) -> String {
        format!("{}{}", if self.v { "v" } else { "" }, self.number())
    }

    /// The release page. Built from the fixed repository and the verified number, not from an address in the response.
    pub fn page_url(&self) -> String {
        format!("https://github.com/{}/releases/tag/{}", APP_REPO, self.tag())
    }
}

/// What to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Turned off, or a check is in progress.
    Idle,
    /// Look again after this long.
    Wait(i64),
    /// Ask now. When done, call [`Updates::finish`].
    Start,
}

/// Progress of "Check now".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Manual {
    #[default]
    None,
    Checking,
    /// There is no new version.
    UpToDate,
    Failed,
}

/// What to show on the Settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct UpdateView {
    /// The new version to announce.
    pub found: Option<Release>,
    pub manual: Manual,
}

pub struct Updates {
    /// Whether this run may ask (false for test and demo runs: the setting is not shown either).
    known: bool,
    opened_mono: i64,
    first_delay: i64,
    checked_at: Option<i64>,
    latest: Option<Release>,
    skipped: Option<Release>,
    /// The version being announced now. It is not chosen anew during a focus session.
    shown: Option<Release>,
    manual: Manual,
    /// "Check now" was pressed and the request has not been made yet.
    wanted: bool,
    busy: bool,
}

impl Updates {
    pub fn load(store: &Store, now: Now) -> Updates {
        let get = |k: &str| store.get_setting(k).ok().flatten();
        let release = |k: &str| get(k).and_then(|v| Release::parse(&v));
        Updates {
            known: false,
            opened_mono: now.mono_ms,
            first_delay: FIRST_DELAY_MS,
            checked_at: get(K_CHECKED_AT).and_then(|v| v.parse().ok()),
            latest: release(K_LATEST),
            skipped: release(K_SKIPPED),
            shown: None,
            manual: Manual::None,
            wanted: false,
            busy: false,
        }
    }

    /// The database file changed (restored from a backup). A check in progress carries on.
    pub fn reload(&mut self, store: &Store, now: Now) {
        let fresh = Updates::load(store, now);
        *self = Updates { known: self.known, opened_mono: self.opened_mono, first_delay: self.first_delay, busy: self.busy, ..fresh };
    }

    /// Whether this run may ask.
    pub fn known(&self) -> bool {
        self.known
    }

    /// The new version being announced now ([`Updates::view`] decides it).
    pub fn shown(&self) -> Option<Release> {
        self.shown
    }

    /// Allows this run to ask.
    pub fn enable(&mut self, first_delay: i64) {
        self.known = true;
        self.first_delay = first_delay;
    }

    /// Whether it is time to ask. When it returns [`Next::Start`] it records the time of the check first: even if the app is killed
    /// or the check fails midway, it never asks more than once a day.
    pub fn next(&mut self, on: bool, store: &Store, now: Now) -> Next {
        if !self.known || !on || self.busy {
            return Next::Idle;
        }
        if !self.wanted {
            let first = self.opened_mono + self.first_delay - now.mono_ms;
            // If the PC clock was set far back (the recorded time is in the future), do not wait.
            let daily = self.checked_at.map_or(0, |t| t.saturating_add(EVERY_MS).saturating_sub(now.wall_ms));
            let wait = first.max(if daily > EVERY_MS + HOUR_MS { 0 } else { daily });
            if wait > 0 {
                return Next::Wait(wait);
            }
        }
        self.wanted = false;
        self.busy = true;
        self.checked_at = Some(now.wall_ms);
        let _ = store.set_setting(K_CHECKED_AT, &now.wall_ms.to_string());
        Next::Start
    }

    /// The result of a check. `None` is a failure (the cause is not distinguished).
    pub fn finish(&mut self, on: bool, store: &Store, got: Option<Release>) {
        self.busy = false;
        let manual = std::mem::take(&mut self.manual) == Manual::Checking;
        if !on {
            return;
        }
        if let Some(r) = got {
            self.latest = Some(r);
            let _ = store.set_setting(K_LATEST, &r.tag());
        }
        if !manual {
            return;
        }
        match got {
            None => self.manual = Manual::Failed,
            Some(r) if r.num <= Release::current().num => self.manual = Manual::UpToDate,
            // The user asked, so the answer is shown even for a skipped version and even during a focus session.
            Some(r) => {
                self.set_skipped(store, None);
                self.shown = Some(r);
            }
        }
    }

    /// "Check now". Does nothing when the update check is turned off.
    pub fn check_now(&mut self, on: bool) {
        if self.known && on && self.manual != Manual::Checking {
            self.manual = Manual::Checking;
            self.wanted = !self.busy; // if an automatic check is in progress, its answer is used
        }
    }

    /// Skips the version being announced now. A newer version is announced again.
    pub fn skip(&mut self, store: &Store) {
        if let Some(r) = self.shown.take() {
            self.set_skipped(store, Some(r));
        }
    }

    fn set_skipped(&mut self, store: &Store, r: Option<Release>) {
        self.skipped = r;
        let _ = store.set_setting(K_SKIPPED, &r.map(|r| r.tag()).unwrap_or_default());
    }

    /// The update check was turned off: forget the pending request and the answer.
    pub fn turned_off(&mut self) {
        self.wanted = false;
        self.manual = Manual::None;
    }

    /// When the user moves to another screen, the answer of the last "Check now" is withdrawn.
    pub fn forget_answer(&mut self) {
        if self.manual != Manual::Checking {
            self.manual = Manual::None;
        }
    }

    /// What to show. While `focusing`, only what was already shown stays; nothing new is shown.
    pub fn view(&mut self, on: bool, focusing: bool) -> Option<UpdateView> {
        let news = self.latest.filter(|r| on && r.num > Release::current().num && self.skipped.is_none_or(|s| s.num != r.num));
        if news.is_none() || !focusing {
            self.shown = news;
        }
        self.known.then_some(UpdateView { found: self.shown, manual: self.manual })
    }
}

/// The server to ask. Test and demo runs (`--data`) do not ask GitHub.
pub fn site(other_data: bool) -> Option<Site> {
    #[cfg(feature = "update-test")]
    if let Ok(u) = std::env::var("TAKT_UPDATE_URL") {
        return Site::parse(&u);
    }
    (!other_data).then(|| Site::https(API_HOST))
}

/// Time from startup to the first check.
pub fn first_delay_ms() -> i64 {
    #[cfg(feature = "update-test")]
    if let Some(ms) = std::env::var("TAKT_UPDATE_DELAY_MS").ok().and_then(|v| v.parse().ok()) {
        return ms;
    }
    FIRST_DELAY_MS
}

/// Opens the release page in the default browser.
pub fn open_page(r: &Release) -> std::io::Result<()> {
    #[cfg(feature = "update-test")]
    if let Some(p) = std::env::var_os("TAKT_UPDATE_OPEN") {
        return std::fs::write(p, r.page_url());
    }
    takt_platform::open_url(&r.page_url())
}

/// The number of the latest stable release. `None` on failure, on an odd answer, or when `go` turns false. Can take about a minute at most.
pub fn fetch(site: &Site, go: &dyn Fn() -> bool) -> Option<Release> {
    let mut path = format!("/repos/{}/releases/latest", APP_REPO);
    for _ in 0..=MAX_HOPS {
        let r = https::get(site, &path, APP_NAME, "application/vnd.github+json", LIMITS, go)?;
        match r.status {
            200 => return read(&r.body),
            301 | 302 | 307 | 308 => path = same_place(site, &r.location?)?.to_string(),
            _ => return None,
        }
    }
    None
}

/// The path of a redirect target, only if it is the repository API on the same server. A renamed repository redirects to
/// `/repositories/<number>/…`.
fn same_place<'a>(site: &Site, to: &'a str) -> Option<&'a str> {
    let path = to.strip_prefix(&site.origin())?;
    let ok = (path.starts_with("/repositories/") || path.starts_with("/repos/")) && path.bytes().all(|b| b.is_ascii_graphic());
    ok.then_some(path)
}

/// Takes only the number out of the answer. GitHub already leaves out prereleases and drafts, but they are filtered here too.
fn read(body: &[u8]) -> Option<Release> {
    let (tag, prerelease, draft) = takt_store::read_release(std::str::from_utf8(body).ok()?)?;
    if prerelease || draft {
        return None;
    }
    Release::parse(&tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_release_numbers() {
        for (tag, number) in [("v1.2.3", "1.2.3"), ("0.10.0", "0.10.0"), ("v99999.0.1", "99999.0.1")] {
            let r = Release::parse(tag).unwrap();
            assert_eq!((r.number().as_str(), r.tag().as_str()), (number, tag));
            assert_eq!(r.page_url(), format!("https://github.com/{}/releases/tag/{}", APP_REPO, tag));
        }
        let bad = ["", "v", "1.2", "1.2.3.4", "v1.2.3-beta.1", "1.2.3+x", "vv1.2.3", "V1.2.3", "01.2.3", "1..3", "1.2.3 ", "1.2.３", "100000.0.0", "-1.0.0", "1.2.3/../../x", "latest"];
        for tag in bad {
            assert_eq!(Release::parse(tag), None, "{}", tag);
        }
        assert!(Release::parse("0.10.0").unwrap().num > Release::parse("v0.9.9").unwrap().num);
    }

    #[test]
    fn answers_that_are_not_a_release_are_ignored() {
        let ok = r#"{"url":"https://evil.example/x","tag_name":"v0.2.0","draft":false,"prerelease":false,"body":"\"tag_name\":\"v9.9.9\"","assets":[{"tag_name":"v8.0.0"}]}"#;
        assert_eq!(read(ok.as_bytes()), Release::parse("v0.2.0"));
        for bad in [
            r#"{"tag_name":"v0.2.0","draft":false,"prerelease":true}"#,
            r#"{"tag_name":"v0.2.0","draft":true,"prerelease":false}"#,
            r#"{"tag_name":"v0.2.0","draft":false}"#,
            r#"{"tag_name":"v0.2.0","draft":"false","prerelease":"false"}"#,
            r#"{"tag_name":2,"draft":false,"prerelease":false}"#,
            r#"{"tag_name":"v0.2.0-rc1","draft":false,"prerelease":false}"#,
            r#"{"message":"Not Found"}"#,
            r#"[{"tag_name":"v0.2.0","draft":false,"prerelease":false}]"#,
            r#"{"tag_name":"v0.2.0","draft":false,"prerelease":false"#,
            "<html>login</html>",
            "null",
            "",
        ] {
            assert_eq!(read(bad.as_bytes()), None, "{}", bad);
        }
        assert_eq!(read(&[0xff, 0xfe]), None);
        assert_eq!(read("[".repeat(1 << 20).as_bytes()), None, "a deeply nested answer must not crash it");
    }

    #[test]
    fn redirects_stay_on_the_same_api() {
        let github = Site::https(API_HOST);
        let to = |u: &'static str| same_place(&github, u);
        assert_eq!(to("https://api.github.com/repositories/123/releases/latest"), Some("/repositories/123/releases/latest"));
        for bad in [
            "http://api.github.com/repos/a/b/releases/latest",
            "https://api.github.com.evil.example/repos/a/b",
            "https://api.github.com@evil.example/repos/a/b",
            "https://api.github.com:444/repos/a/b",
            "https://evil.example/repos/a/b",
            "https://api.github.com/user",
            "https://api.github.com/repos/a b",
            "//api.github.com/repos/a",
            "/repos/a/b",
            "",
        ] {
            assert_eq!(to(bad), None, "{}", bad);
        }
    }

    #[test]
    fn asks_only_the_fixed_repository() {
        assert_eq!(site(false), Some(Site::https("api.github.com")));
        assert_eq!(site(true), None, "test and demo runs do not ask");
        let (owner, name) = APP_REPO.split_once('/').unwrap();
        for s in [owner, name] {
            assert!(!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)), "{}", APP_REPO);
        }
        assert_eq!(fetch(&Site::https(API_HOST), &|| false), None, "nothing is sent when told to stop");
    }
}
