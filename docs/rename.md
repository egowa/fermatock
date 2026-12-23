# Renaming the app and carrying over data

The app was called Takt before it became **Fermatock** (D-27). The name may change again, so the project is set up so that a rename takes one command and a few manual steps, and so that the user's tasks and history follow the new name. This document covers how to rename, how the old data folder is carried over on the first run, how the old and the new app are kept from running together, what happens to the start-with-Windows entry and the installed copy, and where the old name remains on purpose.

- Decisions: D-27 and P-92 to P-96 in [decisions.md](decisions.md). No new crate was needed.
- Code: the copy is `crates/app/src/import.rs`, the order of steps at startup is in `crates/app/src/main.rs`, the autostart entry is `take_over` in `crates/platform/src/autostart.rs`, and the installer is `installer/setup.iss`.

## How to rename

1. From the repository root, run `py -3 tools\set_name.py <NewName> --id <NewName> --repo <owner/repository>`. The name may contain only letters and digits. The tool changes the four values in `.cargo/config.toml` (`APP_NAME`, `APP_ID`, `APP_OLD_IDS`, `APP_REPO`), the name of the executable, the user guides, the READMEs, the heading of the license list, and the executable name wherever tools and other tracked files mention it. The current `APP_ID` is put at the front of `APP_OLD_IDS`.
2. By hand: the note in the READMEs on how the name is read, and the README screenshots, which show the name in the title bar (`tools\shots_lang.py`, see [translating.md](translating.md)).
3. Rename the GitHub repository (see [update-notice.md](update-notice.md)) and the application name in the Discord developer portal (see [discord-presence.md](discord-presence.md)).
4. Test: `cargo test`, `tools\test_install.py`, and `tools\test_rename.py` with an executable that was built before the rename.

To keep `APP_ID`, which names the data folder and the start-with-Windows entry, leave out `--id`. Then there is nothing to carry over.

Places where the name is not shown to the user are written without the name, so that they need no change at the next rename: comments and the descriptions in test tools say "the app", and the installer script reads the name from the executable.

## Carrying over on the first run

If the new folder (`%APPDATA%\<APP_ID>`) does not exist or is empty, and an old folder contains a database file, the whole old folder is copied and used from then on. **Nothing is written to the old folder** (P-92).

1. If the app with the old name is running, it is asked to quit normally. A session in progress is saved as paused. If the old app has not ended within 15 seconds, the new app says so and does not start.
2. The database file (`takt.db`) and its `-wal` file are copied while held open so that no other program can write to them. If a program is already writing to them, the new app says so and does not start. The original is not opened with SQLite, because opening and closing it would merge the `-wal` file into the main file and so change the original. The `-shm` file is left out; SQLite recreates it.
3. If there is not enough free space (the total size plus 16 MB), the copy does not begin.
4. Everything is copied to `<new folder>.importing` and flushed to disk, and then that folder is renamed in one step. If the copy fails midway or the PC loses power, the new folder does not exist, so the next start begins again from the beginning.
5. The first window shows, once, a notice that the tasks and history were carried over and where the old folder is.

| Case | What happens |
|---|---|
| The new folder contains anything at all | The new folder is used. Nothing is copied again or merged (P-93) |
| There is no old folder, or no database file in it | The app starts fresh |
| The old database file is damaged | It is copied as it is. The usual handling of a damaged file (quarantine, then restoring from a backup) then happens in the new folder |
| The copy fails, space is short, or a file is in use | The app gives the reason and does not start. Starting with empty data would mean the old data could not be carried over later |
| There are several old names | The first folder that has a database file, going through `APP_OLD_IDS` from the front (the most recent name) |
| A run with `--data` | Neither the old folder nor the old app is looked at |

## Keeping the two apps from running together

While it runs, the new app also holds the single-instance marker and the command pipe of the old name (P-94). If the old app is started during that time, it finds that "it is already running" and exits, and the new app's window comes to the front. The marker name is derived from the path of the database file, and its prefix (`Takt.`) is not changed; that is what lets the new app and the old one understand each other.

What this cannot prevent: **if the old app is started while the new app is not running**, it records to the old folder. When the new app starts, it makes the old app quit, but the records made in the meantime are not merged. The new installer removes the old executable, so this only happens when a copy of the old executable was kept somewhere else.

## Autostart and the installed copy

- A start-with-Windows entry under the old name is replaced with an entry for the new app. This happens during installation and when the app starts. An entry that was disabled in Task Manager is removed without enabling the new one. An entry of some other program that merely has the same name is left alone, because its command does not end in `\<old name>.exe" --tray`.
- The installer's application ID (`AppGuid`) stays the same across renames (P-95). If a copy installed under the old name exists, the installer makes it quit, installs into the new folder, and only **then** deletes the old executable, user guides, uninstaller and shortcuts. The old folder is removed only if it is empty. If there was a desktop shortcut, it is created again under the new name.
- An old icon that the user pinned to the taskbar or to Start is managed by Windows and cannot be moved. It has to be pinned again.
- To go back to the old name, install the old installer again. The data in the old folder is still as it was when it was carried over.

## Where Takt remains

| Place | Reason |
|---|---|
| The database file `takt.db` and the backups `takt-YYYY-MM-DD.db` | If the file were renamed, the folder could not be moved by a plain copy, and everything that looks for backups would have to know both names. It stays even if the app is renamed again (P-96) |
| The crates `takt-*`, the developer tool `takt-cli`, the environment variables `TAKT_*`, the names of threads and hidden windows, the single-instance marker | Internal names that never appear in the interface. The marker has to match the old app (see "Keeping the two apps from running together") |
| `APP_OLD_IDS` | The old names to carry over from |
| Older entries in [decisions.md](decisions.md) | They record what was decided at the time. Where they say `%APPDATA%\Takt`, the folder is now `%APPDATA%\Fermatock` |

## How it is tested

- `crates/app/tests/import.rs`: the whole folder is copied, including the `-wal` file, and the original stays byte for byte the same; the new folder already has content, is empty, or there is no old database file; several old names; not enough space; a file in use; a failure in the middle of the copy; leftovers of an interrupted copy.
- `crates/platform/tests/autostart_floating.rs`: moving the autostart entry from the old name.
- `tools/test_rename.py`, app part: made-up data created by an executable built before the rename is carried over by the new executable; starting the two apps in turn; carrying over after the old app was killed; the three cases in which the app must not start (the old app cannot be closed, the file is in use, the disk is short of space); a run with `--data`. Installer part: installing the new installer over one installed under the old name, then uninstalling. The tool starts the apps with `APPDATA` pointing to a temporary folder, so it never looks at the user's own data.

Not verified:

- A copy interrupted by the PC really losing power. A leftover `.importing` folder stands in for it.
- A disk that is really full. A file larger than the free space stands in for it.
