//! 새 버전 알림(docs/13): GitHub에 최신 정식 릴리스의 번호만 묻고, 새것이면 설정 쪽에 작게 알린다. 내려받기와 설치는 하지 않는다.
//!
//! - [`Updates`]: 언제 물을지, 무엇을 보일지. 시계와 저장소만 쓰고 네트워크를 모른다.
//! - [`fetch`]: 실제로 묻는다. 화면 스레드가 아닌 곳에서 부른다. 실패는 모두 같은 `None`이다(조용히 넘어가고 다음 날 다시).

use takt_core::{Now, APP_NAME, APP_REPO};
use takt_platform::https::{self, Limits, Site};
use takt_store::Store;

const API_HOST: &str = "api.github.com";
const HOUR_MS: i64 = 3_600_000;
/// 저절로 묻는 간격. 실패해도 같다.
pub const EVERY_MS: i64 = 24 * HOUR_MS;
/// 켠 뒤 처음 묻기까지. 기동과 다른 앱의 접속이 몰리는 때를 피한다.
pub const FIRST_DELAY_MS: i64 = 3 * 60_000;
/// 릴리스 설명은 12만 자까지 쓸 수 있어 넉넉히 둔다.
const LIMITS: Limits = Limits { step: std::time::Duration::from_secs(8), total: std::time::Duration::from_secs(20), body: 1 << 20 };
/// 저장소 이름이 바뀌면 GitHub이 새 주소로 한 번 넘긴다.
const MAX_HOPS: usize = 2;

const K_CHECKED_AT: &str = "update.checked_at";
const K_LATEST: &str = "update.latest";
const K_SKIPPED: &str = "update.skipped";

/// 정식 릴리스의 번호. 태그가 `v1.2.3` 또는 `1.2.3`일 때만 만들어진다.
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

    /// 지금 돌고 있는 버전.
    pub fn current() -> Release {
        Release::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml의 버전은 1.2.3 꼴")
    }

    /// 화면에 보이는 번호(`1.2.3`).
    pub fn number(&self) -> String {
        let [a, b, c] = self.num;
        format!("{}.{}.{}", a, b, c)
    }

    fn tag(&self) -> String {
        format!("{}{}", if self.v { "v" } else { "" }, self.number())
    }

    /// 릴리스 페이지. 응답에 든 주소를 쓰지 않고 정해진 저장소와 확인한 번호로 만든다.
    pub fn page_url(&self) -> String {
        format!("https://github.com/{}/releases/tag/{}", APP_REPO, self.tag())
    }
}

/// 다음에 할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// 꺼져 있거나 묻는 중이다.
    Idle,
    /// 이만큼 뒤에 다시 본다.
    Wait(i64),
    /// 지금 묻는다. 끝나면 [`Updates::finish`].
    Start,
}

/// "지금 확인"의 진행.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Manual {
    #[default]
    None,
    Checking,
    /// 새 버전이 없다.
    UpToDate,
    Failed,
}

/// 설정 화면에 보일 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct UpdateView {
    /// 알릴 새 버전.
    pub found: Option<Release>,
    pub manual: Manual,
}

pub struct Updates {
    /// 이 실행이 물을 수 있는지(시험·시연 실행이면 거짓: 설정도 보이지 않는다).
    known: bool,
    opened_mono: i64,
    first_delay: i64,
    checked_at: Option<i64>,
    latest: Option<Release>,
    skipped: Option<Release>,
    /// 지금 알리고 있는 버전. 집중하는 동안에는 새로 정하지 않는다.
    shown: Option<Release>,
    manual: Manual,
    /// "지금 확인"을 눌렀고 아직 묻지 않았다.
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

    /// 저장 파일이 바뀌었다(백업에서 되살림). 묻는 중인 것은 그대로 이어진다.
    pub fn reload(&mut self, store: &Store, now: Now) {
        let fresh = Updates::load(store, now);
        *self = Updates { known: self.known, opened_mono: self.opened_mono, first_delay: self.first_delay, busy: self.busy, ..fresh };
    }

    /// 이 실행이 물을 수 있는지.
    pub fn known(&self) -> bool {
        self.known
    }

    /// 지금 알리고 있는 새 버전([`Updates::view`]가 정한다).
    pub fn shown(&self) -> Option<Release> {
        self.shown
    }

    /// 이 실행에서 물을 수 있게 한다.
    pub fn enable(&mut self, first_delay: i64) {
        self.known = true;
        self.first_delay = first_delay;
    }

