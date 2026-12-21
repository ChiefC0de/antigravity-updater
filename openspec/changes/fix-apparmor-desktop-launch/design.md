# Design: Fix AppArmor desktop launch

## Approach

Keep changes localized to the existing modules:

1. **`src/system/desktop.rs`**
   - Add constants `USERNS_SYSCTL_PATH` (`/proc/sys/kernel/apparmor_restrict_unprivileged_userns`) and `APPARMOR_PROFILE_PATH` (`/etc/apparmor.d/antigravity`).
   - Add `needs_sandbox_workaround(exe: &Path, userns_sysctl: &Path, apparmor_profile: &Path) -> bool`:
     - Returns `true` only when:
       - `userns_sysctl` reads `"1"` (trimmed),
       - sibling `chrome-sandbox` exists and is not SUID root (`uid != 0` or mode `& 0o4000 == 0`), and
       - `apparmor_profile` does not exist or does not reference `exe`.
   - Add `apparmor_profile_content(exe: &Path) -> String` generating an unconfined AppArmor profile with `userns,` for `exe` (escaping backslashes and quotes).
   - Add `install_apparmor_profile(exe: &Path, profile_path: &Path) -> Result<()>` writing via `sudo tee <profile_path>` and loading via `sudo apparmor_parser -r <profile_path>`.
   - Extend `write_entry` with `no_sandbox: bool`: emit `Exec=<exe> --no-sandbox %U` when `true`, otherwise `Exec=<exe> %U`.

2. **`src/system/process.rs`**
   - Extend `launch_detached(exe: &Path, no_sandbox: bool)` to pass `--no-sandbox` when `true`.

3. **`src/service.rs`**
   - Add `ensure_launchable(exe: &Path, ui: Ui) -> bool` called from `refresh_desktop_entry` (which returns `Result<bool>`):
     - If `needs_sandbox_workaround` is `false`, return `false`.
     - If `ui.is_interactive()`, prompt to configure `/etc/apparmor.d/antigravity` via `sudo` (default `true`). On acceptance and success, return `false`.
     - Otherwise emit a warning and return `true`.
   - Pass the returned `no_sandbox` flag from `finalize` to `process::launch_detached`.
   - In `rollback` and `desktop_action`, refresh the desktop entry through the same helper.

## Testing

- Unit tests in `src/system/desktop.rs` using `tempfile`:
  - `needs_sandbox_workaround` matrix: sysctl missing/0/1, `chrome-sandbox` missing/non-SUID, profile missing/stale/matching.
  - `apparmor_profile_content` formatting and escaping.
  - `write_entry` with `no_sandbox = false` and `no_sandbox = true`.
- Full gates in Docker: `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`.
