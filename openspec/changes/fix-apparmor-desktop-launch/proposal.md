# Proposal: Fix AppArmor desktop launch

## Problem

On Linux distributions with `kernel.apparmor_restrict_unprivileged_userns = 1` (e.g. Ubuntu 24.04+), launching Antigravity Desktop from the generated `.desktop` entry fails immediately with:

`FATAL:sandbox/linux/suid/client/setuid_sandbox_host.cc:166 The SUID sandbox helper binary was found, but is not configured correctly.`

Because `make-agy` extracts `Antigravity.tar.gz` without root, `chrome-sandbox` is not owned by `root` with mode `4755`, and the `gnome-shell` launch context does not grant `userns`.

## Proposed Change

Detect the AppArmor userns restriction together with an unconfigured `chrome-sandbox` and missing/stale `/etc/apparmor.d/antigravity` profile:

1. In interactive mode, offer once to install and load `/etc/apparmor.d/antigravity` via `sudo` (persists across updates because it matches the executable path).
2. If declined, if `sudo` fails, or in non-interactive mode (`--json`, `--yes`, no TTY), fall back to appending `--no-sandbox` to the `.desktop` entry's `Exec=` line and to detached launches, with a warning explaining how to configure the AppArmor profile later.

## Non-Goals

- Do not `chown`/`chmod 4755` `chrome-sandbox` (breaks on every atomic directory swap during update).
- Do not add `--no-sandbox` on systems where unprivileged user namespaces are allowed or where an AppArmor profile for the executable already exists.
