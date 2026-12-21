# Tasks

- [x] 1.1 Create OpenSpec proposal, design, delta spec, and validate
- [x] 2.1 Update `src/system/desktop.rs` with AppArmor detection, profile generation/install, and optional `--no-sandbox` in `write_entry`
- [x] 2.2 Update `src/system/process.rs` so `launch_detached` accepts `no_sandbox: bool`
- [x] 2.3 Update `src/service.rs` with `ensure_launchable` and wire into `refresh_desktop_entry` / `finalize`
- [x] 3.1 Add unit tests for `needs_sandbox_workaround`, `apparmor_profile_content`, and `write_entry` `--no-sandbox`
- [x] 4.1 Run `cargo fmt`, `cargo clippy`, and `cargo test` gates in Docker
