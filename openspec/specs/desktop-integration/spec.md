# desktop-integration Specification

## Purpose

Covers creating, refreshing, and removing the Linux `.desktop` launcher entry and extracted application icon.

## Requirements

### Requirement: Desktop entry and icon
The system SHALL create or refresh `~/.local/share/applications/antigravity.desktop` with `Exec` pointing at the detected executable, and an icon extracted from `resources/app.asar` (`/icon.png`) into the user icon dir, after install/update or via `desktop`; `desktop --remove` SHALL delete both.

When AppArmor restricts unprivileged user namespaces, `chrome-sandbox` is present without setuid root, and no matching AppArmor profile exists for the executable:
- In interactive mode, the system SHALL offer to install and load `/etc/apparmor.d/antigravity` via `sudo`. If installed, `Exec` SHALL NOT include `--no-sandbox`.
- If the user declines, profile installation fails, or the run is non-interactive, the system SHALL warn and append `--no-sandbox` to `Exec` (and to detached launches) so the application can start.

#### Scenario: Executable renamed between versions
- **WHEN** the new release ships `antigravity-app` instead of `antigravity`
- **THEN** the refreshed entry's `Exec` points at `antigravity-app`

#### Scenario: AppArmor restricts userns in non-interactive mode
- **WHEN** unprivileged user namespaces are restricted, `chrome-sandbox` is not setuid root, no matching AppArmor profile exists, and the run is non-interactive
- **THEN** the system does not invoke `sudo`, emits a warning, and writes `Exec=<exe> --no-sandbox %U`

#### Scenario: AppArmor profile already covers executable
- **WHEN** unprivileged user namespaces are restricted and `/etc/apparmor.d/antigravity` already references the current executable path
- **THEN** the system neither prompts for `sudo` nor appends `--no-sandbox`
