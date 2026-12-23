# Update notice

The app quietly tells the user when a new version has been released. Downloading and installing are left to the user. **This check is the only time the app uses the network, and when "Check for a new version once a day" is turned off in Settings the app never goes online.** The setting is on by default. This document covers what is sent and shown, how the request is made, when the app asks and when it shows the notice, the safety limits, and what to do when the repository is renamed.

- Decisions: D-26 and P-87 to P-91 in [decisions.md](decisions.md). No new crate was needed.
- Code: when to ask and what to show is `crates/app/src/update.rs`; the single HTTPS request is `crates/platform/src/https.rs`. The repository address is in one place, `APP_REPO` in `.cargo/config.toml`.

## What is sent and what is shown

Once a day the app sends this one request and nothing else:

```
GET /repos/egowa/fermatock/releases/latest HTTP/1.1
Host: api.github.com
User-Agent: Fermatock
Accept: application/vnd.github+json
Connection: Close
```

- No task, no history, no value that identifies the user or the PC, no token and no cookie is sent. The version in use is not sent either.
- **GitHub sees the IP address.** This is true of any website, but it means GitHub can know that the app is used from that address and when it asked. The note under the setting and the README say so. The DNS server also sees the name `api.github.com` when it is looked up.
- On a PC that uses a proxy, the request goes through the proxy as configured in Windows. If automatic proxy detection is on, Windows may make a separate connection on the local network to fetch the proxy configuration. Windows may also contact a certificate authority to check the certificate.

From the answer the app reads only the tag, whether the release is a pre-release, and whether it is a draft. The version number it read is kept in the database file (the setting `update.latest`), so after a restart the notice is shown without asking again.

## Method

| Method | Decision |
|---|---|
| WinHTTP and [`releases/latest`](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) | **Chosen** (P-87). WinHTTP is part of Windows, so no crate is needed, and Windows takes care of the proxy and the certificates. This endpoint leaves out pre-releases and drafts. Without authentication it allows 60 requests an hour per IP address |
| A Rust HTTP crate (ureq, reqwest) | Brings in dozens of crates, down to TLS. Too much for one request |
| Reading the releases web page or the Atom feed | Either not a format promised for machines to read, or mixed with pre-releases |

- `winhttp.dll` is loaded when the app actually asks. The executable's import table still contains no network DLL, and with the check turned off none is loaded into memory. After a check, private memory is about 1.2 MB higher, apparently from the Windows network DLLs, which stay loaded until the app exits.
- The request runs on a thread of its own. The interface and the timer do not wait for it, and quitting does not wait for it to finish.
- The JSON is read with the parser of SQLite, which the app already contains (`takt_store::read_release`).
- GitHub decides which release is "latest" by the date of the commit the release points to, not by the version number. A fix released for an older version can therefore become the latest. The app announces a release only when its number is higher than the running version, so it never announces wrongly, but during that time it does not announce the real newest version either.

## When it asks and when it shows

- The first check is **3 minutes** after the app starts, and the next is due **24 hours** after the last one (P-88). The time of a check is written down **before** the request is sent, so the app asks once a day even if the request fails, the app is closed during it, or the app is started many times a day.
- The reason for a failure makes no difference. No internet, a 404, the rate limit and a strange answer are all passed over silently, and the app tries again the next day.
- When there is a new version, a small dot appears on the Settings button (its tooltip and its name for screen readers become "Settings, new version available"), and the top of Settings shows the version number with **Open release page** and **Skip this version**. There is no window, no notice at the bottom of the window, no sound, no change of keyboard focus and no tray notification.
- News that arrives during a focus session, including a paused one, is shown after that session ends. A notice that was already showing stays.
- A skipped version is not announced again. A newer one is.
- **Check now** asks immediately and shows the answer next to the button: "You're up to date" or "Couldn't check. Try again later." Because the user asked, the answer is shown even for a skipped version and even during a focus session.
- Turning the setting off also removes the notice, and Check now can no longer be pressed. If it is turned off during a request, the next step of the request is not taken and an answer that arrives late is discarded. The connection of a request that was already sent closes after 8 seconds at the latest.

