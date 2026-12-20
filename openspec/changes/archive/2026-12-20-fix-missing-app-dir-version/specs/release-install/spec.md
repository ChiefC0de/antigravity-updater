# release-install Specification (Delta)

## MODIFIED Requirements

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
