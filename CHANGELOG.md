# Changelog

All notable changes go here. Format: [Keep a Changelog](https://keepachangelog.com/). Versions follow [SemVer](https://semver.org/).

## [Unreleased]

- Added: prices for Claude Opus 5.6, Claude Sonnet 5.6, GPT-6.2 Astra, GPT-6.2 Sol, GPT-6.3 Astra and other new models. Their past usage had no cost and now gets one.
- Changed: `gpt-5.6-sol` and `gpt-5.6` cost $5 input and $30 output per million tokens again, because OpenAI ended the lower price on November 30. The app has one price per model, so usage from August 21 to November 30 now shows a cost that is too high. A few other models also changed price. LiteLLM no longer has a price for some rarely used ones, so new usage of those has no cost.
- Changed: the app keeps only the price fields it reads, so it is smaller and `aium` starts faster.

## [0.1.13] - 2026-12-28

- Added: cost per account. If you use a second Claude Code or Codex login in its own folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`), add that folder in Settings, under Accounts. The popover, `aium summary` and the JSON field `by_account` then show each account. With one account, the popover and the table look the same, and `by_account` is empty. Usage that the app already counted belongs to the default account. The app reads only the usage files in the folder (for Codex, also its `state_5.sqlite`): no login and no email. Plan limits are not split by account yet.
- Fixed: the Codex cost could be far too high. Codex compresses older session files, and the app did not read compressed files in `sessions/`. For those sessions it used a rough count from `state_5.sqlite`, which priced every token as new input, although most of them came from the prompt cache. The app now reads these files, and also uncompressed files in `archived_sessions/`. After the update it reads all Codex files again once. With many sessions this can take a minute, and your past Codex cost can change.
- Fixed: a forked Codex session could be counted under its parent, or count twice.
- Fixed: when a Codex update changed the format in the middle of a session file, the app lost the older part.
- Fixed: the rough count of a Codex session without a file did not grow.
- Fixed: a refresh could take minutes after a price change, because the app saved each priced message on its own. It now saves them together.
- Fixed: the Settings window opened behind other windows. "Settings…" now always brings it to the front. While it is open, the app has a Dock icon and shows in ⌘-Tab, so you can find it. Both go away when you close it.
- Fixed: the Homebrew command that the app copies did nothing when `brew update` failed, for example because of an old tap that no longer exists. The upgrade now runs anyway.

## [0.1.12] - 2026-12-27

- Added: a line in the popover when a newer version is out. It links to the release page. For a Homebrew install, you can also copy the upgrade command. It is off by default: turn it on in Settings, under Updates. Once a day the app asks the public GitHub API for the newest version number. If that fails, it tries again after an hour. It sends no login and no usage data, and it installs nothing.

## [0.1.11] - 2026-12-27

- Added: a streak under the limits of each tool, for example "6 days in a row under your limit". It starts to count when you update, because the app did not store daily peaks before.
- Fixed: a limit notification could repeat when the provider moved the reset time by a few seconds. Reset times within 60 seconds now count as the same window, the same rule as for event hooks. A full list of sent alerts now forgets the oldest one first, not a random one, and limit alerts no longer make the monthly budget alert repeat.

## [0.1.10] - 2026-12-26

- Added: "Prompt cache saved you about $X" line in the popover and in `aium summary`, with the JSON fields `cache_saved_usd` and `cache_saved_incomplete`. It is cache-read tokens times the gap between the input rate and the cache-read rate, at base rates, so it is an estimate. A model with no price makes it "at least".
- Added: event hooks. A `hooks.json` file in the data folder runs a program of yours on `quota_low`, `quota_reset` and `refresh_failed`. The program starts directly, with no shell, with a short environment and a 10 second limit. The app reads no remote config and sends nothing.
- Changed: ureq 3.6.0, and the month projection compiles clean under clippy 1.101. Behaviour is the same.

## [0.1.9] - 2026-12-20

- Removed: all comments from the code. Behaviour is the same.
- Changed: the app shows Claude limits from a fresh status line capture first. It then makes no Keychain read and no network call for Claude, so the password prompt does not appear.

- Added: `aium statusline` and `aium limits`. Claude Code passes its official 5-hour and weekly limits to the status line command. `aium` saves them, so the app and the CLI show real limits with no network call and no token. `aium statusline` prints a line like `5h 93% · week 41%` and never scans logs. `aium limits` lists live windows, prints `stale` in its JSON, and exits with code 10, 11, 20 or 30 for a script to act on.

## [0.1.8] - 2026-12-18

- Changed: the Rust code now follows edition 2024 with private modules and explicit exports. Behaviour is the same.
- Changed: updated serde, serde_json, jiff, zstd and rusqlite.
- Fixed: a "403" answer was shown as an expired login. It now says the server refused the request and that the login may be fine. Only a "401" says the login expired.
- Fixed: the "login expired" message named both Claude Code and Codex. Each tool now gets its own message and its own next step.
- Fixed: after a "login expired" answer the app kept the old Claude token for 30 minutes, even when Claude Code had already refreshed it. The app now notices that the Keychain item changed (without a prompt) and reads the new login at once.
- Added the macOS status code to the Keychain trace, so a failed read says why.
- Fixed: long prompts cost too little. Some models charge more for the whole request over a size (Claude Haiku 5.5 over 100K tokens, GPT-5.5, GPT-5.4 and GPT-5.6 over 272K). The app now uses those prices, and recalculates stored costs once. A price override file for such a model must list the long-prompt keys too, or they are dropped.
- Fixed: macOS asked for the login password again and again. The app now reads the Claude Code login through `/usr/bin/security`, the tool Claude Code itself uses, so no password is normally needed. The direct read stays as a fallback. A "Deny" or a locked Keychain no longer brings a second dialog.

## [0.1.7] - 2026-11-26

- Fixed: macOS asked for Keychain access again and again. When the Claude login had expired, the app read the Keychain on every 5-minute poll and found the same expired token each time. It now waits 30 minutes before it reads again, and keeps showing "login expired" in between.
- Fixed: the app now remembers which Keychain item held the login and reads only that one, so one prompt, not one per item.
- Added a trace of every Keychain read to the macOS log (no token, no account name). Read it with `/usr/bin/log show --last 1h --predicate 'subsystem == "app.aiusagemeter.AIUsageMeter"'`.

## [0.1.6] - 2026-11-24

- Fixed: the app reported version 1.0 whatever the release. It now reports the release version, and the build fails if the two differ.

## [0.1.5] - 2026-11-24

- Added an app icon: a gauge over usage bars.

## [0.1.4] - 2026-11-24

- The release build is now notarized by Apple and the ticket is stapled, so macOS opens it without a warning.
- Fixed: earlier builds were signed with a debug entitlement (`get-task-allow`). Apple refuses to notarize that. The build now drops it and fails if it comes back.

## [0.1.3] - 2026-11-23

- Not released. Apple rejected the build because of the debug entitlement. Use 0.1.4.

## [0.1.2] - 2026-11-23

- Fixed: the popover no longer grows taller than the screen. The content scrolls and the footer stays in view.
- CI now also runs the Swift tests as x86_64, so the Intel part of the universal app is exercised.
## [0.1.1] - 2026-11-23

- Fixed: the `.sha256` file now works with `shasum -c` (it held a `dist/` path before).
- Fixed: Claude plan limits disappeared when Claude Code left two items in the Keychain and macOS returned the one with no login. The app now tries every item, newest first.
- Added Swift unit tests (Keychain item choice, JSON contract with the Rust core), run in CI.
- Fixed: a changed price (a `prices.json` override or a new bundled table) now reprices past events. Before, only events with no price were updated.

## [0.1.0]

First public release. It includes:

- Usage and cost for Claude Code, Codex and OpenCode, with optional OpenRouter key usage.
- Today, 7-day and month views; totals by tool, model and project; live sessions; daily chart.
- Plan limits for Claude and Codex (opt-in), with a straight-line run-out forecast.
- Notifications at 75% and 90% of a window and on forecast run-out (opt-in).
- Monthly budget with a month-end projection.
- Click a session to jump to its terminal.
- Daily Obsidian notes.
- Provider status (opt-in): an incident line for Claude and OpenAI, from their public status pages.
- `aium` command-line tool, with `--json` and a one-line `--oneline` output for status lines.
- Privacy section in Settings, and `aium privacy`: show which telemetry, error-report and feedback switches are set for Claude Code, Codex, OpenCode and Gemini CLI, and how to turn them off.
- `aium privacy --disable` and a Settings button: turn off those switches with a diff, a backup and a confirm step.
- `docs/what-tools-send.md`: a measured record of what Claude Code and Codex sent in one run.
- Universal macOS build (Apple Silicon and Intel), signed and notarized DMG through the release workflow.
