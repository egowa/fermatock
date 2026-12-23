# Discord status

The app can show its timer state as a Discord activity (Rich Presence), so that people who study together can see on Discord whether someone is focusing right now and when their break is. It works only when "Show timer status on Discord" is turned on in Settings, and it is **off by default**. This document covers what is sent and what is never sent, how it is sent, how the connection is handled, and how a wrong end time is avoided. There is no shared timer that starts together, no server and no bot.

- Decisions: D-25 and P-81 to P-85 in [decisions.md](decisions.md). No new crate was needed.
- Code: the content is built in `crates/app/src/presence.rs`; the pipe connection is `crates/platform/src/discord.rs`. The application ID is in one place, `DISCORD_APP_ID` in `presence.rs`.
- This feature does not use the network. The app only hands the state to the Discord app running on the same PC; Discord then shows it to other people over the internet. The only network access the app makes itself is the update check (see [update-notice.md](update-notice.md)).

## What is sent

| State | First line | Second line | Time |
|---|---|---|---|
| Focus running | Focusing | 2 of 4 sessions done | The end time; Discord shows the time left counting down |
| Short break running | On a break | same | same |
| Long break running | On a long break | same | same |
| Paused | Focus paused (or Break paused, Long break paused) | same | not sent |
| Ready, the app quits, the setting is turned off | the activity is cleared | | |

Besides these, the app sends the application ID and its own process ID, which the Discord protocol requires. **Task names and history are never sent.** They do not reach the code that builds the activity: the timer snapshot it receives holds no title or record, only the ID of the picked task, and that is not used.

The number in the second line is the number of finished focus sessions, the same as the cycle counter in the window ("2 / 4", `cycle_count` in the [behavior rules](behavior.md)). It grows only when a focus session runs to its end; discarding a focus session and moving to a break leaves it unchanged. Only while the count is larger than "Focus sessions per long break", which can happen after that setting is lowered, is it written as the interval itself.

The app name that friends see is the name registered for the application in the Discord developer portal. The app does not send it. If the app is renamed, change the name there (see [rename.md](rename.md)); the application ID stays the same. The ID is not a secret: it is a public number handed to Discord as it is, and no client secret is used. If `DISCORD_APP_ID` is empty, the feature and its setting disappear.

```
{"v":1,"client_id":"<application ID>"}
{"cmd":"SET_ACTIVITY","nonce":"1","args":{"pid":1234,"activity":{"details":"Focusing","state":"2 of 4 sessions done","timestamps":{"end":1797909900}}}}
{"cmd":"SET_ACTIVITY","nonce":"2","args":{"pid":1234}}                     ← clears the activity
```

When Discord answers the handshake it returns, among other things, the name of the signed-in account. The app does not read this and discards it.

The text follows the interface language and changes at once when the language is changed in Settings. The strings of the setting itself are `s-discord` and `s-discord-note` in `crates/app/ui/strings.slint`.

## Method: local IPC, used directly

The options were checked against Discord's official documentation.

