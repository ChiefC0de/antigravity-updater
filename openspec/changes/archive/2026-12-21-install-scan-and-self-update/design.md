# Design

## Existing Installation Discovery
- New module `src/system/discovery.rs`.
- Inputs (passed as args for testability): `home: &Path`, `arch: Arch`, `configured_install_dir: &Path`, `extra_roots: &[PathBuf]` (e.g. `/opt`, `/usr/local/share`), `path_env: Option<&str>`, `bashrc_text: Option<&str>`.
- Candidate discovery order (deduplicated by canonicalized path when possible, otherwise raw path):
  1. Configured `<install_dir>/<arch.dir_name()>`
  2. Parent of `Exec=` from `<home>/.local/share/applications/antigravity.desktop` (if it ends with `<arch.dir_name()>`)
  3. Direct children under well-known roots: `home/AI-Workspace/Antigravity`, `home/AI-Workspace`, `home/Applications`, `home/Downloads`, `home/.local/share`, `home/.local/opt`, `home/opt`, `extra_roots`
  4. One-level-deep subdirectories of `home` (e.g., `~/<dir>/<arch.dir_name()>`)
- Each candidate is considered an installation if it is a directory and `archive::find_executable(dir)` succeeds.
- Guidance generation (pure function):
  - `.env` recommendations:
    - If configured dir has no install and exactly one other install is found: recommend adding/replacing `MAKE_AGY_INSTALL_DIR=<parent>`.
    - If multiple installs are found: list all with versions and recommend setting `MAKE_AGY_INSTALL_DIR=<chosen_parent>` and removing unused copies.
  - `~/.bashrc` recommendations:
    - If `~/.local/bin` is missing from `PATH` or `~/.bashrc` does not export `$HOME/.local/bin`: recommend adding `export PATH="$HOME/.local/bin:$PATH"`.
    - If `~/.bashrc` already contains `MAKE_AGY_INSTALL_DIR=...` pointing elsewhere: explicitly explain to replace that line (or remove it and keep the setting only in `.env`).
- Integrated into `CheckReport` (JSON field `discovered_installs` + `config_advice`) and printed in non-JSON mode during `check`, default flow, `install`, and `update` whenever external/duplicate installs or missing config hints exist.

## GitHub Releases Self-Update
- Config keys in `src/core/config.rs`:
  - `MAKE_AGY_GITHUB_REPO` (default `ChiefC0de/antigravity-updater`, validated as `owner/repo`)
  - `MAKE_AGY_AUTO_SELF_UPDATE` (default `true`, boolean)
- New module `src/install/self_update.rs` (or HTTP helpers in `src/install/http.rs` + pure parsing/replacement in `src/install/self_update.rs`, keeping async confined to `src/install/http.rs`).
- GitHub API endpoint: `https://api.github.com/repos/<owner>/<repo>/releases/latest` (or overridden base URL for tests via parameter).
- Asset naming convention matching `.github/workflows/release.yml`:
  - `make-agy-linux-x64.tar.gz` (for `Arch::X64`)
  - `make-agy-linux-arm64.tar.gz` (for `Arch::Arm64`)
  - `SHA256SUMS` (optional checksum manifest; verified whenever present)
- URL allowlist for self-update downloads: `https://github.com/`, `https://objects.githubusercontent.com/`, `https://release-assets.githubusercontent.com/`, `https://api.github.com/`.
- Binary replacement: extract `make-agy` from tarball to a temp file in the target executable's parent directory, set mode `0o755`, and `fs::rename` over the target path (atomic on Linux even while running).
- Automatic self-update on startup:
  - Runs in `cli::dispatch` when `cfg.auto_self_update` is `true`, not `--json`, not `completions`, and not `self-update`.
  - Best-effort: network errors / offline / rate limits log a warning and do NOT block the user's command.
  - When a newer version is installed automatically, notify the user clearly (`Updated make-agy: <old> -> <new>`) and continue running the requested command.
  - `make-agy self-update` runs explicitly and returns errors on failure (supports `--json`).

## Distribution
- `scripts/install.sh`: POSIX shell installer downloading the latest release tarball + `SHA256SUMS` from GitHub Releases into `~/.local/bin/make-agy` and printing `~/.bashrc` guidance if needed.
- `.github/workflows/release.yml`: builds release binaries for `x86_64-unknown-linux-gnu`, packages `make-agy-linux-x64.tar.gz`, generates `SHA256SUMS`, and publishes the GitHub Release on `v*` tags.
