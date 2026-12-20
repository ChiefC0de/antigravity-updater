## 1. Foundation

- [x] 1.1 Set up `Cargo.toml` (edition 2024, deps, dev-deps, strict lints), `.env.example`, local `.env`, and `.gitignore`
- [x] 1.2 Add `src/core/domain.rs`, `src/core/error.rs`, `src/lib.rs`, and module stubs with public signatures
- [x] 1.3 Fetch crates and confirm `cargo check --offline` passes

## 2. Core modules

- [x] 2.1 `src/core/config.rs` — layered config loading, validation, path helpers + `rstest` unit tests
- [x] 2.2 `src/install/http.rs` — allowlist, release parsing, resumable verified download + `wiremock` tests
- [x] 2.3 `src/install/archive.rs` — safe extraction, ASAR reader, installed-version detection + traversal/symlink/asar tests
- [x] 2.4 `src/install/fs_ops.rs` — `state.json`, swap, backups, pruning, rollback, recovery helpers + `tempfile` tests
- [x] 2.5 `src/system/process.rs`, `src/system/desktop.rs`, `src/system/agy.rs` — fake `/proc`, `.desktop`, and fake `agy` tests

## 3. CLI and wiring

- [x] 3.1 `src/cli/ui.rs` — theme, status card, spinners/progress bars, plain/JSON fallback, confirm/select helpers
- [x] 3.2 `src/service.rs` — check, install/update state machine + recovery, rollback, list, agy, desktop, migrate, recover + mock tests
- [x] 3.3 `src/cli/mod.rs`, `src/main.rs` — clap subcommands, completions, signal handling, exit codes + `assert_cmd` tests

## 4. Docs and checks

- [x] 4.1 `README.md`
- [x] 4.2 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `openspec validate build-make-agy`
- [x] 4.3 Quick local smoke test: `make-agy check`, `list`, `completions zsh`
