# Tasks

- [x] 1.1 Add early `if !app_dir.is_dir() { return None; }` guard in `src/install/archive.rs`
- [x] 1.2 Update `src/install/archive.rs` unit tests: add `returns_none_when_app_dir_is_missing` and create `app_dir` in `falls_back_to_installed_version_then_main_log`
- [x] 1.3 Run Docker quality gates (`cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`)
- [x] 1.4 Run `openspec validate fix-missing-app-dir-version` and archive the change
