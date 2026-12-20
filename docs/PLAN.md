# make-agy — Notes & Plan

Small inline Rust CLI to install, update, and roll back Antigravity Desktop on Linux, and to keep the `agy` CLI updated. Google ships only `.tar.gz` on Linux while Electron's updater needs AppImage.

## Scope
- Install and update `linux-x64` / `linux-arm64`: download, verify, extract, stop the app, atomic swap.
- Crash recovery via `<INSTALL_DIR>/.make-agy/state.json`: checkpoint each stage and offer resume, rollback+clean, or clean on the next run.
- Rollback: keep N old versions (default 2) under `.make-agy/backups/<version>/` using `rename`.
- Running process detection through `/proc/*/exe` under `APP_DIR`: prompt interactively, then SIGTERM → wait → SIGKILL; refuse in non-interactive mode unless `--kill` is passed.
- `.desktop` launcher entry + icon pulled from `resources/app.asar`, optional detached launch after update.
- `agy update` and plugin import (`agy plugin import claude|gemini`, then `agy plugin list`).
- Shell completions via `clap_complete`.
- Download tarball into a temp dir and delete after install unless told to keep it.

## Local findings
- Installed binary is `antigravity` (v2.39.0); the 2.42.0 tarball ships `antigravity-app`, so check for either name.
- `Antigravity-x64/version` is just the Electron version (44.9.1). The real app version lives in `resources/app.asar` → `package.json.version`, with fallbacks to `.installed-version` and `main.log`.
- Download URLs are scraped from `https://antigravity.google/download/` matching `storage.googleapis.com/antigravity-public/antigravity-hub/<ver>-<id>/<arch>/Antigravity.tar.gz`.
- Google doesn't publish checksums, so rely on HTTPS + host/path allowlist + `Content-Length` + safe extraction, with optional `MAKE_AGY_SHA256`.

## CLI
`make-agy` (status + Y/n update prompt) · `check` · `install` · `update [--force] [--kill] [--yes]` · `rollback [VERSION]` · `list` · `agy` · `desktop` · `migrate` · `recover` · `completions <shell>`. Global flags: `--install-dir`, `--env-file`, `--json`, `--yes`.

## Config
Precedence: CLI flags > `MAKE_AGY_*` env > `--env-file` > `$XDG_CONFIG_HOME/make-agy/.env` > `./.env` > defaults. `.env.example` is tracked; `.env` is gitignored.

## Crates
`clap`, `clap_complete`, `cliclack`, `console`, `tokio`, `reqwest` (rustls, stream), `flate2`, `tar`, `sha2`, `semver`, `serde`, `serde_json`, `dotenvy`, `dirs`, `nix`, `regex`, `url`, `thiserror`, `chrono`.
Dev: `rstest`, `mockall`, `wiremock`, `tempfile`, `assert_cmd`, `predicates`.

## Layout (`src/`)
- `lib.rs`, `main.rs` — crate root and binary entrypoint
- `core/` — `domain.rs`, `error.rs`, `config.rs`
- `install/` — `http.rs`, `archive.rs`, `fs_ops.rs`
- `system/` — `process.rs`, `desktop.rs`, `agy.rs`
- `cli/` — `mod.rs`, `ui.rs`
- `service.rs` — high-level use cases (I/O behind traits for tests)

## State machine
`Downloading → Verifying → Extracting → StoppingProcess → Swapping → Finalizing → done`. `state.json` is written atomically (temp → fsync → rename) before each stage. If swapping fails, the backup is moved back immediately.

## Security notes
HTTPS only; host/path allowlist; reject absolute paths, `..`, escaping links, and device/FIFO entries in tarballs; verify root dir and executable; never kill our own PID.

## Checks & tests
No `unwrap`/`expect`/`panic!` outside tests. Before tagging: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
Tests cover version parsing, URL allowlist, config precedence, ASAR reading, tar traversal/symlinks, state/backup pruning, HTTP Range resume & SHA mismatch (`wiremock`), recovery/rollback (`tempfile`), and CLI smoke tests (`assert_cmd`).
