## Why

Google only distributes Antigravity Desktop on Linux as `Antigravity.tar.gz`. The built-in Electron updater expects an AppImage, so updates never work automatically. Manual tarball updates lack crash recovery, rollback, and proper handling of running processes.

## What Changes

Add a small Rust CLI called `make-agy` with inline styled output to install, update, and roll back Antigravity Desktop, plus update the `agy` CLI. Background notes live in `docs/PLAN.md`.

## Capabilities

### New Capabilities
- `release-install`: release lookup, allowlisted download, safe extraction, atomic swap, process stop/launch.
- `recovery-rollback`: stage state persistence, recovery after crashes, backups, rollback.
- `desktop-integration`: `.desktop` entry and app icon.
- `agy-integration`: `agy update` and plugin import from other tools.
- `configuration`: layered `.env`, env vars, and CLI flags.
- `cli-shell`: subcommands, interactive/plain/JSON output, shell completions.

### Modified Capabilities
None.

## Impact

New Rust crate in the repo root. At runtime it touches `INSTALL_DIR`, `~/.local/share/applications`, and `~/.local/share/icons`.
Out of scope: Windows/macOS, the Antigravity IDE tarball, a fullscreen TUI, and self-updating `make-agy`.