## Safety

- The app asks only `api.github.com`, over HTTPS with TLS 1.2 or later. If the certificate is wrong, the exchange ends before the request is sent.
- Limits: 8 seconds for each step (name lookup, connecting, sending, receiving), 20 seconds for one request (the last step can run slightly over), and 1 MiB for the answer.
- WinHTTP is told not to follow redirects by itself; the app decides. It follows a redirect only to `/repositories/…` or `/repos/…` on the same server (`https://api.github.com`), and at most twice (P-89).
- A version is accepted only in the form `v1.2.3` or `1.2.3`. Anything with more after it (`-beta.1`) is ignored.
- The address that Open release page opens is not taken from the answer. It is built as `https://github.com/<APP_REPO>/releases/tag/<the checked tag>`.
- The app does not download, run or change anything.

## When the repository is renamed

The single line `APP_REPO` decides both the address that is asked and the address that is opened (P-90). `py -3 tools\set_name.py <NewName> --repo <owner/name>` changes this line too (see [rename.md](rename.md)).

Versions that are already installed keep asking under the old name. GitHub redirects API requests for the old name to `https://api.github.com/repositories/<id>/…` ([documentation](https://docs.github.com/en/repositories/creating-and-managing-repositories/renaming-a-repository)), and the redirect rule above allows exactly this. This was confirmed against a renamed public repository: its `releases/latest` answers 301 with `https://api.github.com/repositories/<id>/releases/latest`. GitHub also redirects the web page to the new address. So the notice keeps working in old versions after a rename, with these exceptions:

- **Creating a new repository under the old name breaks the redirect.** Old versions then ask that new repository.
- If the account is renamed and someone else takes the old account name and creates a repository with the same name, old versions ask that person's repository and open its page. After a release has been distributed, do not give up the account name.
- If the repository moves to another host, old versions can no longer announce anything.

## How it is tested

- `crates/app/tests/update.rs` and the unit tests in `crates/app/src/update.rs`: when the app asks, once a day, a PC with a wrong clock, news arriving during a focus session, skipping, Check now, turning the setting off, which tags and answers are accepted, and the redirect rule.
- The unit tests in `crates/platform/src/https.rs`: the content of the request, no cookies and no sign-in, redirects not followed, long, endless, slow and broken answers, and nobody listening.
- `tools/test_update.py` connects the real executable to a fake GitHub on the same PC: many kinds of answer, the flow in the interface, turning the setting off, and an untrusted certificate.
- `tools/test_network.py`: with the check off, no connection and no network DLL; with it on, a connection to the one expected address only.

The way to point the app at a fake server (`TAKT_UPDATE_URL`) exists only in an executable built with the `update-test` feature:

```
cargo build --release -p takt-app --features update-test --target-dir target\update-test
py -3 tools\test_update.py target\update-test\release\fermatock.exe <result.json>
```

**The `update-test` feature must never be in a release build.** `tools/release.py`, which builds the executable for distribution, fails if the executable contains this test path (P-91).

A run with `--data` never asks, and the setting is not shown, so the other tests and tools do not contact GitHub. To watch a real request from the release executable, start it without `--data` and with `APPDATA` set to an empty folder.

## To verify after the first public release

The notice can be seen end to end only once the repository has a real release.

1. Before the first release exists: Check now shows "Couldn't check. Try again later." Without a full release the API answers 404.
2. The first full release: the tag has the form `v0.2.0` and equals the version in `Cargo.toml`. Check now in an older build shows the new version number, and in the new version it shows "You're up to date".
3. Open release page opens the page of that version in the default browser.
4. A pre-release is not announced.
5. If the repository has been renamed, repeat 2 and 3 with an executable built before the rename.

## If this is extended later

The notice could grow into an update that is installed at the press of a button. That would need new decisions on verifying the installer's signature or hash, which addresses a download may come from, rolling back after a failure, and closing the running app. The current code has no provisions for any of this.
