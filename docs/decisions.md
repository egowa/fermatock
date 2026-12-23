# Decisions

This is the list of what was decided for Fermatock and why. `D-xx` decisions are about the product's direction and its major behavior; `P-xx` decisions are implementation details. Code comments and the other documents cite these numbers, so the numbers do not change. A decision that was later replaced stays in the list and names the decision that replaced it.

The rules and the details behind the decisions are in [behavior.md](behavior.md) (behavior rules), [design.md](design.md) (visual design), [keyboard.md](keyboard.md) (using the app with the keyboard only), [translating.md](translating.md) (interface languages and the app name), [do-not-disturb.md](do-not-disturb.md) (Do not disturb during a focus session), [discord-presence.md](discord-presence.md) (Discord status), [update-notice.md](update-notice.md) (update notice), [rename.md](rename.md) (the rename and carrying over data) and [architecture.md](architecture.md) (code structure and measurements).

## Product and behavior

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-01 | How the technology stack is chosen | **Build three prototypes (Slint, Tauri, WPF) and measure them directly under the same conditions**, then decide | Published measurements differ in the app, the machine and the definition of memory, so they cannot be compared with each other | Measure only Slint and Tauri / Settle on one without measuring |
| D-02 | Changing the task while a session is in progress | The whole session is recorded on **the task that is selected at the moment the session completes**. The window shows "This session → task" | The time is not split, so there is no double counting and no implicit allocation, and what the window shows is what gets recorded | Fix the task at the moment the session starts and correct it afterwards |
| D-03 | Resetting the cycle counter | Rules C1 to C6 (see [behavior.md](behavior.md)). The counter goes to 0 when a long break completes or is skipped. **A pause of more than 2 hours after the last finished focus session starts a new cycle** | After a long pause, yesterday's count should not bring up a long break | Reset when the date changes / No automatic reset |
| D-04 | Sleep and abnormal termination | When the PC goes to sleep the session is saved as paused, and **it stays paused after the PC wakes**. While a session is running, a checkpoint is saved **every 30 seconds**; after an abnormal termination at most 30 seconds of progress are lost | Time away from the desk is not counted as focus. The possible loss is clearly bounded without saving every second | Continue automatically from the remaining time after waking |
| D-05 | Default for Vim keys | **Off**. They are turned on in Settings. A database file created while the default was on keeps working as before (a missing `ui.vim` value means on; a new file gets 0 written from the start). Actions that discard something ask for confirmation, and deletion is protected by undo | Someone who does not know Vim should not change their tasks by pressing a letter key by mistake. The standard keys keep working when Vim keys are on | On by default (the value until the app was prepared for public release) |
| D-06 | Quick length adjustment ("just 5 minutes") | **Part of the first version**. In the ready state it changes the length of this session only; the default is unchanged; there are no preset buttons | Lowering the barrier to starting is the core value, so this does not wait for the command palette, which was added later | Postpone it until the `:timer` command, which was added later |
| D-07 | Interface language | **Korean and English** (early builds before the public release were Korean only). The app starts in the system language, and the language is changed in Settings. Japanese, Simplified Chinese and Traditional Chinese were added later; see [translating.md](translating.md) | Once the app is public, people who do not read Korean use it too. The strings were kept together, which made adding a language easy | Korean only / English only |
| D-08 | Fallback signal when the sound was not heard | **Only the shape of the tray icon and its tooltip** change. No window is shown and nothing flashes | It does not interrupt what the user is doing | A setting "show the main window when a session ends" (off by default) |
| D-09 | Deleting session records | **Included**. One record at a time on the History screen, with undo | There has to be a way to clean up a session that ran by mistake | Not included |
| D-10 | Build tools | Rust (MSVC) and the C++ components of Visual Studio Build Tools. .NET SDK 10 only for the WPF prototype | Both Slint and Tauri need the MSVC linker | Without the WPF prototype, the .NET SDK is not needed |

## Technology stack and performance

