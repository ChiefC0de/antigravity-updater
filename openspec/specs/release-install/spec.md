# release-install Specification

## Purpose

Covers version detection, allowlisted resumable downloads, safe archive extraction, handling running processes, atomic swaps, and optional launch.

## Requirements

### Requirement: Detect installed and latest versions
When `app_dir` does not exist, the system SHALL report no installed version (`None`) without falling back to `.installed-version` or global `main.log`. When `app_dir` exists, the system SHALL read the installed version from `resources/app.asar` `package.json`, falling back to `.installed-version`, then `main.log`, else "unknown". It SHALL obtain the latest release URL and version for the host architecture (`linux-x64` or `linux-arm64`) by scraping the configured download page.

#### Scenario: Installed version from asar
- **WHEN** the app dir contains an `app.asar` whose package version is `2.39.0` and `version` file says `44.9.1`
- **THEN** the installed version is reported as `2.39.0`

#### Scenario: Missing app dir ignores global log and marker
- **WHEN** `app_dir` does not exist even though `main.log` contains `Starting app (v2.42.0)` and `.installed-version` exists
- **THEN** the installed version is reported as not installed (`None`)

#### Scenario: Existing app dir without asar falls back
- **WHEN** `app_dir` exists without a readable `resources/app.asar`
- **THEN** the system falls back to `.installed-version`, then `main.log`

#### Scenario: No release link found
- **WHEN** the download page has no matching tarball URL
- **THEN** the command fails with a clear error and changes nothing

### Requirement: Secure download
The system SHALL accept only HTTPS download URLs whose host and path match the allowlist (`storage.googleapis.com/antigravity-public/antigravity-hub/`), verify `Content-Length`, and verify SHA-256 when `MAKE_AGY_SHA256` is set. It SHALL resume partial downloads via HTTP `Range`.

#### Scenario: Disallowed host
- **WHEN** the scraped URL points to another host or uses `http`
- **THEN** the download is refused

#### Scenario: Checksum mismatch
- **WHEN** a SHA-256 is configured and the downloaded file differs
- **THEN** the file is discarded and the install aborts before touching the current install

### Requirement: Safe extraction
The system SHALL extract only after a complete, verified download, into a staging dir, rejecting absolute paths, `..`, links escaping the destination and device files, and SHALL verify the expected root dir and an executable (`antigravity-app` or `antigravity`).

#### Scenario: Path traversal entry
- **WHEN** the archive contains `../evil`
- **THEN** extraction fails and the staging dir is removed

### Requirement: Running app handling
The system SHALL detect processes whose executable lives under the app dir (never itself). Interactively it SHALL ask, then send SIGTERM, wait up to the configured timeout, then SIGKILL. Non-interactively it SHALL refuse unless `--kill` is given.

#### Scenario: Non-interactive without --kill
- **WHEN** the app is running and `--yes` is used without `--kill`
- **THEN** the command exits with an error and does not modify the install

### Requirement: Install, update and launch
The system SHALL install into a missing app dir or update an existing one by atomic directory swap, skip when already latest unless `--force`, delete the downloaded tarball unless the user or config keeps it, and optionally launch the app detached afterwards.

#### Scenario: Already up to date
- **WHEN** installed equals latest and `--force` is absent
- **THEN** nothing is downloaded and the command reports up to date

### Requirement: Bounded network operations
The system SHALL apply connect and read timeouts to every HTTP request, and SHALL look up the latest release at most once per run, reusing the result for the check, install and update steps.

#### Scenario: Stalled server
- **WHEN** the server accepts the connection but sends no data within the read timeout
- **THEN** the command fails with a network error instead of waiting indefinitely

#### Scenario: Default flow
- **WHEN** `make-agy` is run without arguments and the user accepts the update
- **THEN** the download page is requested exactly once
