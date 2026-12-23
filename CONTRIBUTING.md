# Contributing to Fermatock

Thank you for taking the time to help. Bug reports, translations, and code are all welcome.

- **Found a bug or have an idea?** Open an [issue](https://github.com/egowa/fermatock/issues). For a bug, say which Windows version and which app version you use (Settings → About).
- **Want to fix a translation or add a language?** See [docs/translating.md](docs/translating.md). You can also open an issue with the corrected wording.
- **Want to change the code?** For anything larger than a small fix, open an issue first so that we can agree on the direction before you spend time on it.
- **Found a security problem?** Please do not open a public issue. See [SECURITY.md](SECURITY.md).

## Build

You need:

- Windows 11 (64-bit)
- [Rust](https://rustup.rs/) with the MSVC toolchain. `rust-toolchain.toml` selects the exact version, and rustup installs it on the first build.
- The C++ build tools of Visual Studio Build Tools
- Python 3, only for the scripts in `tools/`
- [Inno Setup 6](https://jrsoftware.org/isinfo.php), only to build the installer

```
cargo test
cargo run -p takt-app -- --data %TEMP%\fermatock-dev --demo
```

`--data` makes the app use a separate data folder, so a development build never touches your real tasks and history. `--demo` fills an empty folder with sample tasks.

The first build compiles several hundred crates and takes a few minutes. After the crates are downloaded once, builds also work with `--offline`.

## Before you open a pull request

Run what CI runs:

```
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
py -3 tools\release.py
```

`tools\release.py` builds the release executable and checks that no path of your PC is left inside it.

Depending on what you changed, also run the matching tool against the release executable. Most tools send messages only to the app's own window and use a temporary data folder, so you can keep working while they run. The full list is in [tools/README.md](tools/README.md).

| You changed | Run |
|---|---|
| Keys or keyboard focus | `py -3 tools\test_keyboard.py target\release\fermatock.exe tools\results\keyboard.json` |
| Anything in the interface | `py -3 tools\test_mouse_messages.py target\release\fermatock.exe tools\results\mouse.json tools\results\mouse` and `py -3 tools\test_accessibility.py target\release\fermatock.exe tools\results\accessibility.json` |
| Tray, window, single instance, sleep and shutdown handling | `py -3 tools\test_system.py target\release\fermatock.exe tools\results\system.json` |
| Text input, or the Slint version | `py -3 tools\test_ime.py target\release\fermatock.exe tools\results\ime.json tools\results\ime` (types on the real keyboard, so it waits until you leave the PC alone) |
| The installer | `py -3 tools\test_install.py <ISCC.exe> target\release\fermatock.exe tools\results\install.json` |
| Anything that could open a network connection | `py -3 tools\test_network.py target\release\fermatock.exe tools\results\network.json 60` |

In the pull request, say what changed, why, and how you checked it. Add a line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased" if users will notice the change.

## How the code is organized

Start with [docs/architecture.md](docs/architecture.md). In short:

- `crates/core` holds the timer rules as pure functions. A rule change starts here, with a test in `crates/core/tests`.
- `crates/app/src/controller.rs` holds everything the interface does, without the interface. It is tested in `crates/app/tests` with a manual clock.
- `crates/app/ui` only draws.

A few things to keep in mind:

- **Interface text.** Korean and English are written side by side where the text is used, `tr!("한국어", "English")` in Rust and `t("한국어", "English")` in `ui/strings.slint`. Other languages are one table each in `crates/core/src/lang/`. `cargo test` fails if a table is missing a string or has one that is no longer used.
- **Keys.** All key bindings come from one table in `crates/app/src/keymap.rs`. The key help screen is generated from it. If you change a key, update [docs/keyboard.md](docs/keyboard.md), the tables in the READMEs, and the user guides in `installer/`.
- **Behavior.** The rules are written down in [docs/behavior.md](docs/behavior.md), and the reasons in [docs/decisions.md](docs/decisions.md). Comments cite decisions by number, such as `D-04` or `P-46`. If you change a rule, change the document in the same pull request.
- **Privacy.** The app has no account and no analytics. It goes online only for the update check, which can be turned off. A change that sends anything anywhere needs a very good reason and a setting.
- **Dependencies.** Crate versions are pinned, and new crates are added reluctantly. Windows APIs are called directly. If you add or upgrade a crate, regenerate the license list with `py -3 tools\licenses.py installer\licenses.txt`. The Slint version is pinned because of a workaround for Korean input; see the comment in `Cargo.toml`.
- **Comments** are in English and explain why, not what.

## Commit messages

Write the subject as a short English sentence that starts with a verb and says what the commit does, without a prefix such as `feat:` and without a period:

```
Fix commands to a running instance occasionally being lost

If the sender wrote and disconnected before the receiver started waiting
on the pipe, Windows returned ERROR_NO_DATA and the command was dropped.
The data is still in the pipe, so read it.
```

Use the body for the reason and for anything a reader of the diff could not guess. Wrap it at about 72 characters.

## AI assistance

Fermatock is developed with the help of Claude, Anthropic's AI model, through Claude Code. Contributions written with AI tools are welcome on the same terms as any other: you have read the change, you have run it, and you can explain it.

## License

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE), like the rest of the project.
