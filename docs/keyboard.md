# Keyboard

Every screen of Fermatock can be used without a mouse. This document defines the one set of key rules that all screens follow, lists the keys of each screen, and describes how keyboard focus and the cursor behave. The reasons behind the keyboard design (Vim keys off by default, Korean input, cursor versus picked task) are in [behavior rules](behavior.md#keyboard).

- Decisions: P-97 to P-104 in [decisions.md](decisions.md).
- Code: the key table is `BINDINGS` in `crates/app/src/keymap.rs`; the Keyboard shortcuts screen is generated from the same table. What each key does on each screen is in `crates/app/src/controller.rs` (`key_action`, `confirm_key`, `assign_key`, `record_key`, `setting_key`). The screens are in `crates/app/ui/main.slint`, and keyboard focus is moved from `crates/app/src/main.rs`.

## The rules

| Key | Meaning |
|---|---|
| `←` `→` (Vim: `h` `l`) | Move between **areas**. In Settings they change the value of the highlighted setting. In a confirmation prompt they move between the buttons |
| `↑` `↓` (Vim: `k` `j`), `Home` `End` (Vim: `gg` `Shift+G`) | Move between the **items** inside an area |
| `Enter` | Use or open the highlighted item |
| `Esc` | Close or cancel. It is always the choice that loses nothing |
| `1` `2` `3` | Mode: focus, short break, long break |
| `Tab`, `Shift+Tab` | Next and previous button, with the usual meaning in Windows. Everything the arrow keys reach can also be reached with `Tab` |

- The cursor is the keyboard's place in a list: the highlighted row that `Enter` and the other item keys act on.
- The areas are laid out in the order **Tasks → History (Unassigned) → History (All)**. Movement stops at both ends and does not wrap around. Settings, About and Keyboard shortcuts are not areas: they cover the whole window, and you enter them with their own key and leave them with `Esc`.
- A mode is chosen directly with a number, so one key press reaches the mode you want. The left and right keys are used for areas (P-97, P-98).
- Letter and number keys are typed as text while a text field has keyboard focus. Only keys pressed outside a text field are treated as shortcuts. The number keys are shortcuts even when Vim keys are off, so `tools/test_keyboard.py` checks separately, in the real app, that typing a number in a text field does not change the mode.
- Vim keys are turned on in Settings (**Vim keys**) and are off by default. The standard keys always work, also when Vim keys are on. The number keys, `Enter`, `Esc` and `Space` are the same in both sets.
- Two-letter Vim keys (`dd`, `gg`) must be pressed within one second of each other.
- Shortcuts are matched by key position, so they also work while a Korean input method is on (see [behavior rules](behavior.md#keyboard)).

## Keys by screen

Each table gives the standard key and the Vim key. Where a row has a single key, both sets use it.

### Opening screens

| Action | Standard | Vim |
|---|---|---|
| History (press again to go back to Tasks) | `Ctrl+U` | `Shift+U` |
| Settings (press again to go back to Tasks) | `Ctrl+,` | `,` |
| Keyboard shortcuts | `F1` | `?` |
| Command palette | `Ctrl+Shift+P` | `:` |
| Floating timer on or off | `Ctrl+Shift+F` | `f` |

The key that opens History opens the filter you looked at last, Unassigned or All. The About screen is opened from **About Fermatock** at the bottom of Settings or in the tray menu.

### Timer (on the Tasks and History screens)

| Action | Standard | Vim |
|---|---|---|
| Start, pause, resume | `Space` | `Space` |
| Reset (asks first during a focus session) | `Ctrl+R` | `r` |
| Mode: focus / short break / long break | `1` / `2` / `3` | `1` / `2` / `3` |
| Make this session 1 minute shorter / longer (only before it starts) | `-` / `+` | `-` / `+` |

`=` is read as `+` and `_` as `-`, so the session length keys work with or without `Shift`.

While Settings, About or Keyboard shortcuts covers the timer, `Ctrl+R` (`r`) and `1` `2` `3` do nothing, so a timer you cannot see never changes without your noticing (P-102). In Settings, `Space` presses the highlighted setting.

### Tasks

| Action | Standard | Vim |
|---|---|---|
| Move between tasks | `↑` `↓`, `Home` `End` | `k` `j`, `gg` `Shift+G` |
| Pick the task for this session, or unpick it | `Enter` | `Enter` |
| Add a task / edit the task | `Ctrl+N` / `F2` | `o` / `i` |
| Delete the task (can be undone for 10 seconds) | `Delete` | `dd` |
| Mark the task done or not done | `Ctrl+Enter` | `x` |
| Move the task up / down in the list | `Alt+↑` / `Alt+↓` | `Shift+K` / `Shift+J` |
| Undo the last delete | `Ctrl+Z` | `u` |
| Show or hide completed tasks | `↓` from the last task, then `Enter` | `j`, then `Enter` |
| Unpick the picked task, then hide the cursor | `Esc` | `Esc` |
| Go to History (Unassigned) | `→` | `l` |

The **Show completed tasks (N)** button is one position in the list. It sits below the open tasks, and when it is expanded the completed tasks follow below it. `End` (`Shift+G`) goes to the last task, not to the button (P-103).

### History (Unassigned and All)

| Action | Standard | Vim |
|---|---|---|
| Move between areas | `←` `→` | `h` `l` |
| Move between records | `↑` `↓`, `Home` `End` | `k` `j`, `gg` `Shift+G` |
| Choose a task for the record | `Enter` | `Enter` |
| Delete the record (can be undone for 10 seconds) | `Delete` | `dd` |
| Undo the last delete | `Ctrl+Z` | `u` |
| Back to Tasks | `Esc`, or `←` from Unassigned | `Esc`, or `h` from Unassigned |

When you enter History the cursor is already on a record: the one it was on before if that record is still listed, otherwise the first one. You can press `Enter` right away.

**Choosing a task for a record.** `Enter` opens a list of tasks in place of the record list (P-100). It shows the open tasks, then the completed tasks, then **Unassign** if the record already belongs to a task.

| Action | Key |
|---|---|
| Move between tasks | `↑` `↓`, `Home` `End` (Vim: `k` `j`, `gg` `Shift+G`) |
| Assign | `Enter` |
| Close | `Esc` |

- The cursor starts on the task the record belongs to. For an unassigned record it starts on the task you assigned last, so assigning several records to the same task takes two presses of `Enter` each.
- After assigning, the cursor moves to the next record. In the Unassigned list the assigned record leaves the list.
- While the list is open, no other key does anything.
- The list is part of the main window, not a popup. A popup receives its own key events and could not be given the arrow keys. With the mouse, the **Assign** and **Change** buttons on a record open the same list.

### Confirmation prompt

The prompt appears before an action that would discard a focus session in progress: Reset, or choosing another mode.

| Action | Standard | Vim |
|---|---|---|
| Move between the buttons | `←` `→`, `Tab`, `Shift+Tab` | `h` `l` |
| Press the highlighted button | `Enter`, `Space` | same |
| Discard | `Y` | `Y` |
| Keep going | `N`, `Esc` | `N`, `Esc` |

- **Keep going** is highlighted every time the prompt appears. Pressing `Enter` alone never discards the session.
- Until the prompt is answered, no other key does anything, and `Tab` does not leave the two buttons (P-99). No other action can slip in behind the prompt.
- The letters are written on the buttons: **Discard (Y)** and **Keep going (N)**. With a Korean input method on, the keys in the same positions work.

### Settings

| Action | Standard | Vim |
|---|---|---|
| Move between settings | `↑` `↓`, `Home` `End`, `Tab` | `k` `j`, `gg` `Shift+G` |
| Decrease or turn off / increase or turn on | `←` / `→`, `-` / `+` | `h` / `l` |
| Turn on or off, press the button | `Enter`, `Space` | same |
| Back to Tasks | `Esc` | `Esc` |

What left, right and `Enter` do on each setting:

| Setting | `←` `→` | `Enter`, `Space` |
|---|---|---|
| The three session lengths, **Focus sessions per long break**, **Volume** | One step down / up | |
| Settings that are on or off | Off / on | Switch to the other state |
| **Theme** | System, Light, Dark (stops at the ends) | |
| **Language** | Previous / next language | |
| **After a focus**, **After a break** | Previous / next sound (it is played at once) | Play the sound |
| **Color to change** | Focus, Short break, Long break, Accent | |
| **Color swatches** | Move between swatches | Use that color |
| **Color code** | The color code field, the **Default** button | Enter the color code field / reset this color only |
| **Shortcut** (shown while **Start or pause from any program** is on) | | Choose a new combination |
| **Reset all colors**, **Check now**, **About Fermatock** | | Press |
| Update notice (shown when there is a new version) | **Open release page**, **Skip this version** | Press the highlighted button |

- Each setting is one `Tab` stop (P-101). A number setting does not have separate stops for its − and + buttons, which keeps the way through Settings with `Tab` short.
- A changed value is saved at once. There is no Save button.
- In the color code field, `Enter` applies the color and `Esc` leaves the field. After leaving, the cursor is on that setting.
- While a new combination is being chosen, every other key is ignored and `Esc` stops choosing. Moving to another setting or another window stops it as well.
- Settings that the running app cannot act on (**Do not disturb while focusing**, **Start when I sign in to Windows**, **Show timer status on Discord**, the update check; for example when the app is started with `--data` for a test) are not shown, and the cursor does not stop there.
- When Settings is opened again, the cursor is on the setting it was on before.

### Keyboard shortcuts and About

| Action | Standard | Vim |
|---|---|---|
| Scroll | `↑` `↓`, `Home` `End` | `k` `j`, `gg` `Shift+G` |
| Close | `Esc`, `F1` (Keyboard shortcuts only) | `Esc`, `?` |

The Keyboard shortcuts list is longer than one screen, so it scrolls (P-103). Its **Close** button has keyboard focus, so `Enter` closes it too. The buttons on the About screen are reached with `Tab`.

### Command palette and text fields

- Command palette: `↑` `↓` select a command, `Tab` fills it into the field, `Enter` runs it, `Esc` closes the palette.
- Text fields (adding or editing a task): `Enter` adds or saves, `Esc` leaves the field. With Vim keys on, `Esc` saves what was typed (see [behavior rules](behavior.md#keyboard)). While a task is being edited, `Tab` moves on to the **Estimated sessions** buttons.

### Floating timer

The floating timer is a window that never takes keyboard focus. It is turned on and off from the main window with `Ctrl+Shift+F` (`f`), with **Show the floating timer** in Settings, or from the tray menu. A right-click on it opens a menu with **Start** / **Pause** / **Resume**, **Open window** and **Hide floating timer**. While that menu is open the arrow keys, `Enter` and `Esc` work in it; when it closes, the keyboard returns to the program that had it.

### In every program

| Action | Keys |
|---|---|
| Start, pause, resume | `Ctrl+Alt+Shift+Space`, or the combination chosen in Settings |

This key is off until **Start or pause from any program** is turned on in Settings (D-30). A combination has at least two of `Ctrl`, `Alt` and `Shift` and one letter, digit, `F1` to `F11` or `Space` (P-108). It is taken away from every other program while Fermatock runs. On keyboard layouts with an `AltGr` key, `Ctrl+Alt` is the same as `AltGr`, so a combination of `Ctrl+Alt` and a letter can block a character there.

### Places the arrow keys do not reach

These are reached with `Tab` and pressed with `Space` or `Enter`. Most of them also have a key of their own.

| Place | Key of its own |
|---|---|
| The mode tabs, the **Start** and **Reset** buttons, the buttons that open the other screens | `1` `2` `3`, `Space`, `Ctrl+R`, `Ctrl+U`, `Ctrl+,`, `F1`, `Ctrl+Shift+F` |
| The cycle indicator (pressing it sets the cycle counter to 0) | None |
| Buttons on the notice line | **Undo**: `Ctrl+Z` (`u`). The other buttons there, such as **OK**, have none |

## Keyboard focus and the cursor

- The row that has the cursor (a task, a record, a setting, an entry in the task list for a record) also has keyboard focus, so a screen reader reads that row.
- The cursor row is drawn with an outline. The outline appears only after the keyboard has been used (P-47). It is a dark outline on a card and a white outline on the mode color background, so it is visible in the light and dark themes and on all three mode colors. A setting gets a faint background in addition to the outline.
- On a setting with two buttons (**Color code**, the update notice), the highlighted button has one more outline.
- When the cursor moves out of view, the list scrolls to follow it (Tasks, History, Settings).
- Clicking a row with the mouse also moves the cursor to it.
- While the keyboard is in use, the History and Settings screens show one line at the bottom with the keys that work there.

## How it is tested

| Test | What it covers |
|---|---|
| `crates/app/tests/keyboard_only.rs` | Without a window: the area keys and mode keys, assigning unassigned records (standard keys, Vim keys, empty lists), the confirmation prompt, every setting, that only the settings the running app can act on are shown, the **Show completed tasks** button, scrolling the long screens |
| `crates/app/tests/keyboard.rs` | That the key table has no conflicts, the rows of the Keyboard shortcuts screen, and complete flows with the standard keys and with the Vim keys, including keys with `Ctrl`, `Alt` and `Shift` |
| `tools/test_keyboard.py` | Sends only key messages to the real app and finishes a job on every screen. It checks that keyboard focus really moves to the cursor row, that numbers and letters typed in a text field are entered as text, and that `Tab` does not leave a confirmation prompt. Key messages posted to a window cannot carry `Ctrl`, `Alt` or `Shift`, so key combinations are left to `keyboard.rs` |
| `crates/platform/tests/hotkey.rs`, `tools/test_dnd_key_menu.py` | The key for every program: registering, changing, removing it, a combination that another program has, starting and pausing with the window hidden, choosing a combination. The message Windows sends is posted to the app; no key is pressed |
| `tools/shots_keys.py` | Takes pictures showing that the cursor and keyboard focus are visible in the light and dark themes and on the three mode colors |

Run a tool through `tools/hidden.py` to keep the app window off your screen.

## Not verified

- Pressing a real keyboard by hand. The tests send key messages to the app window.
- The key for every program, pressed on a real keyboard while another program, a full-screen game or a program run as administrator is in front.
- That a screen reader reads the names of the cursor rows (records, settings, entries in the task list for a record) aloud. Names and roles were checked only with `tools/test_accessibility.py`.
- `Y` and `N` while a Korean input method is on. The table that maps Hangul letters (jamo) to key positions (P-48) is covered by the test that runs without a window.
- `1` `2` `3` on the numeric keypad.