The measurements are summarized in [architecture.md](architecture.md).

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-11 | Technology stack | **Rust + Slint 1.19 with the software renderer**. The bug that loses Hangul composition (Slint issue #10861) is blocked with workaround code, and the Slint version is pinned (the Hangul tests are run again on every upgrade). The timer and storage core is kept separate from the interface (`crates/core`, `crates/store`, `crates/platform`, `crates/service`) | It has the lowest memory use and idle CPU in the states the app stays in for a long time, and the fastest startup (see [architecture.md](architecture.md)). With the core kept separate, the interface alone can be replaced with Tauri | Tauri 2: the safest for Hangul input and for freedom in the interface, but the heaviest / WPF: in between, and needs the .NET runtime |
| D-12 | Performance targets | The table of targets (warm start 150 ms, 20 MB of private memory when only the tray icon is showing, and so on; see [architecture.md](architecture.md)) is used as the provisional targets | The targets are the prototype measurements plus an allowance for what the full implementation adds. The measurements of the finished app are all within the targets | Figures set without measuring |
| D-13 | What cannot be checked automatically | Real clicks on the tray icon and real Hangul typing (moving keyboard focus during composition; Space and `i` in Korean input mode after Esc) were checked by hand on the prototypes and showed no problems. **One real sleep has not been checked yet** | The shell UI, the input method and the power state can be imitated with window messages only up to a point | |

## Interface

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-14 | Layout of the main window | **One column** (400×660, timer on top, tasks below) | A small window that is easy to keep in a corner of the screen | Two panes (760×470, timer on the left, tasks on the right) |
| D-15 | When the database file is damaged | The quarantine notice has a **"Restore backup (date)"** button. It acts only when pressed, and the current file is kept as well before restoring. Replaces P-25. On the day a file is quarantined, the new empty file is not backed up (P-42) | An automatic restore could silently go back to old data | A notice only |
| D-16 | Discarding a focus session in progress (P-03) | **"Discard this focus session? It won't be recorded." [Discard] [Keep going]**, as one line at the bottom of the window. The timer keeps running while the question is shown | One line tells the user what will be lost | |
| D-17 | Rule C3-(b) when the number of focus sessions per long break is lowered | When lowering the setting leaves the count above it, **rule C3-(b) applies unchanged**: the counter goes to 0 when the next focus session starts (see [behavior.md](behavior.md)) | It is a rare case, and the user can set the count directly by pressing the cycle indicator | Do not set it to 0, and give a long break at the next completion |

## Sound and design

Details: [design.md](design.md).

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-18 | Default notification sound | **"Soft bell"** (`soft`) both when a focus session ends and when a break ends. The timbre is the same, but the end of a focus session plays three descending notes and the end of a break two ascending notes | Four synthesized timbres (Wood, Glass bell, Soft bell, Short beep) were compared by ear | Different timbres for focus and break |
| D-19 | How far Pomofocus is used as a reference | **The feel is a reference; copying is not allowed**: the large timer, a background color per mode, simple cards, raised buttons, a click sound and smooth transitions are taken as a reference, while the logo, the name, the exact colors and the layout are not copied | This gives a state display that is easy to recognize together with a design of its own | Not referring to any visual element at all |
| D-20 | Visual design | **Mode-colored window** (the window background is the mode color: pine green for focus, amber for short break, plum for long break; the timer is large white digits on a dark panel; the Start button is white and raised; tasks are cards). The window layout (D-14) is unchanged | The current mode is visible at a glance | Paper with a colored card (a calm background, with only the timer card in the mode color) |
| D-21 | Click sound for Start and Reset | **A two-part click** (press and latch, like a mechanical switch, synthesized for the app) | The press and the latch are heard separately, as with a mechanical switch | A single tap (one sound, like a wooden button) |

## Floating timer, themes and installation

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-22 | Exchanging themes as JSON | **Not included** | There are only four colors, so copying the `#rrggbb` values by hand is enough | Add it if the app comes to be used on several PCs or themes come to be shared |
| D-23 | Default of the floating timer setting "Show it when minimized or closed" | **Off** | The floating timer is an optional, secondary feature. The behavior that closing the window sends the app to the tray (P-31) should not change without the user being told | On |
| D-24 | Tool that builds the installer | **Inno Setup 6.7.3** | It comes with a Korean interface and an uninstaller, and the script is short | NSIS 3.13 / No installer, only the executable |

## Sharing with other apps

Details: [discord-presence.md](discord-presence.md).

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-25 | Showing the timer status on Discord | **Included, but off by default**. Only the status is handed to the Discord app on this PC, through a pipe. It is reconciled with the local-first principle in this way: the app does not connect to the network for this feature, no account or server is needed, every feature works the same without Discord, and task names and history are not sent. However, once it is on, **Discord** shows that status to other people over the internet, so the user has to turn it on themselves, and the Settings screen states what is shown to whom | People who study together can see when each other is on a break | A shared timer that everyone starts together (needs a server) / A bot / On by default |

## Updates

Details: [update-notice.md](update-notice.md). The rename (D-27) is described in [rename.md](rename.md).

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-26 | Update notice | **Once a day the app asks GitHub for the version number only, and it only notifies. The user downloads and installs. On by default**; when it is off there is no connection at all. This is the only place where the app uses the network | Once the app is public, there has to be a way to learn that a fixed version is out. Asking for the number alone sends nothing, and because the app never replaces its own files, there is no risk that an unsigned app runs the wrong file | Automatic update (needs signing and rollback; could be widened later into an update that the user starts with a click) / No notice |
| D-27 | App name | **Fermatock**. It is written this way in every language, and the data folder and the repository are renamed with it. Existing records are copied on the first start and carried over | Takt is already the name of an app that does the same job and of a registered software trademark. Before the public release is the easiest time to change it | Keep Takt / Keep Takt only as the folder name |
| D-28 | License | **MIT**, with the copyright notice `Copyright (c) 2026 egowa` | It is short and widely used, and it does not conflict with Slint's royalty-free license | Apache-2.0 (a long text, and little difference for a personal app) / GPL-3.0 (Slint would have to be used under its GPL terms instead) |

## Focusing without interruptions

Details: [do-not-disturb.md](do-not-disturb.md) and [keyboard.md](keyboard.md).

| No. | Topic | Decision | Reason | Rejected alternatives |
|---|---|---|---|---|
| D-29 | Do not disturb during a focus session | **Included as an experimental setting, off by default**. On only while a focus session runs, and put back afterwards. The app uses the undocumented Windows object that the notification settings use themselves | Turning it on by hand before every session is the kind of extra step this app tries to remove, and Windows has no public way to do it for the user. It is off by default because it changes something outside the app and may stop working after a Windows update | Only a button that opens the Windows settings (the step stays with the user) / Windows' own focus sessions (a second timer) / Writing the registry values (undocumented as well, and needs the notification service restarted) |
| D-30 | A key that works in every program | **One combination, for start and pause only, off by default** | Starting and pausing are what is needed while another program is in front. Every further key is taken away from all other programs | On by default (it could take a key the user needs elsewhere) / Keys for reset and for switching modes (easy to press by accident, and both can discard a session) |

## Implementation details

| No. | Decision | See | Notes |
|---|---|---|---|
| P-01 | Completion is not a state but a single transaction. The stored states are Ready, Running and Paused | [behavior.md](behavior.md) |  |
| P-02 | The keyboard shortcuts screen is in the first version; the command palette is added later | [behavior.md](behavior.md) |  |
| P-03 | Confirmation is asked only when a focus session in progress would be discarded. A break is left without confirmation (there is no skip button) | [behavior.md](behavior.md) |  |
| P-04 | Custom themes are added later, not in the first version | [behavior.md](behavior.md) |  |
| P-05 | A changed setting does not apply to a session in progress. Lengths are 1 to 180 minutes; focus sessions per long break are 1 to 12 | [behavior.md](behavior.md) |  |
| P-06 | The length of a record is the target length of the session. Totals are computed from the session records | [behavior.md](behavior.md) |  |
| P-07 | `:timer` applies to one session only; Reset keeps the temporary length | [behavior.md](behavior.md) | Implementation: P-65 |
| P-08 | Normal-mode shortcuts go by the physical key (so that they work in Korean input mode) | [behavior.md](behavior.md) | Both the Slint and the Tauri prototype were confirmed to handle Normal-mode keys in Korean input mode. Implementation: the physical key position is taken from the winit window event before Slint sees the key, and if it is still unknown, the Dubeolsik jamo is replaced with the Latin letter on the same key (P-48) |
| P-09 | The cursor and the selection are distinct. Space, Enter and Esc follow context rules. While editing with Vim keys, Esc confirms the edit | [behavior.md](behavior.md) |  |
| P-10 | Additions to the key map (reordering, a standard key for toggling completion, undo, Settings and others) | [behavior.md](behavior.md) | Finalized by P-46 |
| P-11 | Tray: a left click opens the window, the menu includes start and pause, and the tooltip is in minutes | [behavior.md](behavior.md) |  |
| P-12 | Closing the window sends the app to the tray (can be changed in Settings), minimizing goes to the taskbar, a notice is shown once on the first close, and the window title shows the remaining time | [behavior.md](behavior.md) | Implementation: P-31, P-53 |
| P-13 | A second launch brings the existing window to the front | [behavior.md](behavior.md) | Exception: P-69 |
| P-14 | The target is Windows 11 x64, the install is per user, and there is no code signing | [behavior.md](behavior.md) |  |
| P-15 | A single History screen (newest first, with an unassigned filter) is used to assign, change and unassign | [behavior.md](behavior.md) |  |
| P-16 | Notification sounds are built in only, and they are synthesized for the app | [behavior.md](behavior.md) |  |
| P-17 | Data is kept in `%APPDATA%\Takt\`, with three daily backups; a damaged file is quarantined and the user is told | [behavior.md](behavior.md) | The folder is `%APPDATA%\Fermatock\` since the rename (D-27) |
| P-18 | Storage is a single SQLite file, and completion is handled in one transaction |  |  |
| P-19 | Elapsed time is computed with a clock that does not count the time spent asleep |  | Confirmed with the clock API and with tests; implemented as `takt-platform::SystemClock`. For a test with a real sleep, see D-13 |
| P-20 | The safety net that detects sleep does not use the wall clock; it judges by the difference between a monotonic clock that includes sleep (`GetTickCount64`) and the clock that excludes sleep (the threshold is still 30 seconds). A change of the system time is not mistaken for sleep |  |  |
| P-21 | The app does not pause on the Windows shutdown query (`WM_QUERYENDSESSION`); it pauses and saves when the shutdown is confirmed (`WM_ENDSESSION`) |  |  |
| P-22 | Before every action, overdue completions are handled first. The completion time and the automatically started next session are based on the moment the session actually ended |  |  |
| P-23 | Storage schema v1 is fixed: milliseconds as the unit, times as integer UTC milliseconds, and added `override_ms`, `last_completed` and deletion-mark columns |  |  |
| P-24 | Damage is detected by a header check plus `quick_check`. A failed migration and a file from a newer version are not treated as damage: the file is left as it is and an error is reported |  |  |
| P-25 | On damage: quarantine, start fresh and notify only (no automatic restore from a backup) |  | **Superseded by D-15** (restores only when the button is pressed) |
| P-26 | The length adjustment of D-06 also works in the break modes (in the ready state only). It is refused while running or paused. The "from the next focus session" behavior of `:timer` was added later |  | `:timer`: P-65 |
| P-27 | Switching to the mode that is already active does nothing (the session in progress is not discarded) |  |  |
| P-28 | A task title is 1 to 500 characters; estimated sessions are 1 to 99 |  |  |
| P-29 | A failed save is reported as an event, and the session record is kept in memory and inserted again at the next save |  |  |
| P-30 | Undo holds one item, for 10 seconds. A new deletion makes the previous one final. When the time is up the item is really deleted, and deletion marks that were left behind are cleaned up when the app starts |  |  |
| P-31 | The first close (X) does not close the window; it shows a notice inside the window with a [Hide to tray] button. From the second time on, the window goes straight to the tray (settings key `ui.close_hint_shown`). |  |  |
| P-32 | Reordering uses the ↑/↓ buttons on the row (mouse). Drag and drop is not included |  |  |
| P-33 | Clicking a task row selects it as the target of this session, or deselects it. The action buttons of a row (↑ ↓ Edit ×) appear only on the row under the mouse and on the selected row |  |  |
| P-34 | The list of tasks to assign on the History screen also includes completed tasks (marked "(done)"). Deleted tasks are left out |  |  |
| P-35 | The tray tooltip and the status line of the tray menu are in minutes while a session is running (when the window is hidden, the app wakes only every 30 seconds) |  |  |
| P-36 | The tray signal of D-08: when a session ends while the window is hidden, the dot in the middle of the icon turns into a check mark. Opening the window or starting a session turns it back |  |  |
| P-37 | The minimal keys of the first interface: outside a text field Space = start/pause, Enter = add or save, Esc = cancel the edit or leave the text field. The rest was added later |  | Extended by P-46 |
| P-38 | A minimal Settings screen (the three lengths, focus sessions per long break, the two auto-start options). Theme, key map, sound and close behavior were added later |  | Extended by P-49 and P-54 |
| P-39 | The single-instance name is derived from the path of the database file. A test run with a different data folder and the real app do not block each other |  |  |
| P-40 | The dark palette was put in first, and the interface for switching themes was added afterwards |  | Implemented by P-51 |
| P-41 | The length of this session (D-06) is adjusted with − / + buttons on either side of the time, in steps of 1 minute, from 1 to 180 minutes, with a "Use default" button |  |  |
| P-42 | On the day a damaged file is quarantined, no daily backup is made (so that the backup of a new empty file does not push out a good old backup; D-15 depends on this). A change in `takt-service` |  |  |
| P-43 | If, while the confirmation prompt (D-16) is waiting, that focus session ends or becomes a different session, the prompt is withdrawn, and pressing the button late discards nothing |  |  |
| P-44 | `--cmd show/hide/toggle/quit`: only sends a command to the instance of the app that is already running (the same actions as the tray menu). If none is running, it does nothing |  |  |
| P-45 | The logic behind the interface is in `takt-app::controller`, which does not depend on Slint (the interface only sends `Cmd` and draws `View`). It can be used as it is if the interface is replaced with Tauri |  |  |
| P-46 | **The key map is finalized** (P-10). One table (`keymap::BINDINGS`) produces both the key handling and the keyboard shortcuts screen. Changes from the first draft of the key map: (1) the standard keys ←/→ for switching modes work anywhere outside a text field, not in a "mode tabs" context (←/→ are not used anywhere else); (2) the standard key for toggling completion is Ctrl+Enter (the check box inside a row is not a Tab stop); (3) the length of this session uses −/+ with the standard keys too (↑/↓ move in the list, so giving ↑/↓ to the time digits would overlap); (4) History (Ctrl+U, Shift+U) and Settings (Ctrl+, and `,`) go back to the Tasks screen when pressed again; (5) the standard key for the keyboard shortcuts screen is F1, plus a "?" button; (6) collapsing the task list (z, Ctrl+L) is left out, because the collapse feature does not exist yet (see Open items); (7) expanding completed tasks and editing estimated sessions are buttons (Tab, then Space/Enter) |  | The mode keys and the left/right keys were changed by P-97 and P-98 |
| P-47 | Keyboard focus: when the app opens it is on the Start button. Clicking with the mouse does not move keyboard focus (Space keeps controlling the timer). The focus outline appears only after the keyboard has been used. The task list is a single Tab stop (the cursor row); the check box and the buttons inside a row are not Tab stops. When the confirmation prompt appears, keyboard focus is on "Keep going". When a button that was pressed with a key disappears (notice, popup), keyboard focus goes back to the default place |  | Exception: P-74 |
| P-48 | Vim keys in Korean input mode: the winit physical key (KeyA to KeyZ) → if there is none, the Dubeolsik jamo mapping table → the character. A jamo on the Shift layer (such as ㄲ) counts as the key with Shift |  |  |
| P-49 | Settings and the keyboard shortcuts screen use the whole window (the items grew and no longer fit in the lower part of the one-column layout). The layout of the main window (D-14) is unchanged |  |  |
| P-50 | Notification sounds: four timbres synthesized for the app, chosen separately for the end of a focus session and the end of a break. The volume is 0 to 100% (steps of 10%, a square curve, 70% by default). Nothing plays when the sound is off or the volume is 0; the preview plays even when the sound is off; choosing a sound plays it once right away. When several sessions complete in one pass, only the last one plays. Playback uses `PlaySoundW` (winmm is loaded the first time a sound plays). No new crate |  |  |
| P-51 | The default theme is "System". The dark title bar uses the documented `DWMWA_USE_IMMERSIVE_DARK_MODE` plus winit `set_theme`. With "System", the app follows the Windows setting when it changes |  |  |
| P-52 | Color contrast: faint text and secondary text were adjusted to at least 4.5:1 against the background in both light and dark (for example, `faint` in light went from 2.9 to 5.1) |  |  |
| P-53 | The setting "Closing the window quits the app" (off by default). When it is on, X and Alt+F4 are the same as "Quit" in the tray menu (a session in progress is saved as paused) |  |  |
| P-54 | Interface settings are stored as text in the settings table (`ui.theme`, `ui.vim`, `ui.close`, `sound.on`, `sound.volume`, `sound.focus`, `sound.break`). No schema change |  |  |
| P-55 | For tests: `TAKT_SILENT=1` (notification sounds are only counted), and the name of the focused element in the probe. The keyboard test only sends key messages to the app window (`tools/test_keyboard.py`) |  |  |
| P-56 | Click sound: only when the Start, Pause or Resume button or the Reset button in the window is pressed with the mouse or with its key (Space, Ctrl+R, r); it sounds even when a confirmation prompt appears. The tray menu, other buttons and the end of a session are silent. The setting "Click sound on Start and Reset" (`sound.click`, on by default) is separate from the switch for the notification sound, and it shares the volume (silent at 0). When it falls at the same moment as a notification sound, the notification sound is the one that plays. Its peak level is about 6 dB below the notification sound, and it lasts 0.11 seconds. No new crate | [design.md](design.md) |  |
| P-57 | Motion: mode color 0.2 s; a raised button going down 0.07 s (when pressed with a key it stays down for 0.11 s); tabs, switching screens and the notice 0.15 s; Settings and the keyboard shortcuts screen slide in over 0.2 s; a new task 0.18 s; a completed or deleted row collapses over 0.2 s after 0.12 s (the check mark pops in over 0.16 s). Nothing moves continuously while a session is running. Rows do not animate right after the app opens (0.3 s) | [design.md](design.md) |  |
| P-58 | The title bar of the window is in the mode color too (the documented Windows 11 `DWMWA_CAPTION_COLOR` and `DWMWA_TEXT_COLOR`), with white buttons (the dark appearance). On a Windows version that cannot change it, the title bar follows the theme. DWM calls are made outside the app state (in the event loop) | [design.md](design.md) |  |
| P-59 | Text contrast: white text and 88% white text on the mode color, and text on cards, are all at least 4.5:1. Faint text in dark went from #858e97 to #959ea7 (4.9:1 on the background of the selected row) | [design.md](design.md) |  |
| P-60 | Task list model: when one row comes in or goes out, it is inserted or removed in place (only the new row is created and animated; the other rows and keyboard focus stay as they are). A row that goes out stays for 0.34 s while it collapses and is then removed (the same path for mouse and keys) | [design.md](design.md) |  |
| P-61 | Settings and the keyboard shortcuts screen are cards on the mode-color background (8px inset). The row height of the keyboard shortcuts screen went from 20 to 19px so that it still fits on one screen | [design.md](design.md) |  |
| P-62 | Floating timer: 128×48, the remaining time only, in the mode color; a double click opens the main window. It is turned on with `f`, Ctrl+Shift+F, the icon in the main window, the tray or Settings |  |  |
| P-63 | A floating timer that appeared by itself disappears when the main window is opened, and one that the user turned on stays. When the user turns off one that appeared by itself, it does not appear again until the main window has been opened again. It does not appear when the app starts with `--tray` |  |  |
| P-64 | The position of the floating timer is saved in physical pixels. If it does not fit completely inside any monitor, it is pulled into the nearest monitor (placing it over the taskbar is not prevented) |  |  |
| P-65 | `:timer` applies to this session if a focus session is ready, and otherwise to the next focus session, once only (stored in `timer.next_focus_ms`). The default length is not changed |  |  |
| P-66 | `:start` never stops a session, and `:stop` pauses. Abbreviations that match a single command are accepted, and so are commands typed in Korean input mode. Errors are shown inside the palette |  |  |
| P-67 | User colors: three backgrounds plus one accent color. The chosen value is stored as it is, and the contrast is adjusted only when drawing |  |  |
| P-68 | Start with Windows: the HKCU `Run` key, with `--tray`. Whether it is on is read from the registry (so turning it off in Task Manager is reflected too). With `--data` for tests, the setting is hidden |  |  |
| P-69 | Launching again with `--tray` while the app is running does not show the window (a plain launch brings the window to the front, as in P-13) |  |  |
| P-70 | The Settings screen scrolls to follow Tab focus |  |  |
| P-71 | "Add" button: the white overlay in light went from 18% to 10%, and on hover the button gets darker instead of lighter. The minimum contrast for user colors is 4.5 as well (instead of the earlier 3.88) |  |  |
| P-72 | About screen: opened from the tray menu and from the bottom of Settings. This is how section 2(a) of Slint's royalty-free license is met. The user guide and the licenses open files that are next to the executable (the button is hidden when the file is missing) |  |  |
| P-73 | Installation: per account in `%LOCALAPPDATA%\Programs\Takt`; installing and uninstalling do not touch tasks and records. If the app is running, it is shut down cleanly with `--quit-wait`; on uninstall, `--forget-autostart` removes only the registration of this executable |  | The folder is `%LOCALAPPDATA%\Programs\Fermatock` since the rename (D-27) |
| P-74 | When the screen changes (Tasks, History, Settings, About), keyboard focus moves to that screen as well, also when the change was made with the mouse (an exception to P-47) |  |  |
| P-75 | The first public version is 0.2.0, with the tag `v0.2.0`. 0.1.0 was used for several builds before the public release and is not published. The one version in `Cargo.toml` is used by the About screen, the executable and the installer |  |  |
| P-76 | Language: `ui.lang` (`system` by default, `ko`, `en`). The system language is whichever of Korean and English comes first in the Windows preferred languages list; if there is no list, the display language; if it is neither of the two, English. A change takes effect at once in open windows, the tray and notices that are already showing | [translating.md](translating.md) | `ja`, `zh-CN` and `zh-TW` were added later |
| P-77 | The strings of the two languages are written side by side in the same place (`en ? … : …` in `strings.slint`; `tr!`, `pick` and `Msg` in Rust). No translation files and no translation crate are used | [translating.md](translating.md) | `strings.slint` now writes the pair as `t("…", "…")`. The languages added later use translation tables in `crates/core/src/lang/`, still without a translation crate |
| P-78 | Fonts: Malgun Gothic for the Korean interface, Segoe UI for the English interface (the system falls back to another font for Hangul task titles) | [translating.md](translating.md) | The fonts of the languages added later are listed in translating.md |
| P-79 | The app name is in one place, `APP_NAME` in `.cargo/config.toml`. The name of the data folder and of the autostart registration is kept separately as `APP_ID`. `tools/set_name.py` is the tool that changes the documents as well | [translating.md](translating.md) |  |
| P-80 | The installer does not ask for a language; it follows the Windows display language (English if that is not Korean). The user guide is installed in both languages, and the app opens the one that matches its own language | [translating.md](translating.md) | The installer and the user guide now come in five languages; an unsupported display language gives English |
| P-81 | The Discord connection uses the local IPC from the official documentation (`SET_ACTIVITY`) directly. The Social SDK and external crates are not used | [discord-presence.md](discord-presence.md) |  |
| P-82 | Only the mode, whether the session is paused, the number of finished focus sessions and the end time are sent. A paused session is sent without a time; in the ready state, on quit and when the feature is off, the activity is cleared. The number of finished focus sessions is the same number as the cycle indicator in the app | [discord-presence.md](discord-presence.md) |  |
| P-83 | The app sends only when something changes, and never more than 5 times in 20 seconds (when it falls behind, only the last update is sent). It sends again when the end time differs by more than 2 seconds | [discord-presence.md](discord-presence.md) |  |
| P-84 | When Discord is not there, the app looks for it every 15 seconds, and only while there is something to show. The UI thread does not wait for Discord. When the feature is off there is neither a thread nor a connection | [discord-presence.md](discord-presence.md) |  |
| P-85 | The application ID is in one place, `presence.rs` (it is not a secret). If it is left empty, the feature and its setting disappear. A run with `--data` does not use Discord unless it is given a test pipe | [discord-presence.md](discord-presence.md) |  |
| P-86 | The mode color is decided in one place, `fade.rs`, and painted on the body, the title bar and the floating timer within the same screen update, one step at a time in step with Windows composition. It is not blended when the theme changes or when animation effects are turned off. The app does not draw the title bar itself | [design.md](design.md) |  |
| P-87 | The update check asks `releases/latest` at `api.github.com` through WinHTTP. The DLL is loaded only when asking, and there is no new crate. The JSON is read with SQLite, which is already there | [update-notice.md](update-notice.md) |  |
| P-88 | The first check is 3 minutes after the app starts, and then every 24 hours counted from the last check. The time of the check is written down before asking, so a failure or several starts still mean once a day | [update-notice.md](update-notice.md) |  |
| P-89 | Redirects are followed only to the repository API on the same server, and at most twice. The address that is opened is built from `APP_REPO` and the version number that was checked | [update-notice.md](update-notice.md) |  |
| P-90 | The repository address is in one place, `APP_REPO` in `.cargo/config.toml` | [update-notice.md](update-notice.md) |  |
| P-91 | A run with `--data` does not check for updates. The path that runs against a fake server exists only in a build with the `update-test` feature, and `tools/release.py` checks that it is not in the release executable | [update-notice.md](update-notice.md) |  |
| P-92 | The old data folder is copied as a whole, and the original is never written to (it is not even opened with SQLite). Everything is copied into a sibling folder first, and that folder is then renamed in one step. On failure the user is told and the app does not start | [rename.md](rename.md) |  |
| P-93 | If the new folder contains anything at all, nothing is carried over, and the records of the two folders are not merged | [rename.md](rename.md) |  |
| P-94 | The new app also holds the single-instance marker and the pipe of the old name. If the old app is running, it is shut down cleanly; if the old app is started later, the window of the new app appears | [rename.md](rename.md) |  |
| P-95 | The app ID of the installer stays the same when the name changes. After the new version is installed, the old program files and shortcuts are removed by name | [rename.md](rename.md) |  |
| P-96 | The name of the database file (`takt.db`), the crates and the `TAKT_*` environment variables stay as they are, whatever the app is called | [rename.md](rename.md) |  |
| P-97 | One rule for the keys: left/right (h l) move between areas, up/down (k j) between the items inside an area, Enter runs or opens, Esc closes or cancels. The areas are Tasks → Unassigned → All history, and movement stops at the ends. This changes "←/→ switch modes" in P-46 | [keyboard.md](keyboard.md) |  |
| P-98 | The modes are on the digits 1 2 3 (focus, short break, long break). They work with Vim keys off too, and in a text field they are typed as characters | [keyboard.md](keyboard.md) |  |
| P-99 | Confirmation prompt: left/right and Tab move between the buttons, and Enter presses the selected one. Y discards; N and Esc keep going. "Keep going" is selected every time the prompt appears, and no other key is handled until it is answered | [keyboard.md](keyboard.md) |  |
| P-100 | The History screen has a cursor too. Enter opens a list for choosing the task to assign (inside the same window, instead of a popup window). The cursor starts on the task the record is assigned to, or, if there is none, on the task that was assigned most recently | [keyboard.md](keyboard.md) |  |
| P-101 | In Settings every item is one cursor position (and one Tab stop). Up/down move between items, left/right change the value, Enter and Space switch on and off and press buttons. A change is saved at once | [keyboard.md](keyboard.md) |  |
| P-102 | While Settings, the About screen or the keyboard shortcuts screen covers the timer, the Reset key and the mode keys are not handled | [keyboard.md](keyboard.md) |  |
| P-103 | The "Show completed tasks" button is one cursor position in the task list. The keyboard shortcuts screen and the About screen are scrolled with the up/down keys | [keyboard.md](keyboard.md) |  |
| P-104 | The test probe has `keys` (the History cursor, the list for choosing a task, the Settings cursor, the button selected in the prompt). For every screen, "it can be finished without the mouse" is recorded in `keyboard_only.rs` and `tools/test_keyboard.py` | [keyboard.md](keyboard.md) |  |
| P-105 | Before turning Do not disturb on, the app writes a marker file with the profile to go back to, and deletes it afterwards. A marker found at startup means the last run died, and the profile is put back. It is a file and not a database value, so restoring a backup cannot bring back an old marker | [do-not-disturb.md](do-not-disturb.md) |  |
| P-106 | If Do not disturb was already on, the app changes nothing. If the user changes it during a session, it stays that way and the app leaves it alone for the rest of that session | [do-not-disturb.md](do-not-disturb.md) |  |
| P-107 | The key for every program is `Ctrl+Alt+Shift+Space` at first. Space is the start key in the window too, and Windows and common programs leave the combination of all three modifiers with Space free. `Ctrl+Alt+Space` is used by several launchers and assistants, `Ctrl+Shift+Space` by code editors and Excel, `Alt+Space` by the window menu | [keyboard.md](keyboard.md) |  |
| P-108 | A combination needs at least two of Ctrl, Alt and Shift, so that common keys such as Ctrl+C cannot be taken away. No Windows key (Windows keeps those) and no F12 (reserved for debuggers). It is chosen by pressing it, and the letter is the one of the current keyboard layout | [keyboard.md](keyboard.md) |  |
| P-109 | The floating timer opens a menu on a right-click: start or pause, open window, hide. A single left click stays without effect. It is a normal Windows menu on a thread of its own, because the menu blocks its thread until it closes and the timer must go on | [behavior.md](behavior.md) |  |
| P-110 | Place in Settings: Do not disturb is at the end of **Timer**, because it follows focus sessions like the automatic start above it. The key for every program is in **Window and keys** right below the Vim keys, and its combination is shown only while the key is on. No new section, since each would hold one row |  |  |
| P-111 | A run with `--data` has no Do not disturb setting unless `TAKT_DND` names a stand-in file, so that tests do not change the user's Windows | [do-not-disturb.md](do-not-disturb.md) |  |

## Open items

| Item | Status |
|---|---|
| Collapsing and expanding the whole task list | Not there yet. The keys z and Ctrl+L are kept free |
| One real sleep (D-13), one real reboot | Not checked |
| Public release | Decided: the app is released without code signing (P-14), and the first version is 0.2.0 (P-75). How to get past the warning and how to check the SHA-256 are in the README. Remaining: confirm the app name registered on the Discord developer page (see [discord-presence.md](discord-presence.md)), and check the first release (see [update-notice.md](update-notice.md)) |
