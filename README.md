# Fermatock

English · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md)

*Fermatock* is written the same way in every language. Korean speakers read it 페르마톡, and Japanese speakers フェルマトック.

A focus timer for Windows that makes it easy to start. Open it and press <kbd>Space</kbd>. You don't have to pick a task first.

<img src="docs/images/en-tasks.png" width="300" alt="The main window: a 25-minute focus timer above a short task list"> <img src="docs/images/en-records.png" width="300" alt="The history screen: finished focus sessions and the task each one belongs to"> <img src="docs/images/en-settings.png" width="300" alt="The settings screen: session lengths and automatic start">

The tasks in these pictures are made up.

## What it does

- **Focus, short break, long break.** The defaults are 25, 5 and 15 minutes, with a long break after four focus sessions. You can change all of them, or change just the current session with − and +.
- **Tasks are optional.** Click a task to record a session under it, or start without one and assign it later in History.
- **Only finished sessions count.** A session you reset isn't recorded.
- **Sleep doesn't count.** If your PC sleeps or shuts down, the session is paused where it was.
- **Stays out of the way.** The timer keeps running in the tray after you close the window. A small floating timer can stay on top of other windows. Right-click it to start or pause.
- **Quiet while you focus, if you want it.** The app can turn on Windows do not disturb while a focus session runs and turn it off again when the session stops. This is experimental and off by default.
- **Works from the keyboard,** with standard keys. You can also turn on Vim-style keys.
- **Light and dark themes,** and your own color for each mode.
- **Discord status, if you want it.** Turn it on in Settings to show people on Discord that you're focusing or on a break, and the time left. It's off by default.
- **Tells you about new versions.** A small dot appears next to Settings, but never in the middle of a focus session. You can turn the check off.
- **Five languages.** English, Korean, Japanese, Simplified Chinese and Traditional Chinese. It follows your Windows preferred languages, and you can choose one in Settings.

## Supported systems

Windows 11 (64-bit) only. The installer won't run on Windows 10, and there are no Linux or macOS versions.

## Install

Download `Fermatock-Setup-<version>.exe` from the [latest release](https://github.com/egowa/fermatock/releases/latest) and run it. It installs the app for your account only and doesn't need administrator rights. You can also [build it from source](#build-from-source).

The app isn't code-signed, so you may see these warnings:

- **When you download it,** your browser may block the file or say it isn't commonly downloaded. Choose to keep it in the browser's download list.
- **When you run it,** Windows may show "Windows protected your PC". Select **More info**, then **Run anyway**.

To check your download first, run this in PowerShell and compare the result with the SHA-256 on the release page. Upper and lower case don't matter. If the values differ, don't run the file.

```
Get-FileHash "$HOME\Downloads\Fermatock-Setup-*.exe"
```

## Keyboard shortcuts

| Action | Standard | Vim |
|---|---|---|
| Start, pause, resume | <kbd>Space</kbd> | <kbd>Space</kbd> |
| Reset | <kbd>Ctrl</kbd>+<kbd>R</kbd> | <kbd>r</kbd> |
| Mode: focus / short break / long break | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| Switch area: tasks, unassigned, all history | <kbd>←</kbd> / <kbd>→</kbd> | <kbd>h</kbd> / <kbd>l</kbd> |
| Move between items | <kbd>↑</kbd> / <kbd>↓</kbd> | <kbd>k</kbd> / <kbd>j</kbd> |
| Use or open the item | <kbd>Enter</kbd> | <kbd>Enter</kbd> |
| Add a task | <kbd>Ctrl</kbd>+<kbd>N</kbd> | <kbd>o</kbd> |
| Floating timer on or off | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | <kbd>f</kbd> |
| Commands, such as `:timer 5` | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | <kbd>:</kbd> |
| Show all shortcuts | <kbd>F1</kbd> | <kbd>?</kbd> |

Every screen works without a mouse. Left and right switch areas, and up and down move between items. In History, <kbd>Enter</kbd> lets you choose a task for the record. In Settings, up and down move between settings, and left and right change the value. To answer a confirmation, pick a button with left, right, or <kbd>Tab</kbd> and press <kbd>Enter</kbd>, or press <kbd>Y</kbd> to discard and <kbd>N</kbd> or <kbd>Esc</kbd> to keep going.

The Vim keys are off by default. You can turn them on in Settings. The standard keys always work.

You can also turn on one shortcut that starts and pauses the timer from any program. It is off by default. The first choice is <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>, and you can change it in Settings.

## Your data

Tasks, history and settings are stored only on your PC, in `%APPDATA%\Fermatock`. The app has no account and no analytics, and every feature works without the internet.

The app goes online only to check for a new version. About once a day it asks GitHub for the latest release number. The request carries the app's name and nothing about you, your PC or your tasks, but GitHub can see your IP address, as any website can. If there is a new version, a small dot appears next to Settings. You download and install it yourself. Turn the check off in Settings and the app never goes online.

If you turn on Discord status, the app passes your focus or break status, finished session count and end time to the Discord app on your PC, and Discord shows them to people who can see your activity. Task names and history are never sent.

- `takt.db` is an SQLite file with everything in it (the name comes from an earlier name of the app). `backups` keeps copies from the last three days.
- To move to another PC, quit the app and copy the folder.
- Uninstalling keeps this folder. Delete it yourself if you don't want it.

## Build from source

You need Rust (the MSVC toolchain) and the C++ components of Visual Studio Build Tools.

```
cargo test
cargo build --release
```

The result is `target\release\fermatock.exe`. To make the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `ISCC.exe installer\setup.iss`.

The app is written in Rust, and the interface is made with [Slint](https://slint.dev/). [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build, test and translate it, and [docs/architecture.md](docs/architecture.md) how the code is organized.

## License

[MIT](LICENSE). The libraries it uses have their own licenses, listed in [`installer/licenses.txt`](installer/licenses.txt).

The interface uses Slint under its [royalty-free license](https://slint.dev/legal/royalty-free/), which asks the app to show that it's made with Slint. If you distribute a modified version, keep the Slint badge on the About screen.
