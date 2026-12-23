# Behavior rules

This document states how Fermatock behaves and why: the timer and its sessions, the cycle counter, what happens on sleep, shutdown and crashes, tasks and history, the keyboard, the tray and the window, sounds, and where data is kept. Each rule comes with its reason and, where one was considered, the alternative that was rejected.

- The numbers D-xx and P-xx are decision numbers from [decisions.md](decisions.md). Code comments cite the same numbers.
- The timer rules are what the tests in `crates/core/tests` check.
- A session is always in one of three states: ready, running or paused. "Keyboard focus" means the place key presses go to, to keep it apart from Focus mode.

## Timer and sessions

### Modes, states and completion (P-01)

- There are three modes: Focus, Short break and Long break. The defaults are 25, 5 and 15 minutes. A focus session is followed by a break, and a break by a focus session.
- The saved state of a session is ready, running or paused, and nothing else.
- Completion is an event, not a state. It is handled in one transaction: the moment a session ends, the next mode is already ready, or running if it starts automatically. No time is ever spent in a "completed" state, so the same session cannot complete twice. The screen shows one line on the next mode's ready screen, such as "Focus done · Short break ready".
- **Start breaks automatically** and **Start the next focus automatically** are two separate settings. Both are off by default.
- Choosing the mode that is already shown does nothing. It does not discard a session in progress (P-27).

### Changing the length of this session only (D-06)

- While a session is ready, its length can be changed for this session alone with the − and + buttons on either side of the time, or with the `-` and `+` keys (P-41, P-46). One step is 1 minute, and the range is 1 to 180 minutes. This works in the break modes too (P-26).
- The saved default does not change. The **Use default** button returns to it. The length also returns to the default when the session ends or the mode is switched. Reset keeps it.
- While a session is running or paused the change is refused, with a notice that says to reset first.
- There are no preset length buttons on the main screen.
- Reason: making it easy to start, with "just 5 minutes", is the point of the app. If a short session needed a change of the default in Settings, the user would have to change it back to 25 minutes the next day. So this one adjustment has been part of the app since the first version, and the `:timer 5` command that came later is another way to do the same thing.
- Rejected: leaving short sessions to Settings until the command palette existed.

### The `:timer` command (P-07, P-65)

- `:timer 5` in the command palette sets the length of one focus session: the current one if a focus session is ready, otherwise the next focus session. The saved default stays as it is.
- Reset keeps the temporary length and goes back to the start of the session. Someone who chose 5 minutes does not expect Reset to bring back 25. The length returns to the default when the session ends or the mode is switched.
- While a session is running, `:timer` does not change it. The app says that the new length applies from the next focus session.
- The meaning of two commands is fixed: `:stop` pauses, and `:reset` discards the session (P-66).

### Discarding a session in progress (P-03, D-16)

- When a **focus** session is running or paused, Reset or a switch to another mode asks first, in one line at the bottom of the window: "Discard this focus session? It won't be recorded." with the buttons **Discard** and **Keep going**. The timer keeps running while the prompt waits.
- If that focus session ends, or is no longer the current session, while the prompt waits, the prompt is withdrawn, and a late answer discards nothing (P-43).
- When a **break** is in progress, Reset or a switch to another mode happens at once, without a prompt, because a break leaves no record. There is no separate button to skip a break: switching to Focus mode is how a break is skipped.
- In the ready state no switch asks for confirmation.
- Reason: the prompt tells the user in one line what would be lost, and only when something would be.

### What is recorded (P-06)

- Only a focus session that runs to its end is recorded. A session that was reset is not, and breaks are never recorded.
- The length of a record is the target length of that session. Time spent paused is not included: a 25-minute session that was paused and then finished is recorded as 25 minutes.
- The number of sessions and the total time of a task are not stored. They are computed from the records, so they cannot drift apart from the records after a record is assigned or unassigned.
- The completion time is stored in UTC and converted to local time for display.

## The cycle counter and long breaks (D-03)

The cycle counter counts the focus sessions completed since the last long break and decides when the next long break comes. In the code it is `cycle_count`, an integer of 0 or more that is saved. `interval` is the **Focus sessions per long break** setting (default 4). The rules are named C1 to C6; code comments and test messages cite them by these names, including the four cases of C3.

