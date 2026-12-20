## Context

Single Rust crate (`make-agy` binary + `make_agy` library). Background notes are in `docs/PLAN.md`; contributor conventions are in `CONTRIBUTING.md`.

## Goals / Non-Goals

**Goals:** small, testable, crash-safe updater with clear module boundaries under `src/` and pure logic separated from I/O.
**Non-Goals:** fullscreen TUI, non-Linux platforms, self-update, async outside `src/install/http.rs`.

## Decisions

- **UI:** `cliclack` + `console` with a small theme in `src/cli/ui.rs`. No `ratatui` — keep output inline and fall back to plain/JSON when stdout/stdin isn't a TTY.
- **Modules:** `core` (`domain`, `error`, `config`), `install` (`http`, `archive`, `fs_ops`), `system` (`process`, `desktop`, `agy`), `cli` (`mod`, `ui`), and top-level `service`.
- **Interfaces first:** lock down `src/core/domain.rs`, `src/core/error.rs`, and the public signatures before filling in module bodies.
- **Errors:** single `AppError` (`thiserror`) in `src/core/error.rs` with `type Result<T> = std::result::Result<T, AppError>`. No `anyhow` and no `unwrap`/`expect` outside tests.
- **Testability:** pass paths and roots explicitly (`/proc` root, apps dir, binary name) instead of reading globals so unit tests can use `tempfile`. HTTP tests use `wiremock`.
- **Cancellation:** `Cancel = Arc<AtomicBool>` flipped by a SIGINT/SIGTERM handler in `main`; long steps check it and return `AppError::Interrupted`.
- **Swap order:** `rename(app_dir → backups/<ver>)`, then `rename(staging/<root> → app_dir)`. If the second rename fails, move the backup back. Staging and backups stay inside `INSTALL_DIR` so renames remain on one filesystem.
- **Version lookup:** read `package.json` inside `app.asar` (u32 LE sizes, JSON header, offsets).
- **Edition / MSRV:** Rust edition 2024, rustc ≥ 1.85.

## Module summary

| File | Owns |
|------|------|
| `src/core/domain.rs` | `Arch`, `Release`, `Stage`, `TransactionState`, `Backup`, `Cancel` |
| `src/core/error.rs` | `AppError`, `Result` |
| `src/core/config.rs` | `Config::load`, `Config::from_lookup`, path helpers |
| `src/install/http.rs` | URL allowlist, release scraping, resumable verified download |
| `src/install/archive.rs` | safe tar.gz extraction, ASAR reading, installed-version detection |
| `src/install/fs_ops.rs` | `state.json`, atomic swap, backups, rollback, staging cleanup |
| `src/system/process.rs` | find/stop running app, detached launch |
| `src/system/desktop.rs` | `.desktop` + icon |
| `src/system/agy.rs` | `agy` version/update, harness detection/import |
| `src/cli/ui.rs`, `src/service.rs`, `src/cli/mod.rs`, `src/main.rs` | styled output, use cases, clap, wiring |

## Risks / Trade-offs

- Scraping the download page can break if the markup changes → kept isolated in `http::parse_release` with fixture tests and clear errors.
- No upstream checksum → rely on host/path allowlist, `Content-Length`, and optional SHA-256.
- `/proc` scanning only works on Linux → fine since this tool is Linux-only.
