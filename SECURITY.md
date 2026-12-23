# Security

## Reporting a vulnerability

Please report security problems privately, not in a public issue. On the repository's **Security** tab, choose **Report a vulnerability**. This opens a private report that only the maintainer can read.

Include what you found, how to reproduce it, and which version of the app you used. You can expect a first answer within a week.

## Supported versions

Only the latest release receives fixes.

## What the app does and does not do

Knowing this may help you judge a finding:

- The app has no account, no analytics and no server of its own. Tasks, history and settings stay in `%APPDATA%\Fermatock` on your PC.
- The only network connection is the update check: about once a day the app asks `api.github.com` for the latest release number over HTTPS. It never downloads or runs anything. The check can be turned off in Settings. See [docs/update-notice.md](docs/update-notice.md).
- If Discord status is turned on, the app talks to the Discord app on the same PC through a local pipe. See [docs/discord-presence.md](docs/discord-presence.md).
- The installer installs for the current user only and does not ask for administrator rights. It is not code-signed, so check the SHA-256 of the file you downloaded against the one on the release page.
