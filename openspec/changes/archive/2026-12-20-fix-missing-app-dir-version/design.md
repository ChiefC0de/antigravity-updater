# Design: Skip version fallback when app dir is missing

## Approach

Add an early guard at the top of `archive::detect_installed_version(app_dir, install_dir, main_log)`:

```rust
if !app_dir.is_dir() {
    return None;
}
```

### Why `app_dir.is_dir()`?
- `main.log` lives under `~/.config/Antigravity/logs/main.log`, which is shared across any Antigravity installation on the machine, regardless of `--install-dir`.
- `.installed-version` is only meaningful if the app directory is actually present; a leftover marker without `app_dir` should not report the app as installed.
- Using `is_dir()` ensures both nonexistent paths and non-directory paths return `None` without affecting any callers (`list`, `check`, `install_or_update`, `rollback`).
- Public signature of `detect_installed_version` remains unchanged.

## Risks / Edge Cases
- Fresh installs: `install_or_update` checks `let is_fresh = installed.is_none();` — returning `None` when `app_dir` is missing actually makes fresh-install detection accurate too.
- Broken/partial installs where `app_dir` exists without `resources/app.asar`: still falls back to `.installed-version` and `main.log` as before.
