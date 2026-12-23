# Do not disturb during a focus session

With the setting **Do not disturb while focusing**, Windows' Do not disturb is on while a focus session runs, so that notifications from other programs do not pop up. It is **off by default** and marked experimental. This document covers when it changes, how, and what it cannot do.

- Decisions: D-29, P-105, P-106 and P-111 in [decisions.md](decisions.md). No new crate was needed.
- Code: `crates/platform/src/dnd.rs`. What the timer wants is `Controller::dnd_want`.

## When it changes

| Moment | What happens |
|---|---|
| A focus session starts or is resumed | If Do not disturb is off, it is turned on (**priority only**: what the user allowed as priority in Windows still comes through) |
| Paused, reset, finished, a break, sleep, shutdown, quit, the setting turned off | It is turned off again, if this app turned it on and nobody changed it since |
| It was already on when the session started | Nothing, neither at the start nor at the end |
| The user changes it during the session | It stays as the user left it, and is not turned on again after a pause in the same session |
| The app died while it was on | The next start of the app turns it off |

After every change the app reads the state back. If a call fails, or the state did not change, Settings shows that it does not work on this version of Windows. The timer is not affected.

## How

Windows has no public interface for this. The app uses the COM object `QuietHoursSettings`, which the Windows notification settings use themselves. It reads and sets the name of the active profile: `Microsoft.QuietHoursProfile.Unrestricted` (off), `PriorityOnly` and `AlarmsOnly`. It needs no administrator rights. The app writes no registry values, restarts no service and touches no other setting.

Microsoft does not document this object, so a Windows update may change or remove it. That is why the feature is experimental.

- **Marker.** Before turning it on, the app writes `dnd-turned-on-by-app.txt` in the data folder with the profile to go back to, and waits until it is on the disk. The file is deleted once the profile is back. If the profile is not the one the app set, the user chose it, and only the file is deleted.
- **Thread.** A call goes to another Windows process and may block, so all calls are made on a thread of their own. It is started only when the setting is on or a marker was left behind. Sleep, shutdown and quit wait up to a second for it. If that is not enough, the marker is still there and the next start does the rest.

## What it cannot do

- If the app stops unexpectedly and is not opened again, Do not disturb stays on. It can be turned off in the Windows notification center.
- If the user turns it off **and on again** during a session, the app cannot tell this from its own change, and turns it off at the end.
- Programs that draw their own pop-up windows and do not use Windows notifications are not affected by Do not disturb.

The first two are also in the description under the setting.

## How it is tested

| Test | What it covers |
|---|---|
| `crates/platform/tests/dnd.rs` | Every row of the table above, failures, and the marker, against a fake Windows |
| `crates/app/tests/controller.rs` | What the timer wants in each state |
| `tools/test_dnd_key_menu.py` | The real app with a text file standing in for Windows (`TAKT_DND`), including sleep notifications and killing the process |

These tests do not change the setting of the PC. The object itself was tried by hand on Windows 11 24H2 (build 26100).

## Not verified

- Which messenger apps are kept quiet.
- Other builds of Windows 11.
