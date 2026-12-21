# Proposal

## Summary
1. Detect existing `Antigravity-x64` / `Antigravity-arm64` installations on the machine and explain clearly what to replace or add in `.env` and `~/.bashrc`.
2. Support installing and automatically self-updating `make-agy` from prebuilt GitHub Releases (`ChiefC0de/antigravity-updater`).

## Why
- Users who already unpacked Antigravity manually (e.g. under `~/AI-Workspace/Antigravity/Antigravity-x64` or `/opt/Antigravity-x64`) may run `make-agy` with the default `~/.local/share/antigravity-desktop` and end up with duplicate installs or confusion about what to put in `.env` / `~/.bashrc`.
- Keeping `make-agy` itself up to date should happen automatically from prebuilt GitHub Releases, with an install script and CI release workflow.

## Scope
- `src/system/discovery.rs`: pure + root-parameterized scanner for existing `<arch.dir_name()>` installations and `.env` / `~/.bashrc` remediation guidance.
- `src/install/self_update.rs`: GitHub Releases lookup, asset URL validation, SHA-256 verification (when `SHA256SUMS` asset is present), and atomic binary replacement.
- `src/core/config.rs`: add `MAKE_AGY_GITHUB_REPO` (default `ChiefC0de/antigravity-updater`) and `MAKE_AGY_AUTO_SELF_UPDATE` (default `true`).
- `src/service.rs` & `src/cli/mod.rs`:
  - Include discovery warnings/guidance in `check`, default flow, `install`, and `update`.
  - Add `make-agy self-update` subcommand and automatic self-update check on normal runs (skipped for `--json`, `completions`, and `self-update`).
- `scripts/install.sh` & `.github/workflows/release.yml`: one-line install script and automated GitHub Release build pipeline.
- Documentation (`.env.example`, `README.md`) and unit/integration tests.
