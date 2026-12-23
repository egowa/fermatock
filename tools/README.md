# Tools

Scripts for building a release, testing the real executable, taking screenshots and measuring performance. They need Python 3 on Windows. The screenshot tools also need Pillow (`py -3 -m pip install pillow`).

Run them from the repository root. `<exe>` is the path to `fermatock.exe`, usually `target\release\fermatock.exe`.

Every tool starts its own copy of the app with a temporary data folder and closes only what it started. Your installed app, your tasks and history, and your autostart setting are not touched. Unless noted, a tool sends window messages only to the app's own windows, so it does not move your mouse or type on your keyboard, and you can keep using the PC while it runs.

## Build and release

| Tool | What it does |
|---|---|
| `release.py` | Builds the release executable with local source paths removed, and fails if a path of this PC or the test-only update feature is left in the file. Use this, not a plain `cargo build --release`, for anything you distribute. |
| `licenses.py installer\licenses.txt` | Regenerates the list of third-party licenses. Run it after adding, removing or upgrading a crate. |
| `set_name.py <new name> [--id <data folder name>] [--repo <owner/name>]` | Renames the app in the configuration, the installer and the READMEs. See [docs/rename.md](../docs/rename.md). |

To build the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `ISCC.exe installer\setup.iss`. The result is `dist\Fermatock-Setup-<version>.exe`.

## Tests

| Tool | What it checks |
|---|---|
| `test_system.py <exe> [results.json]` | Window, tray, single instance, sleep and shutdown notifications, quit and restore. |
| `test_keyboard.py <exe> <results.json>` | Every screen can be used from the keyboard alone, with standard keys and Vim keys. |
| `test_mouse_messages.py <exe> <results.json> <screenshot folder>` | One pass through the app using only the mouse, sent as window messages. |
| `test_mouse.py <exe> <results.json> <screenshot folder>` | The same pass with the **real mouse**. Starts only after the PC has been idle for a while and stops as soon as you touch it. |
| `test_ime.py <exe> <results.json> <screenshot folder>` | Typing with Korean, Japanese and Chinese input methods. Uses the **real keyboard**, with the same safeguards. Run it after every Slint upgrade. |
| `test_accessibility.py <exe> <results.json>` | Names and roles that screen readers get through UI Automation. |
| `test_language.py <exe> <results.json> <screenshot folder>` | Changing the language while the app is running, and after a restart. |
| `test_floating.py <exe> <results.json>` | Floating timer, command palette, custom colors, start with Windows (written to a test registry key), second instance. |
| `test_dnd_key_menu.py <exe> <results.json> [screenshot folder]` | Do not disturb (against a stand-in file, not the real setting), the key for every program, the menu of the floating timer. Run it through `hidden.py`. |
| `test_about_recovery.py <exe> <results.json>` | About screen, the arguments the installer uses, restore after the process is killed. |
| `test_motion.py <exe> <screenshot folder> [results.json]` | Animations run and end, by capturing the window in quick succession. |
| `test_color_sync.py <exe> <results.json>` | The window and the title bar show the same color in every frame while the mode changes. |
| `test_discord.py <exe> <results.json> [seconds]` | Discord status, against a fake Discord pipe. Nothing is sent to the real Discord. |
| `test_update.py <exe built with update-test> <results.json> [screenshot folder]` | Update notice, against a fake GitHub server. Needs `cargo build --release -p takt-app --features update-test --target-dir target\update-test`. Never distribute that build. |
| `test_network.py <exe> <results.json> <seconds> [host]` | The app opens no connections, or connections to the given host only. Run other tests at the same time so that every feature is used. |
| `test_install.py <ISCC.exe> <exe> <results.json>` | Install, reinstall and uninstall, with a separate app ID, folder and data folder. |
| `test_rename.py <old exe> <exe> <results.json> [<ISCC.exe> <old setup.iss>]` | Data, autostart and the installed copy are carried over when the app is renamed. |
| `soak.py start <exe> <folder> [hours]` | Leaves two copies running for hours and logs their state every minute. `soak.py report <folder>` and `soak.py stop <folder>` show the result and end the run. |

`real_input.py` holds the helpers and safeguards shared by the two tools that use the real mouse and keyboard.

## Screenshots

| Tool | What it captures |
|---|---|
| `shots_lang.py <exe> <folder> [language ...]` | The README screenshots in each language. |
| `shots_modes.py <exe> <folder>` | Light and dark themes in each of the three modes, plus History, Settings and the keyboard shortcuts screen. |
| `shots_themes.py <exe> <folder>` | Themes, keyboard shortcuts, Settings, the keyboard cursor, the confirmation prompt. |
| `shots_keys.py <exe> <folder>` | Where the keyboard cursor is on each screen. |
| `shots_float.py <exe> <folder>` | Floating timer, command palette, custom colors. |
| `shots_installer.py <ISCC.exe> <exe> <folder>` | The installer's pages in each language, built with a test name and folder. Also reports clipped or overlapping controls. |
| `hidden.py <tool> <arguments ...>` | Runs another tool on a separate, invisible desktop, so that the app's windows never appear on your screen. Works for tools that only capture windows or send window messages. |

## Performance

| Tool | What it measures |
|---|---|
| `perf.py <exe> <results.json> [seconds]` | Startup time, memory and idle CPU in each state. |
| `perf_floating.py <new exe> <old exe> <results.json> [seconds]` | Two executables side by side under the same conditions, with the floating timer on and off. |
| `perf_cold_start.py <exe> <results.json>` | Startup with the file cache dropped, and how often the process wakes up with only the tray icon. |

Targets and reference numbers are in [docs/architecture.md](../docs/architecture.md#performance-targets).

## Shared files

`winproc.py` has the process, window and measurement helpers the tools share. `uia.ps1`, `uia-dump.ps1` and `uia-states.ps1` read the app's accessibility tree through UI Automation. Results written to `tools/results/` are ignored by git.
