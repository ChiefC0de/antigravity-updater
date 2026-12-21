# install-discovery Specification

## Purpose

Covers scanning for existing Antigravity Desktop installations across common directories and guiding users to update `.env` and shell configuration.

## Requirements

### Requirement: Scan existing Antigravity installations
The system SHALL detect existing `<arch.dir_name()>` installations (such as `Antigravity-x64`) in the configured install directory, desktop entry target, and common user/system directories.

#### Scenario: Existing installation found outside default install directory
- **WHEN** `Antigravity-x64` exists under a directory other than `MAKE_AGY_INSTALL_DIR`
- **THEN** the tool reports the discovered path and detected version (if available)
- **AND** explains what to add or replace in `.env` (`MAKE_AGY_INSTALL_DIR=<parent>`)

#### Scenario: Multiple installations detected
- **WHEN** more than one valid `Antigravity-x64` directory exists on the machine
- **THEN** the tool lists all discovered installations and advises which setting to keep in `.env`

#### Scenario: Missing PATH or conflicting bashrc export
- **WHEN** `~/.local/bin` is not in `PATH` or `~/.bashrc` exports a conflicting `MAKE_AGY_INSTALL_DIR`
- **THEN** the tool explains what to add or replace in `~/.bashrc`