| Method | Status | Decision |
|---|---|---|
| `SET_ACTIVITY` through [RPC over IPC](https://docs.discord.com/developers/topics/rpc) | The documentation is maintained and announces no removal. Only the WebSocket transport is marked "deprecated". New projects are advised to use the Social SDK | **Chosen** (P-81). It needs one named pipe and JSON, so no crate is required |
| [Discord Social SDK](https://docs.discord.com/developers/discord-social-sdk/development-guides/setting-rich-presence) | Recommended. Its documentation says that the mode without sign-in talks to the running Discord app through RPC | A C++ library with friends, voice and chat is not added for one line of status. To be reconsidered if IPC is closed |
| [Game SDK](https://docs.discord.com/developers/developer-tools/game-sdk), [discord-rpc](https://github.com/discord/discord-rpc) | Archived / deprecated | Not used |

- **The documentation contradicts itself**: the RPC page says that every command needs the user to sign in and authorize the application, while the Social SDK page says Rich Presence can be used without sign-in. The app sends without sign-in, and the real Discord app accepted it (see "Confirmed with the real Discord app").
- Update limit: 5 updates per 20 seconds (`UpdateActivity` in the Game SDK documentation). The app counts its own updates so as not to exceed this, and when updates are held back only the latest state is sent (P-83). After several presses in a short time, the last state can therefore appear about 20 seconds late.
- Time: Unix seconds. With only `end` given, Discord shows the remaining time counting down (`12:34 left` in the Social SDK documentation). The countdown is computed with the clock of the viewer's PC; if that clock is wrong, the display is off by the same amount.
- Terms: the Discord Developer Terms of Service and Developer Policy apply, and the person who registers the application agrees to them. Their content is not summarized here; read them before registering an application of your own.

## Connection

- The app opens `\\.\pipe\discord-ipc-0` to `discord-ipc-9` in turn and sends the state once the handshake is answered. The pipe is opened so that the other end cannot impersonate the user (`SECURITY_IDENTIFICATION`).
- One thread is created the first time the setting is on and there is something to show. It starts an asynchronous read and sleeps; it wakes only when the state changes, when Discord sends something, or when the connection breaks. Turning the setting off clears the activity and removes the connection and the thread (P-84).
- The UI thread only stores the new value and returns. It never waits for Discord, even when Discord is hung. Writes and the handshake have a limit of 3 seconds.
- When Discord is not running, the app looks for it again every 15 seconds, and **only while there is something to show**. If Discord refuses the application ID, the app tries again after 5 minutes.

## Avoiding a wrong end time

- The end time is recomputed as "now + time left" on every redraw, and it is sent again when it differs from what was sent by more than 2 seconds. This corrects the display after the PC clock is changed or after a short sleep that came without a notification.
- On a sleep notification the app sends the paused state and holds the sleep back for at most 0.3 seconds until it is delivered.
- Reset, skipping to another mode and the end of a session all lead to the ready state, which clears the activity. With auto-start, the activity changes to the times of the new session.
- When the app quits or Windows shuts down, the app clears the activity before exiting (waiting at most 0.3 seconds). If the process is killed, the pipe closes, and Discord is known to remove the activity in that case; this was not tried with the real Discord app.

## How it is tested

The tests never send anything to the real Discord. A run with `--data` has the feature only when `TAKT_DISCORD_PIPE=<pipe name prefix>` is set (P-85). `TAKT_DISCORD_APP_ID` replaces the application ID or, when empty, removes it.

- `crates/platform/tests/discord.rs` uses a fake Discord to cover connecting, Discord starting late, Discord quitting midway, a Discord that does not answer or does not read, a refused ID, the burst limit, answers arriving in pieces, PING, and turning off and quitting.
- `crates/app/tests/presence.rs` covers the content for each timer state, sleep, a changed PC clock, that task names are never included, and that the setting is off by default.
- `crates/app/tests/language.rs` covers the text and its length in each language and that it follows a language change at once.
- `tools/test_discord.py` runs the real executable against a fake Discord and can also measure memory and CPU.
- `tools/test_network.py`, run alongside, confirms that the feature opens no socket and loads no network DLL.

In the measurements, memory and CPU with the feature on (connected, or looking for Discord every 15 seconds) were within run-to-run variation of the feature turned off. The feature added about 54 KB to the executable.

## Confirmed with the real Discord app

One run was made against a signed-in Discord app on Windows: focus, pause, focus again, a break, and then turning the setting off.

- Discord answered every request without an error. The app did not have to sign in to Discord or be authorized by the user.
- The status appeared on the profile, no other time was shown in its place while paused, and it disappeared when the setting was turned off.
- At that time the second line showed the current session ("session 3 of 4"). It was later changed to the finished count that the window shows, and the new wording has only been checked against the fake Discord.

Not verified with the real Discord app:

- Killing the process while a session is running.
- A real sleep.
- A long break.
- That the application name registered in the Discord developer portal matches the current app name.