    /// 지금 물을 때인지. [`Next::Start`]를 돌려주면 물은 때를 먼저 적어 둔다: 도중에 꺼지거나 실패해도 하루에 한 번을 넘기지 않는다.
    pub fn next(&mut self, on: bool, store: &Store, now: Now) -> Next {
        if !self.known || !on || self.busy {
            return Next::Idle;
        }
        if !self.wanted {
            let first = self.opened_mono + self.first_delay - now.mono_ms;
            // PC 시각이 뒤로 많이 돌아갔으면(적힌 때가 앞날이면) 기다리지 않는다.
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

    /// 물은 결과. `None`은 실패(까닭을 가리지 않는다).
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
            // 직접 물었으니 건너뛴 버전이어도, 집중하는 중이어도 답을 보인다.
            Some(r) => {
                self.set_skipped(store, None);
                self.shown = Some(r);
            }
        }
    }

    /// "지금 확인". 꺼져 있으면 아무 일도 하지 않는다.
    pub fn check_now(&mut self, on: bool) {
        if self.known && on && self.manual != Manual::Checking {
            self.manual = Manual::Checking;
            self.wanted = !self.busy; // 저절로 묻는 중이면 그 답을 쓴다
        }
    }

    /// 지금 알리는 버전을 건너뛴다. 더 새로운 버전은 다시 알린다.
    pub fn skip(&mut self, store: &Store) {
        if let Some(r) = self.shown.take() {
            self.set_skipped(store, Some(r));
        }
    }

    fn set_skipped(&mut self, store: &Store, r: Option<Release>) {
        self.skipped = r;
        let _ = store.set_setting(K_SKIPPED, &r.map(|r| r.tag()).unwrap_or_default());
    }

    /// 확인을 껐다: 기다리던 것과 답을 잊는다.
    pub fn turned_off(&mut self) {
        self.wanted = false;
        self.manual = Manual::None;
    }

    /// 화면을 옮기면 지난 "지금 확인"의 답은 거둔다.
    pub fn forget_answer(&mut self) {
        if self.manual != Manual::Checking {
            self.manual = Manual::None;
        }
    }

    /// 보일 것. `focusing`이면 이미 보이던 것만 그대로 두고 새로 보이지 않는다.
    pub fn view(&mut self, on: bool, focusing: bool) -> Option<UpdateView> {
        let news = self.latest.filter(|r| on && r.num > Release::current().num && self.skipped.is_none_or(|s| s.num != r.num));
        if news.is_none() || !focusing {
            self.shown = news;
        }
        self.known.then_some(UpdateView { found: self.shown, manual: self.manual })
    }
}

/// 물어볼 서버. 시험·시연 실행(`--data`)은 GitHub에 묻지 않는다.
pub fn site(other_data: bool) -> Option<Site> {
    #[cfg(feature = "update-test")]
    if let Ok(u) = std::env::var("TAKT_UPDATE_URL") {
        return Site::parse(&u);
    }
    (!other_data).then(|| Site::https(API_HOST))
}

/// 켠 뒤 처음 묻기까지.
pub fn first_delay_ms() -> i64 {
    #[cfg(feature = "update-test")]
    if let Some(ms) = std::env::var("TAKT_UPDATE_DELAY_MS").ok().and_then(|v| v.parse().ok()) {
        return ms;
    }
    FIRST_DELAY_MS
}

/// 릴리스 페이지를 기본 브라우저로 연다.
pub fn open_page(r: &Release) -> std::io::Result<()> {
    #[cfg(feature = "update-test")]
    if let Some(p) = std::env::var_os("TAKT_UPDATE_OPEN") {
        return std::fs::write(p, r.page_url());
    }
    takt_platform::open_url(&r.page_url())
}

/// 최신 정식 릴리스의 번호. 실패하거나, 답이 이상하거나, `go`가 거짓이 되면 `None`. 길면 1분쯤 걸린다.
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

/// 넘어가라는 주소가 같은 서버의 저장소 API일 때만 그 경로. 이름을 바꾼 저장소는 `/repositories/<번호>/…`로 넘어온다.
fn same_place<'a>(site: &Site, to: &'a str) -> Option<&'a str> {
    let path = to.strip_prefix(&site.origin())?;
    let ok = (path.starts_with("/repositories/") || path.starts_with("/repos/")) && path.bytes().all(|b| b.is_ascii_graphic());
    ok.then_some(path)
}

/// 답에서 번호만 꺼낸다. 미리보기판과 초안은 GitHub이 빼고 주지만 여기서도 거른다.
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
        assert_eq!(read("[".repeat(1 << 20).as_bytes()), None, "깊이 겹친 답에도 죽지 않는다");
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
        assert_eq!(site(true), None, "시험·시연 실행은 묻지 않는다");
        let (owner, name) = APP_REPO.split_once('/').unwrap();
        for s in [owner, name] {
            assert!(!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)), "{}", APP_REPO);
        }
        assert_eq!(fetch(&Site::https(API_HOST), &|| false), None, "멈추라면 보내지 않는다");
    }
}
