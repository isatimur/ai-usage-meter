# AI Usage Meter

[![CI](https://github.com/isatimur/ai-usage-meter/actions/workflows/ci.yml/badge.svg)](https://github.com/isatimur/ai-usage-meter/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/isatimur/ai-usage-meter)](https://github.com/isatimur/ai-usage-meter/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A macOS menu-bar app that shows what your AI coding tools cost and how much of your plan limits you have used.

- **Tools:** Claude Code, Codex, OpenCode. OpenRouter key usage is optional.
- **Views:** today, 7 days, month. Totals by tool, model and project, and by account if you have several. A session list with live sessions.
- **Several accounts:** add the folder of a second Claude Code or Codex login to see its cost on its own line. See [Several accounts](#several-accounts).
- **History stays:** Claude Code deletes its logs after 30 days by default. What the app has already read stays in its own cache, so a deleted log does not remove its usage from your totals. The app cannot recover logs that Claude Code deleted before the app read them.
- **Plan limits:** the 5-hour and weekly windows for Claude and Codex (opt-in; read the [warning on unofficial endpoints](#plan-limits-use-unofficial-endpoints) first).
- **Forecast:** under each limit bar, "at this pace the limit runs out in 1 h 49 min, before the reset", shown only when you are on pace to run out. It is a straight-line estimate.
- **Streak:** "6 days in a row under your limit", for each tool. A day counts when the app read that tool's limits on that day and saw no window at 100%. A day with no reading ends the streak. The app cannot see a limit that you hit while it was closed, or a window that the source does not report (the status line gives only the 5-hour and weekly windows). The app keeps one daily peak per window on your Mac.
- **Daily chart:** one bar per day for the 7-day and month views, with the most expensive day highlighted.
- **Jump to the terminal:** click a session to open the terminal that runs it. It matches the running `claude` or `codex` process by working directory, then selects the tab (Terminal.app) or brings the owning app forward (iTerm, Ghostty, Warp, VS Code).
- **Monthly budget:** set a dollar budget and see the projected month-end cost. It alerts once per month when you are on pace to exceed it.
- **Alerts (opt-in):** a notification at 75% and 90% of a window, and when the forecast says you will run out. Each alert fires once per window.
- **Obsidian:** one Markdown note per day, written to a folder you choose.
- **Privacy check:** Settings and `aium privacy` show which telemetry, sharing and feedback switches are on for Claude Code, Codex, OpenCode and Gemini CLI, and how to turn each off.
- **Provider status (opt-in):** a line in the popover when Claude or OpenAI report an incident, read from their public status pages.
- **New versions (opt-in):** a line in the popover when a newer version is out. It links to the release page. For a Homebrew install, you can also copy the upgrade command. The app never installs anything itself.

## How it differs

[CodexBar](https://github.com/steipete/CodexBar) covers far more providers, and has widgets and a Linux app. If you need Cursor, Copilot or other services, use it. This project makes a narrower promise:

- **Local logs first.** Usage and cost come from the logs your tools already write. It does not read browser cookies, and does not need Full Disk Access. It reads your process list only when you click a session, to find that session's terminal.
- **Network is opt-in and named.** Plan limits (your own login token), provider status (public pages) and the new version check (public GitHub API) each have their own switch, off by default. OpenRouter key usage runs only if you enter a key. The table below lists everything it reads.
- **It checks the tools, too.** `aium privacy` shows which telemetry, error-report and feedback switches Claude Code, Codex, OpenCode and Gemini CLI have on, and can turn them off with a diff and a backup. [docs/what-tools-send.md](docs/what-tools-send.md) records what Claude Code and Codex sent in one run. It did not test whether the switches stop that traffic.
- **A status line.** `aium summary --oneline` is built for a shell prompt or the Claude Code `statusLine`.
- **A Rust core.** Rust library with a C ABI, tested on Linux too. A new tool is one `FileSource` parser.

<img src="docs/screenshot.png" alt="The popover with demo data" width="380">

The screenshot uses made-up demo data (`--demo`).

Usage and cost are computed on your Mac from local logs. The cost is an estimate: tokens times public API prices. It is not your bill, and on a subscription the bill differs.

## Architecture

- `crates/core` — Rust library (`aium_core`): log parsers, cache, pricing, aggregation, limits, report. Exposes a small C ABI (`crates/core/include/aium.h`).
- `crates/cli` — `aium`, a command-line front end for the same core.
- `app/` — thin SwiftUI menu-bar shell. It calls the core through the C ABI.

## Install

With Homebrew:

```sh
brew install --cask isatimur/tap/ai-usage-meter
```

Or download the DMG from the [latest release](https://github.com/isatimur/ai-usage-meter/releases/latest). It is universal (Apple Silicon and Intel), needs macOS 14 or newer, and is signed with a Developer ID and notarized by Apple, so Gatekeeper accepts it. Each release lists the SHA-256 of the DMG.

The command-line tool: `cargo install --path crates/cli` (binary `aium`).

## Command line and status line

```sh
aium summary --range week            # table by tool, account (if several), model and project
aium summary --range month --json    # the same data as JSON
aium summary --oneline               # today $4.21 · claude $3.10 · codex $1.11
```

```sh
aium privacy                         # which telemetry and feedback switches are set
```

`aium privacy --disable` shows what it would change (a diff, nothing written). Add `--yes` to apply it. It turns off the telemetry, error-report, survey and feedback switches in each tool's own config, saves a backup next to each file first, and refuses to touch a file it cannot edit safely. Settings has the same button.

Without `--disable`, `aium privacy` only reads your local config and environment. It sends nothing and captures nothing. It shows the switches a tool ships, not what the tool sends: only a traffic capture can show that. For one recorded capture, see [docs/what-tools-send.md](docs/what-tools-send.md).

`--oneline` is made for a shell prompt or a status line. A trailing `+` on an amount means some models have no price yet. To show it in the Claude Code status line, add this to `~/.claude/settings.json`:

```json
{ "statusLine": { "type": "command", "command": "aium summary --oneline" } }
```

## Official limits from Claude Code's status line

Claude Code hands its real 5-hour and weekly limits to the status line command. `aium` saves them. It makes no network call and needs no token. Add this to `~/.claude/settings.json`:

```json
{ "statusLine": { "type": "command", "command": "aium statusline" } }
```

`aium statusline` saves the limits and prints one line, for example `5h 93% · week 41%`. It reads no logs, so it is instant. It ignores read and save errors, so a bad capture never breaks your status line. A payload with no limits never replaces a good capture. To see cost in the status line, use `aium summary --oneline` instead.

`aium` writes the capture to `~/Library/Application Support/ai-usage-meter/claude-rate-limits.json` with mode 0600.

- `aium limits` prints a table: window, percent, time to reset, pace.
- `aium limits --json` prints the same data as JSON.
- `aium limits --warn 80` warns from 80 percent. The default is 90. The value must be a number from 0 to 100.

The JSON has these fields: `schema_version`, `source`, `captured_at_ms`, `stale`, and `windows` (each with `label`, `percent`, `resets_at_ms`, `pace`). Only windows that have not reset yet are listed.

| Exit code | Meaning |
|-----------|---------|
| 0 | All windows are under the warn percent |
| 10 | At least one window is at or over the warn percent |
| 11 | At least one window is at 100 percent |
| 20 | The capture is older than 10 minutes, or all windows have reset |
| 30 | No capture yet |
| 2 | Usage error or other failure |

The output is still printed for codes 10, 11 and 20.

## Several accounts

Claude Code and Codex can keep a second login in its own folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). Add that folder in Settings, under Accounts, and give it a name. The popover and `aium summary` then show the cost of each account.

The list is in `~/Library/Application Support/ai-usage-meter/accounts.json`. You can also write it by hand:

```json
{
  "accounts": [
    { "tool": "Claude", "name": "Personal", "folder": "~/.claude" },
    { "tool": "Claude", "name": "Work", "folder": "~/.claude-work" }
  ]
}
```

- `tool` is `Claude` or `Codex`. The app always reads the default folders, `~/.claude` and `~/.codex`. List one only to give it a name.
- The logs do not say which login wrote them. The folder is the account. If you use two logins in one folder, the app cannot tell them apart.
- A message that is in two folders counts once, for the account that the app read first.
- An entry that the app cannot use, or a folder that it cannot read, shows a line in the popover. The other accounts still work.
- Totals and the budget cover all accounts. Plan limits are not split by account: the app reads the default login. If you use `aium statusline`, Claude limits come from the account that ran it last.
- If `~/.claude` or `~/.codex` is a link to a folder in the list, its new usage goes to that account. Usage that the app counted before you added the folder stays with the default account. While the list has an error, the app does not read a linked default folder. It reads it after you repair the list.
- If you remove an account, the usage that the app already counted stays, under the path of its folder.
- The app never switches an account.

## Event hooks

The app can run a program of yours when a limit changes. Create `~/Library/Application Support/ai-usage-meter/hooks.json`:

```json
{
  "hooks": [
    { "event": "quota_low", "command": ["/Users/me/bin/notify-phone", "limit"] },
    { "event": "quota_reset", "command": ["/Users/me/bin/limit-is-back"] },
    { "event": "refresh_failed", "command": ["/Users/me/bin/login-again"] }
  ]
}
```

| Event | When it fires |
|-------|---------------|
| `quota_low` | A window reaches 75% or 90%, or its pace says it runs out. Once per level and window. |
| `quota_reset` | A window that was at 75% or more starts a new period. |
| `refresh_failed` | The limits of a tool cannot be read. Once per failure streak. `AIUM_LEVEL` is `expired` for an expired login, else `error`. |

The program gets these variables: `AIUM_EVENT`, `AIUM_TOOL`, `AIUM_WINDOW`, `AIUM_LEVEL`, `AIUM_PERCENT` and, when known, `AIUM_RESETS_AT` (epoch seconds). The only other variables are `PATH` and `HOME`.

- The path of the program must be absolute. The app starts it directly, with no shell, so write a wrapper script if you need one.
- The program has 10 seconds. Its input and output go nowhere.
- Hooks work with Claude and Codex limits and only while the app runs. A hook never switches an account or a tool. That stays your command.
- The app reads this file from disk only. It downloads no hook and sends nothing.

## Build

Requirements: Rust 1.89 or newer via [rustup](https://rustup.rs) (`rustup target add aarch64-apple-darwin x86_64-apple-darwin`), Xcode 15+, `xcodegen`. macOS 14 or newer. The Rust core and the CLI also build and test on Linux.

```sh
cargo test --workspace
scripts/build-app.sh      # universal app
scripts/package.sh        # the same, packed into dist/AIUsageMeter-<version>.dmg
```

The app lands in `target/xcode/Build/Products/Release/AIUsageMeter.app`. Local builds are signed ad-hoc. Set `AIUM_SIGN_IDENTITY` (and `AIUM_NOTARY_PROFILE` for `package.sh`) to sign with a Developer ID and notarize. The `release` workflow does this on a version tag.

`AIUsageMeter --demo --snapshot out.png` renders the popover with made-up data. Use it for screenshots.

## What it reads

| Source | Why |
|---|---|
| `~/.claude/projects/**/*.jsonl` | Claude Code token usage |
| `~/.codex/` sessions and state | Codex token usage |
| The same usage files in each account folder you add | Token usage of that account |
| OpenCode local database | OpenCode token usage |
| Keychain item "Claude Code-credentials" (read by running `/usr/bin/security`, every 5 minutes) | Claude plan limits (opt-in) |
| `~/.codex/auth.json` | Codex plan limits (opt-in) |
| `claude-rate-limits.json` in the app data folder (local, mode 0600; holds only percent and reset times) | Official Claude limits from the status line, no Keychain or network |
| OpenRouter API key (stored in your Keychain) | OpenRouter key usage (optional) |
| `status.claude.com`, `status.openai.com` (public, no login) | Incident line (opt-in) |
| `api.github.com`, latest release of this project (public, no login), once a day, or again after an hour if it fails | New version line (opt-in) |
| Process list (`ps`, `lsof`), only when you click a session | Find the terminal that runs that session |

The Claude and Codex login tokens are sent only to Anthropic and OpenAI, once per limits poll (every 5 minutes). The app holds them in memory and never writes them to disk or logs them. The app also writes: the Obsidian note to the folder you choose, your list of accounts, and its own cache.

## Plan limits use unofficial endpoints

If you set up the status line (see [Official limits from Claude Code's status line](#official-limits-from-claude-codes-status-line)), the app uses the captured Claude limits first. While a capture is under 10 minutes old, the app makes no Keychain read and no network call for Claude.

The limit bars call private, undocumented endpoints of Anthropic and OpenAI, with your own login token. They can change or stop working at any time. Using them may not be allowed by the providers' terms, and this project has not checked them. The feature has its own switch in Settings. When you turn it on, the app reads the "Claude Code-credentials" Keychain item through Apple's `/usr/bin/security` tool, which Claude Code itself uses to write it, so macOS normally asks for no password. If that read fails, the app falls back to a direct read, and macOS asks once: choose "Always Allow" only when the dialog names AI Usage Meter. If you click "Deny", or the Keychain is locked, the app does not ask again for an hour.

## Not supported

Usage tracking for Gemini, Cursor and other tools. (`aium privacy` already covers Gemini CLI's switches.) A tool that logs to files needs one small parser that implements the `FileSource` trait in `crates/core`. See `CONTRIBUTING.md`.

## Credits

Prices come from the [LiteLLM](https://github.com/BerriAI/litellm) price table (MIT). Similar projects: [ccusage](https://github.com/ryoppippi/ccusage), [CodexBar](https://github.com/steipete/CodexBar).

## License

MIT. See `LICENSE`.
