# desktop-integration Specification

## Purpose

Covers creating, refreshing, and removing the Linux `.desktop` launcher entry and extracted application icon.

## Requirements

### Requirement: Desktop entry and icon
The system SHALL create or refresh `~/.local/share/applications/antigravity.desktop` with `Exec` pointing at the detected executable, and an icon extracted from `resources/app.asar` (`/icon.png`) into the user icon dir, after install/update or via `desktop`; `desktop --remove` SHALL delete both.

#### Scenario: Executable renamed between versions
- **WHEN** the new release ships `antigravity-app` instead of `antigravity`
- **THEN** the refreshed entry's `Exec` points at `antigravity-app`
