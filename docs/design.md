# Visual design

This document describes how the window looks, sounds and moves: the mode-colored window, the raised buttons, the button click sound, motion, the title bar color and how it fades together with the window body, and text contrast. The aim is that the current mode can be seen at a glance and that pressing a button can be both seen and heard.

- Decisions: D-19 to D-21, P-56 to P-61, P-71 and P-86 in [decisions.md](decisions.md). None of this needed a new crate.
- The general feel of Pomofocus (a large timer, a background color per mode, raised buttons, a click sound) was used as a reference. Nothing that is particular to it was copied (D-19).
- What each key does is described in [keyboard.md](keyboard.md); what the timer does is in [behavior.md](behavior.md).

## Window and colors

The window background is the color of the current mode, and the title bar has the same color (D-20).

| Mode | Light theme | Dark theme |
|---|---|---|
| Focus | pine green `#2f6b5b` | `#17302a` |
| Short break | amber `#84601f` | `#33280f` |
| Long break | plum `#674c7d` | `#2a2135` |

The dark theme uses the same hue, much darker. These are the defaults; the Colors section of Settings lets the user replace them (see "Text contrast" below).

- The layout is one column of 400×660 (D-14): the timer on top, Tasks and History below. Settings and the keyboard shortcuts screen take the whole window (P-49). They are drawn as a card on the mode-colored background and slide in from the right (P-61).
- The timer is drawn in white digits, 84 px, weight 600, on a panel that is slightly darker than the background.
- Colors and motion durations are defined in one place, `crates/app/ui/theme.slint`. Four colors depend on the mode: `page` (the window background), `accent` (check marks, the bar on the picked row, emphasized buttons), `accent-weak` (the background of the picked row) and `key-ink` (the text of the Start button). Rust computes them in `crates/app/src/colors.rs` from the mode, the theme and the user's colors and sets them on `Theme`.
- On the mode color: body text is white and secondary text is 88% white. The picked mode tab is a darker pill with bold text. The current screen (Tasks or History) has a white underline.
- State is never shown by color alone. A mode tab is marked by the pill shape and the bold weight, the picked task by a bar on the left and a bold title, and the keyboard cursor by an outline.
- Cards: task rows, history rows, text fields, Settings and the keyboard shortcuts screen are white cards (`#1f2327` in the dark theme) with a 2 px ledge below.
- Keyboard focus outline: on a card it has the color of body text; on the mode color (raised buttons, mode tabs, the cycle counter, the −/+ buttons) it is white.
- What is different from Pomofocus (D-19): the logo, name, wording and layout are the app's own; the three colors are the app's own (not Pomofocus's red, teal and blue); the click sound is synthesized by the app.

## Raised buttons

Start (a white face with text in the mode color), Reset (a translucent face), Add, and Save and Cancel while editing a task have a ledge under the face: 5 px, or 3 px on the small buttons. While a button is held down, its face moves down by the height of the ledge. When the button is pressed with its key instead, it shows the pressed shape for 0.11 s.

## Click sound (D-21, P-56)

- `click_synth(ClickKey)` in `crates/platform/src/sound.rs` makes a click in two parts, like a mechanical switch: the press at 0 ms and the catch at 34 ms. Each part is a short burst of noise (decaying in 0.4 to 0.7 ms, with the low frequencies removed by taking the difference from the previous sample) plus two or three resonances that die away quickly (1850, 430 and 4100 Hz for the press; 3100 and 1250 Hz for the catch). Reset uses the same shape at 0.82 times the pitch, so the two buttons can be told apart by ear.
- The sound lasts 0.11 s and its last 20 ms fade to zero. Its peak is 0.35, about 6 dB below the notification sound's 0.70, because it is heard often. The noise uses a fixed seed, so the sound is always the same. It is a 44.1 kHz 16-bit WAV played from memory with `PlaySoundW`, the same path as the notification sound.
- It plays when the Start, Pause or Resume button or the Reset button in the window is pressed with the mouse or with the button's key (Space, Ctrl+R, or r with Vim keys). In the code this is `Cmd::Press`. It plays even when the press opens a confirmation prompt, as when resetting a running focus session: the sound answers what the hand did. The tray menu's Start item (`Cmd::Toggle`), all other buttons, and the end of a session are silent.
- Setting: "Click sound on Start and Reset" (`sound.click`, on by default). It is separate from "Play a sound when a session ends" and shares the Volume setting; at volume 0 it is silent.
- `PlaySoundW` plays one sound at a time. If Start is pressed while the notification sound is playing, the notification sound stops and the click plays: the user has already heard it. If a session end and a press are handled in the same step, the notification sound wins.
- To listen to the sounds as files, run `takt-cli sounds --out <folder>`. It writes `click-start.wav` and `click-reset.wav` along with the notification sounds.

## Motion (P-57, P-60)

| When | What moves | Duration |
|---|---|---:|
| The mode changes (mode tab, keys 1 2 3, automatic switch when a session ends) | The window background, title bar, Start button text and accent color blend together; the pill of the picked tab changes | 0.2 s / 0.15 s |
| Start, Reset or Add is pressed | The face moves down by the height of the ledge. Pressed by key, it stays down for 0.11 s and comes back up | 0.07 s |
| A task is added | The new row rises from 8 px below as it appears | 0.18 s |
| A task is completed (check box, x, Ctrl+Enter) or deleted (×, dd, Delete) | The check mark grows slightly past its size and settles; the row fades, collapses after 0.12 s, and then leaves the list | 0.16 s / 0.34 s |
| Tasks ↔ History | The two screens cross-fade | 0.15 s |
| Settings or the keyboard shortcuts screen opens or closes | The card slides in from the right, and out again | 0.2 s |
| A notice appears (confirmation prompt, undo, notice) | It fades in | 0.15 s |
| The pointer is over a button or a row | Color | 0.1 to 0.15 s |

- Nothing moves continuously while the timer runs; the digits change once a second. The software renderer draws consecutive frames only during the 0.07 to 0.34 s listed above.
- Row motion is off for the first 0.3 s after the app opens (`Theme.motion-ready`), so that the rows do not all move at once on the first draw.
- The motion of a new row starts 16 ms after the row is created. Slint treats a value changed in `init` as the value before the first draw and does not animate it.
- The task list model (P-60): when one row is added or removed, it is inserted or removed at its position, rather than rewriting the contents of the rows after it. Only the new row is created and animated; the other row elements and the keyboard focus stay as they are. A row that is leaving stays in the model for 0.34 s, marked `leaving`, and is then removed. Mouse and keyboard go through the same path (`apply_view` in `crates/app/src/main.rs`).

## Title bar (P-58)

- On Windows 11 the documented DWM attributes `DWMWA_CAPTION_COLOR` (35) and `DWMWA_TEXT_COLOR` (36) set the title bar to the mode color with white text. The minimize and close buttons are white (the dark appearance, `DWMWA_USE_IMMERSIVE_DARK_MODE`). When the mode changes, the title bar blends over 0.2 s together with the body.
- On a Windows version that cannot change the color (Windows 10, for example), the title bar keeps the look of the theme, light or dark.
- A DWM call is never made while the app state is borrowed. It is deferred to the event loop. The reason: Windows handles the window message that repaints the title bar inside the call, a Slint timer can fire during that time, and the timer's access to the app state is then silently skipped because the state is already borrowed. This once caused the app's startup-complete record to be missing in the system test (`tools/test_system.py`).

### Changing the body and the title bar together (P-86)

The body is drawn by the app (Slint) and the title bar by Windows. If each side runs its own animation, the two show different colors during the change: in the first implementation only the body faded and the title bar changed at once, so they differed for about 250 ms, around 15 frames at 60 Hz, on every mode change. They are kept together like this:

- The color is decided in one place only, `crates/app/src/fade.rs`. While it is blending, it advances one step each time Windows composes the screen (`crates/app/src/paint.rs`).
- One step is: draw the body, hand the drawing over to Windows, set the title bar, then set the floating window. The hand-over is done by reading back one pixel of the window. Without it, a body that was drawn in time sometimes appeared one frame late.
- If the composition has not finished yet, or the drawing is not expected to finish before the next composition, the step waits a moment and then draws. The priority of the drawing thread is raised only while a blend is running. Both measures mattered most when the CPU was busy, where they cut the mismatched frames from 29 to 5 and from 27 to 11 respectively.
- When the blend is complete, the thread that waits for compositions ends. While the color stays the same, nothing is called.
- A theme change is not blended, and neither is any change while animation effects are turned off in Windows: everything changes at once. If the mode changes while the window is minimized, the window shows the final color when it is restored. On a Windows version that cannot color the title bar, only the body blends.
- The app does not draw its own title bar.

The result was measured with `tools/test_color_sync.py`, which compares the color of the title bar and of the body in every frame that actually reached the screen (60 Hz, 200% display scaling). A frame counts as mismatched when the color difference (CIE76 ΔE) is above 2.3, about the point where two adjacent colors can be told apart.

- Switching between Focus and Short break, the median change has no mismatched frame, and the worst has one (19 ms; 36 ms with the CPU at 100%). The largest color difference is 6.1 (9.6 at 100% CPU), against 49.5 before.
- Every remaining mismatch is the title bar being one frame late.
- Changing the mode again in the middle of a blend, and the dark theme, also stay within one frame per change.
- The floating window is drawn after the body and the title bar, so comparing all three gives slightly more mismatch: at worst 3 frames (51 ms), or 5 frames (97 ms) at 100% CPU, where the body and the title bar differ by at most 2 frames (37 ms).

## Text contrast (P-59)

All text has a WCAG 2 contrast ratio of at least 4.5:1. The table lists the default palette. For 88% white text on the mode color, the ratio is computed from the actual color after blending with the background.

| Theme · mode | White / background | 88% white / background | 88% white / timer panel | White / picked tab | White / "This session" row | Start button text | Reset button text | Faint text / card | Faint text / picked row | Secondary text / picked row | Accent / card |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Light · Focus | 6.2 | 5.2 | 6.4 | 10.2 | 8.1 | 6.2 | 4.9 | 5.7 | 5.0 | 6.7 | 6.2 |
| Light · Short break | 5.7 | 4.9 | 6.0 | 9.7 | 7.6 | 5.7 | 4.6 | 5.7 | 5.0 | 6.7 | 5.7 |
| Light · Long break | 7.2 | 6.0 | 7.3 | 11.3 | 9.3 | 7.2 | 5.4 | 5.7 | 5.0 | 6.7 | 7.2 |
| Dark · Focus | 14.1 | 11.2 | 12.1 | 16.9 | 15.7 | 5.4 | 8.5 | 5.8 | 4.9 | 6.0 | 7.7 |
| Dark · Short break | 14.5 | 11.5 | 12.3 | 17.1 | 15.9 | 5.0 | 8.8 | 5.8 | 5.0 | 6.1 | 8.2 |
| Dark · Long break | 15.4 | 12.1 | 12.8 | 17.7 | 16.7 | 6.3 | 9.2 | 5.8 | 5.2 | 6.4 | 7.4 |

- The lowest cells are the Reset button text in light Short break (4.6) and faint text on the picked row in the dark theme (4.9).
- The faint text color in the dark theme is `#959ea7`. A darker `#858e97` gave only 4.2 to 4.5 on the picked row's background.
- The Add button is not in the table. It sits directly on the window background, not on the timer panel. In the light theme its white overlay is 10% rather than the 18% of the Reset button, and on hover it gets darker instead of lighter; a lighter hover would fall below 4.5:1 in Short break (P-71).
- Things that are not text, such as the large digits (84 px), check marks and the dots of the cycle counter, are well above the 3:1 that applies to them.
- A color chosen by the user is stored as chosen. When it is drawn, its hue is kept and only its lightness is adjusted until the same 4.5:1 holds for every text position (P-67, P-71).

## How it is tested

- `crates/app/tests/float_command_colors.rs` checks the default palette values and that every place where text sits has at least 4.5:1, for the defaults in both themes and for 729 colors spread over the RGB cube used as a background and as an accent.
- `crates/platform/tests/sound.rs` checks that the click is short, about 6 dB quieter than the notification sound, ends at zero, is the same on every call, and differs for Reset. `crates/app/tests/keyboard.rs` checks when it is requested: mouse and key presses, not from the tray menu or other buttons, not when turned off or at volume 0.
- `tools/test_motion.py` photographs the real window in quick succession and checks that the mode color passes through intermediate colors, that Space shows the Start button pressed and released, that a new task appears over several frames, that a completed row collapses and then leaves the list, and that the Settings card slides in. It writes a strip of frames per scene.
- `tools/test_color_sync.py` measures the title bar against the body frame by frame, as described above. Options cover CPU load, changing again midway, the floating window and the dark theme.
- `tools/shots_modes.py` takes screenshots of the mode-colored window in both themes and all three modes, plus History, Settings, the keyboard shortcuts screen, the keyboard cursor and a running session.
- `tools/test_keyboard.py` counts click requests in the real app without making a sound (`TAKT_SILENT`), and `tools/test_accessibility.py` checks that every control, including the click sound check box, has a name for screen readers.
- `takt-cli sounds --out <folder>` writes the sounds as WAV files for listening.

The automated tests check sound only as a waveform and a count of requests, and motion only as a series of screenshots. Three things need a person: whether the click is at a comfortable loudness and silent when turned off, how the motion feels, and whether the title bar is seen to change together with the body on Windows 11.

## Known gaps

- The color synchronization was not measured on displays faster than 60 Hz or on PCs whose monitors have different refresh rates.
- When there are many tasks, the list does not scroll by itself to a newly added row (with the sample data, four rows fit on one screen).
- `apply_theme` calls winit's `set_theme` and the DWM dark mode attribute while the app state is borrowed. The tests pass, but it is the same kind of call as the one described under "Title bar" and can be fixed the same way, by deferring it to the event loop.