| Rule | What it says |
|---|---|
| C1 | `cycle_count` goes up by 1 **only when a focus session completes normally**. |
| C2 | Right after a focus session completes, the kind of the next break is decided: a long break if `cycle_count ≥ interval`, otherwise a short break. |
| C3 | `cycle_count` returns to 0 in exactly these four cases: |
| C3-(a) | A long break completes, whether it was chosen automatically or by hand. |
| C3-(b) | A new focus session starts while `cycle_count ≥ interval`, which means the long break was skipped. |
| C3-(c) | The user presses the cycle indicator to reset it. |
| C3-(d) | A new focus session starts **more than 2 hours** after the last focus session completed. |
| C4 | `cycle_count` does not change on: Reset, discarding a session, switching the mode by hand, completing or skipping a short break, abandoning a long break, quitting and restarting the app, a crash, sleep. |
| C5 | Changing `interval` keeps `cycle_count`. The new value is used from the next C2 decision on. |
| C6 | Assigning a record, unassigning it and deleting it have no effect on the counter. |

- The screen has one small indicator, such as "2 / 4". It is not a statistic. It tells the user which break comes next.
- Why C3-(d), a new cycle after a break of more than 2 hours: resetting when the date changes would cut a cycle in two for someone working past midnight, and never resetting would give a long break right after the first focus session of the day if yesterday ended with the counter at 3 of 4. The 2 hours are a constant and not a setting.
- C3-(b) also applies when the count reached the interval because the interval was lowered (D-17). This is rare, and the user can set the counter straight by pressing the indicator.

## Sleep, shutdown and crashes (D-04)

Principle: the remaining time goes down only while the PC is awake and the session is running. The time credited is never more than the time actually spent, and what can be lost is bounded.

| Situation | What the app does | What can be lost |
|---|---|---|
| A state change (start, pause, resume, reset, mode switch, completion) | Saved at once, in a transaction | Nothing |
| Running | The remaining time is saved as a checkpoint **every 30 seconds** | — |
| The window is closed to the tray | Nothing changes; the timer keeps running | Nothing |
| Quit | The remaining time is computed and the session is saved as paused before the app exits | Nothing |
| Windows shuts down, restarts or signs the user out | The session is saved as paused when the shutdown notification arrives (when shutdown is confirmed, not when Windows first asks, P-21) | Up to 30 seconds if the notification does not arrive |
| The PC goes to sleep or hibernates | The session is saved as paused when the notification arrives. It **stays paused** after the PC wakes and never resumes by itself | Even without the notification, the safety net below keeps the sleep time out |
| A crash, forced termination or power loss | At the next start the session is **restored as paused**, with the remaining time of the last checkpoint | Up to 30 seconds of progress, which is not credited |

- Safety net (P-19, P-20): elapsed time is measured with a clock that does not count sleep time. In addition, each time the app wakes up it compares that clock with a monotonic clock that does count sleep time. If the two have moved apart by more than 30 seconds, the PC was down in between, and the session is paused. Neither clock is the wall clock, so a change of the system time is not mistaken for sleep.
- No double completion (P-18): each session gets a unique ID when it starts, and the record of a completed session has that ID as a unique key. Adding the record, raising the counter and saving the next mode are one transaction. The sound is played once, after the transaction. If the app dies in between, the record is there and only the sound is missing; the completion line is on the screen at the next start.
- Locking the screen or turning the display off does not pause the session. It keeps running as long as the PC is awake.
- A paused session is restored however old it is. The user resets it if it is no longer wanted.
- Changing the system time does not affect the remaining time.
- Why the session stays paused after sleep: coming back to the desk is not the same as starting to focus again. Rejected: continuing automatically from the remaining time.
- Many current laptops have no S3 sleep and use Modern Standby (S0 Low Power Idle) instead. There, only a process that registered for them in advance receives the suspend and resume notifications. The app registers a power callback for this and also listens to the power messages sent to a hidden window; receiving the same suspend twice is harmless.

## Changing settings during a session (P-05)

