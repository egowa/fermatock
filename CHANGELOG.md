# Changelog

All notable changes to Fermatock are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-23

The first public release. Version 0.1.0 was used for builds before the project was published.

### Added

- Focus, short break and long break sessions of 25, 5 and 15 minutes, with a long break after four focus sessions. All of them can be changed, and the current session can be made shorter or longer on its own.
- Tasks are optional. A session can be started without one and assigned to a task later in History.
- Only finished sessions are recorded. Time while the PC sleeps or is shut down is not counted, and the session is paused where it was.
- The timer keeps running in the tray after the window is closed. A small floating timer can stay on top of other windows.
- Every screen can be used from the keyboard alone, with standard keys and optional Vim-style keys, and with a command palette for commands such as `:timer 5`.
- Light and dark themes, and a custom color for each mode.
- Notification sounds when a session ends, and a click sound on Start and Reset.
- Optional Discord status that shows the current mode, the number of finished focus sessions and the time left. Off by default. Task names and history are never sent.
- A quiet notice when a new version is available. The app asks GitHub for the latest release number about once a day, never downloads or installs anything, and can be told not to check.
- Five interface languages: English, Korean, Japanese, Simplified Chinese and Traditional Chinese. The installer and the user guide come in the same five.
- An installer that needs no administrator rights and keeps your data when the app is uninstalled.
- Data from the earlier name of the app, Takt, is carried over on first run.

[Unreleased]: https://github.com/egowa/fermatock/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/egowa/fermatock/releases/tag/v0.2.0
