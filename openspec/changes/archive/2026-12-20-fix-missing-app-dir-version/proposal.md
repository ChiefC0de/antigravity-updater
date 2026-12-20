# Proposal: Skip version fallback when app dir is missing

## Why

Running `make-agy list` (or `check` / `install`) against an `install_dir` that does not contain an Antigravity installation currently falls back to the global `~/.config/Antigravity/logs/main.log` (and `.installed-version`). When a user has Antigravity installed in a custom directory (e.g. `~/AI-Workspace/Antigravity`) and runs `make-agy list` with the default path (`~/.local/share/antigravity-desktop`), it misleadingly reports `Installed: 2.42.0 (/home/user/.local/share/antigravity-desktop)` even though that directory does not exist.

## What Changes

- In `detect_installed_version`, return `None` immediately when `app_dir` does not exist instead of falling back to `.installed-version` or global `main.log`.
- Update the `release-install` spec to document this behavior and add a scenario for a missing app directory.
- Update the unit tests in `src/install/archive.rs` to verify both:
  1. Missing `app_dir` returns `None` even when `.installed-version` and `main.log` exist.
  2. Existing `app_dir` without `app.asar` still falls back to `.installed-version`, then `main.log`.

## Scope

- Only `src/install/archive.rs` and OpenSpec artifacts.
- No change to `DEFAULT_INSTALL_DIR`, CLI flags, or public function signatures.