- The length of a running or paused session does not change. A ready session takes the new length at once, unless its length was changed for this session only. Everything else applies from the next session.
- Input ranges: each of the three lengths is a whole number of minutes from 1 to 180, and **Focus sessions per long break** is 1 to 12. A value outside the range is not saved, and the reason is shown.

## Tasks, and which task a session is recorded under (D-02)

A task can be picked or changed while a focus session is in progress:

1. A focus session is recorded **as a whole under one task**. Its time is never split, and it is never recorded twice.
2. It is recorded under **the task that is picked at the moment the session completes**. If no task is picked, the record is unassigned.
3. The line "This session → (task title)" is always shown below the timer. Picking another task during the session changes this line, so the record never moves without the user seeing it.
4. If the picked task is marked done or deleted during the session, it is unpicked, and the session is recorded as unassigned.
5. A record can be reassigned at any time afterwards, in History.

- Reason: the app is built on "start first, organize later", and the most common flow is to start without a task and pick one on the way. If the task were fixed at the start, that session would be saved as unassigned, and the user would have to assign it again in History although a task was already picked on the screen.
- Rejected: fixing the task at the moment the session starts and applying a change from the next session on.

Other task rules:

- Deleting a task only cuts the link to its records; the records stay, as unassigned. A side effect is that the unassigned list can grow by many records at once. Undoing the delete restores the links too.
- A delete takes effect at once, without a confirmation prompt, and can be undone for 10 seconds (P-30).
- A completed task cannot be picked, and marking the picked task done unpicks it.
- Going over the estimated sessions of a task gives no warning. The task just shows "3 / 2".

## History

- One screen lists the completed focus sessions, newest first, each with its completion time, its length and its task or "Unassigned" (P-15). The filter is **Unassigned** by default and can be switched to **All**. There are no totals and no charts.
- Reason: to change or remove an existing assignment, the assigned records have to be visible too. One screen with a filter covers both uses.
- On a record the user can assign a task, change it, or unassign it.
- A record can be deleted, one at a time, and the delete can be undone (D-09). There is no way to delete many records at once. Reason: some records are unwanted, such as a session that ran out while the user was away from the desk.

## Keyboard

The complete list of keys for every screen is in [keyboard.md](keyboard.md). The rules behind it are these.

**Standard keys and Vim keys (D-05).** The standard keys always work. Vim keys are off by default and are turned on in Settings; with them on, the standard keys still work. Reason: with Vim keys on, letter keys such as `r`, `x`, `dd` and `o` act without a modifier key, and a key press must not reset the timer or delete something the user did not mean to. Rejected: Vim keys on by default. That was the default in builds made before the first public release; a database file from such a build has no stored value for this setting and keeps Vim keys on, while a new file stores "off" from the start. These protections apply whether Vim keys are on or off:

