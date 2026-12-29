# Contributing

Thanks for helping. Keep changes small and focused.

## Setup

```sh
cargo test --workspace      # Rust core and CLI
scripts/build-app.sh        # SwiftUI app (needs Xcode and xcodegen)
```

All tests must pass before you open a pull request.

## Checks before a merge

`main` needs three results: `rust`, `linux` and `macos`. GitHub runs the first two on Linux. The `macos` result can come from either place:

- **GitHub:** the `app` job runs `scripts/check-macos.sh` on every pull request. When it passes or fails, the `macos-status` workflow reports it as `macos`. If the job gets no machine, nothing is reported: rerun it.
- **A maintainer's Mac:** `scripts/ci-local.sh BRANCH` runs the same script on the newest pushed commit of that branch, in a separate checkout, and reports `macos`. Without a name it takes the current branch. It is faster because it does not wait for a machine. The branch must have the newest `main` in it.

The newest result counts. Read a red `app` job before you report a local pass over it.

A pull request from a fork always waits for GitHub. `ci-local.sh` checks only branches of this repository. But if you check out a fork's code, its copy of the script can do anything. So do not check out a fork on your Mac to run it, and start `ci-local.sh` from your own branch or from `main`.

## Where things live

- `crates/core/src` — parsers, cache, pricing, aggregation, limits, report.
- `crates/core/tests` — integration tests. Test data is synthetic. Never commit real logs, tokens or account ids.
- `app/Sources` — SwiftUI shell. Keep logic in Rust and keep the shell thin.

## Add a new tool

For a tool that keeps usage in files that grow (for example JSONL logs):

1. Add a variant to `Tool` in `crates/core/src/event.rs`.
2. Create `crates/core/src/parsers/<tool>.rs`. Implement the `FileSource` trait from `parsers/mod.rs`: `tool`, `discover(folder)` and `parse(path, from_offset)`. `folder` is the folder of one account, for example `~/.claude`. Follow `claude.rs`. In `accounts.rs`, add the default folder to `default_folder` and the names of the logs to `log_locations`. Without a default folder, the cache never reads the tool.
3. List your source in `file_sources()` in `parsers/mod.rs`. The cache does the rest: offsets, dedup, pricing, aggregation.
4. Add synthetic fixtures and tests in `crates/core/tests`. Never use real logs.
5. If prices are missing, run `scripts/update-prices.sh`. It takes the newest LiteLLM list and replaces the whole file, so do not edit prices by hand. Then check the changed prices on the provider's page.
6. Document what the parser reads in the README table.

A tool that keeps usage in a database (OpenCode) or needs extra clean-up (the Codex thread fallback) does not fit the trait. Add a named step to `Cache::refresh` instead.

## Rules

- Never print or store a token. Tests already check that errors do not echo one.
- Private endpoints need an off switch and a plain note in the README.
- Commit messages use Conventional Commits (`feat:`, `fix:`, `docs:`).
