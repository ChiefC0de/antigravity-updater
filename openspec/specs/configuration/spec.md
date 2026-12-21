# configuration Specification

## Purpose

Covers layered configuration loading and validation across CLI flags, environment variables, `.env` files, and defaults.

## Requirements

### Requirement: Layered configuration
Settings SHALL resolve in this order: CLI flags, `MAKE_AGY_*` environment variables, `--env-file`, `$XDG_CONFIG_HOME/make-agy/.env`, `./.env`, defaults. Real environment variables SHALL never be overridden by `.env` files. Supported keys: `INSTALL_DIR`, `DOWNLOAD_PAGE`, `BACKUP_COUNT`, `SHA256`, `AUTO_LAUNCH`, `STOP_TIMEOUT_SECS`, `KEEP_TARBALL`. A leading `~` in paths SHALL expand to the home dir.

#### Scenario: Precedence
- **WHEN** `BACKUP_COUNT=5` is in `./.env` and `MAKE_AGY_BACKUP_COUNT=3` is in the environment
- **THEN** the effective value is 3

#### Scenario: Invalid value
- **WHEN** `BACKUP_COUNT=abc`
- **THEN** startup fails naming the key and value

### Requirement: Self-update configuration keys
Configuration SHALL support `MAKE_AGY_GITHUB_REPO` (default `ChiefC0de/antigravity-updater`, format `owner/repo`) and `MAKE_AGY_AUTO_SELF_UPDATE` (default `true`, boolean).

#### Scenario: Invalid GitHub repository format
- **WHEN** `MAKE_AGY_GITHUB_REPO` is not in `owner/repo` format
- **THEN** configuration loading fails with exit code 2