- An action that discards a focus session in progress (Reset, switching the mode) asks once. See [Discarding a session in progress](#discarding-a-session-in-progress-p-03-d-16).
- Deleting a task needs no confirmation and offers **Undo** for 10 seconds (`Ctrl+Z`, Vim: `u`).
- A two-letter key (`dd`, `gg`) needs its second press within about 1 second.

**The same keys mean the same thing on every screen (P-97, P-98).** Left and right move between areas, up and down move between the items of an area, `Enter` uses the highlighted item, `Esc` closes or cancels, and `1` `2` `3` choose the mode.

**The Keyboard shortcuts screen shows the keys that really work (P-02, P-46).** It is opened with `F1` (Vim: `?`) or the **?** button and has been part of the app since the first version. It is generated from the same table that handles the keys, so the two cannot disagree.

**Shortcuts follow the position of the key, not the character (P-08, P-48).** With a Korean input method on, pressing `j` produces the character `ㅓ`. If shortcuts were matched by character, Vim keys would stop working. So outside text fields a shortcut is matched by the physical key: the app first takes the key position from the window event; if that is unknown, a Hangul letter (jamo) of the standard Korean two-set keyboard layout is mapped to the Latin letter on the same key; only then is the character itself used. While the user types in a text field, everything is left to the input method.

**The cursor and the picked task are two different things (P-09).**

- The cursor is the row the keyboard points at now. It moves with `↑` `↓` (Vim: `k` `j`).
- The picked task is where this session will be recorded. `Enter` on the cursor row picks the task; `Enter` on the same row again, or `Esc`, unpicks it.
- The two are drawn differently in shape, not only in color.

**`Space`, `Enter` and `Esc` depend on where keyboard focus is (P-09).**

| Key | In a text field | On a button | Anywhere else |
|---|---|---|---|
| `Space` | Types a space | Presses the button | Starts, pauses or resumes the timer |
| `Enter` | Commits the text | Presses the button | Uses the highlighted item; on Tasks it picks or unpicks the task on the cursor row |
| `Esc` | See the next rule | Same as anywhere else | Closes what is open, then goes back to Tasks, then unpicks the task |

When the app opens, keyboard focus is on the **Start** button. One press of `Space` or `Enter` right after launch starts a focus session.

**`Esc` while editing a task (P-09).** With the standard keys, `Enter` commits and `Esc` cancels, as in most Windows programs. With Vim keys on, `Esc` commits and returns to normal mode, as in Vim; if the title is empty, a new task is not added and an edited task keeps its old title.

**Left out.** There are no count prefixes (`3j`), no search (`/`) and no Visual mode.

## Tray

- A left click on the tray icon opens the main window. A right click opens the menu (P-11).
- The floating timer has a smaller menu, opened with a right-click: **Start** / **Pause** / **Resume**, **Open window** and **Hide floating timer** (P-109). A single left click on it does nothing, so moving it or touching it by accident cannot stop a session; dragging moves it and a double-click opens the window.
- The menu has a status line that cannot be clicked (for example "Focus · Running · about 12 min left"), then **Start** / **Pause** / **Resume**, **Open window**, **Show floating timer** / **Hide floating timer**, **About Fermatock** and **Quit**. Start and pause are in the menu because they only had to be connected to the action the main window already has.
- The tooltip is updated by the minute, as in "Fermatock · Focus · about 12 min left", and so is the status line of the menu while a session is running (P-35). Reason: an app hidden in the tray should not wake up every second.
- When a session ends, the only signals besides the sound are the **shape of the tray icon and its tooltip** (D-08). If the session ends while the window is hidden, the dot in the middle of the icon becomes a check mark, and it changes back when the window is opened or a session is started (P-36). The difference is one of shape, not of color. The app does not open its window by itself, does not flash the taskbar button and does not use Windows notifications. If the main window is visible, the status line on the screen changes.
- Reason: with the PC muted, or the sound missed, and the window hidden in the tray, there would be no way to tell that a session ended. The signal still must not interrupt what the user is doing. Rejected: a setting, off by default, that opens the main window on completion.
- Known limit: Windows 11 puts a new tray icon into the overflow area of hidden icons. To keep the icon visible on the taskbar the user has to drag it out once.

## Closing and minimizing the window (P-12)

- The close button and `Alt+F4` hide the window to the tray. This is the default. The setting **Closing the window quits the app** changes it; then closing does the same as **Quit** in the tray menu, and a session in progress is saved as paused (P-53).
- The minimize button minimizes to the taskbar as usual.
- The first time the window is closed, it stays open and shows a notice inside the window, with a **Hide to tray** button, that says the timer keeps running in the tray. From the second time on, closing hides the window at once (P-31). No Windows notification is used.
- The window title carries the remaining time, as in "12:34 · Focus — Fermatock". It can be read by pointing at the taskbar button.

## Single instance (P-13)

- Starting the app a second time brings the existing window to the front, and the second process exits.
- Exception: when the app is already running and the second start is the automatic one at sign-in (see the next section), no window is shown (P-69).

## Start with Windows (P-68)

- The setting **Start when I sign in to Windows** is off by default. When the app is started this way, it shows no window and starts in the tray.

## Windows version and installation (P-14)

- The target is Windows 11 on x64. The installer does not install on anything else. ARM64 is out of scope.
- The app is installed per user and needs no administrator rights.
- No code signing certificate is bought. On another PC the installer can therefore trigger a SmartScreen warning. The README explains how to get past the warning and how to compare the SHA-256 of the download. Someone who builds the app from source is hardly affected.

## Do not disturb during a focus session (D-29)

- The setting **Do not disturb while focusing** is off by default and marked experimental. When it is on, Windows' Do not disturb is on only while a focus session is really running. It goes back on pause, reset, the end of the session, sleep, shutdown and quit.
- If Do not disturb was already on, or the user changes it during the session, the user's choice stays.
- The timer never depends on it. If Windows refuses, Settings says so and nothing else changes.
- Details, including what it cannot do, are in [do-not-disturb.md](do-not-disturb.md).

## The key for every program (D-30)

- The setting **Start or pause from any program** is off by default. When it is on, one key combination starts, pauses and resumes the timer whichever program is in front. It does nothing else, and no window opens. Pressing it plays the click sound, the same as `Space` in the window, because nothing else tells that it worked.
- The combination is `Ctrl+Alt+Shift+Space` until the user chooses another (P-107). If another program already has the combination, Settings says so.
- The app does not watch the keyboard. Windows is told the one combination and reports only that one.

## Network use (D-26)

- The app goes online only to check for a new version, and the check can be turned off in Settings. With the check off, the app makes no connection at all. Every feature works without an account and without the internet.
- The first check is made 3 minutes after the app starts, and then once a day. A failed check is not reported; the app tries again the next day.
- A new version is announced only by a dot on the Settings button and one row at the top of Settings. No window opens, no sound plays, and keyboard focus does not move. News that arrives while a focus session exists, a paused one included, is shown after that session ends.
- Details are in [update-notice.md](update-notice.md).

## Sounds (P-16)

- The sound for a finished session is chosen from a few built-in sounds. Loading a sound file of the user's own is not supported.
- The sounds are synthesized by the app's own code, so no licensing question arises.
- A sound is played once per finished session, after the completion is saved (see [Sleep, shutdown and crashes](#sleep-shutdown-and-crashes-d-04)).

## Data location and protection (P-17)

- The data is in `%APPDATA%\Fermatock\`, in one database file, `takt.db`. The uninstaller does not delete it.
- Once a day, at the first start of that day, a copy of the database file is made in the `backups` folder. The 3 most recent copies are kept.
- If the database file cannot be opened because it is damaged, the app renames that file and keeps it, starts with a new file, and says on the screen what happened and where the old file is. It never overwrites the file silently. The notice has a button that restores the most recent backup; nothing is restored unless the user presses it, and the file that the backup replaces is kept as well (D-15).
- The schema version is recorded in the file. When the version goes up, the migrations are applied in order at startup.

## Other decisions, and what was left out

Other decisions:

- **Interface language (D-07).** English, Korean, Japanese, Simplified Chinese and Traditional Chinese. The app follows the Windows language preferences at first, and the language can be changed in Settings. The strings are kept together so that a language is easy to add; see [translating.md](translating.md).
- **Name (D-27).** The app is called Fermatock. Its earlier name, Takt, was dropped before the first public release because an app for the same purpose and a registered software trademark already used it. The old name remains in a few places such as `takt.db`; see [rename.md](rename.md).
- **Themes (P-04).** The first version had three choices: System, Light and Dark. Colors chosen by the user were added later (P-67).
- **Performance targets (D-12).** No figure is fixed as a target without a basis. The targets were set from measurements; see [architecture.md](architecture.md).

Decided against:

- Preset length buttons on the main screen (D-06).
- Splitting the time of one session between tasks, or recording it twice (D-02).
- A button to skip a break (P-03).
- Resuming a session automatically after sleep (D-04).
- Resetting the cycle counter at midnight, or never resetting it automatically (D-03).
- Windows notifications, opening the window or flashing the taskbar button when a session ends (D-08).
- Totals and charts in History (P-15), and deleting many records at once (D-09).
- Loading sound files of the user's own (P-16).
- Vim keys on by default (D-05), count prefixes, search and Visual mode.
- Reordering tasks by dragging. With the mouse a task is moved with the ↑ and ↓ buttons on its row (P-32).
- A code signing certificate, and support for ARM64 or for Windows versions before 11 (P-14).

Postponed:

- Collapsing and expanding the whole task list. It does not exist yet, and the keys `z` and `Ctrl+L` are kept free for it (P-46).
