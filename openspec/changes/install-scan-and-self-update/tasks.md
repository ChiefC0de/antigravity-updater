# Tasks

- [x] Add `MAKE_AGY_GITHUB_REPO` and `MAKE_AGY_AUTO_SELF_UPDATE` to `src/core/config.rs` with tests
- [x] Add `src/system/discovery.rs` to scan existing `Antigravity-x64` / `Antigravity-arm64` installs and generate `.env` / `~/.bashrc` guidance, with unit tests
- [x] Add `src/install/self_update.rs` and HTTP helpers in `src/install/http.rs` for GitHub Releases check, download, SHA-256 verification, and atomic binary swap, with unit tests
- [x] Wire discovery guidance and automatic/explicit `self-update` into `src/service.rs` and `src/cli/mod.rs`
- [x] Add `scripts/install.sh` and `.github/workflows/release.yml`
- [x] Update `.env.example`, `README.md`, `Cargo.toml` metadata (repository, version `1.2.0`)
- [x] Run Docker `fmt-check`, `clippy`, and `test` gates
- [x] Commit changes, tag `v1.2.0`, configure `origin` remote, and report GitHub publishing instructions
