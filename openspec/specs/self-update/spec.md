# self-update Specification

## Purpose

Covers checking, verifying, and atomically installing `make-agy` updates from GitHub Releases, both explicitly and automatically on startup.

## Requirements

### Requirement: Self-update make-agy from GitHub Releases
The system SHALL fetch the latest `make-agy` release from the configured GitHub repository, validate download URLs, verify the SHA-256 checksum when `SHA256SUMS` is provided, and atomically replace the current executable.

#### Scenario: Newer release available
- **WHEN** the latest GitHub Release tag is newer than the running `make-agy` version
- **THEN** the tool downloads the matching architecture tarball, verifies its checksum if present, extracts the binary, and atomically replaces the executable

#### Scenario: Already up to date
- **WHEN** the latest GitHub Release tag is less than or equal to the running version
- **THEN** no download or replacement occurs

### Requirement: Automatic self-update on startup
When `MAKE_AGY_AUTO_SELF_UPDATE` is enabled (the default), normal CLI runs (excluding `--json`, `completions`, and `self-update`) SHALL automatically check and apply updates from GitHub Releases without aborting the command if the update check fails (e.g., offline).

#### Scenario: Offline during automatic update check
- **WHEN** GitHub Releases is unreachable during a normal command run
- **THEN** the tool logs a warning and continues executing the requested command
