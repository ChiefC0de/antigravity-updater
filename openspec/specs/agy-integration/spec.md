# agy-integration Specification

## Purpose

Covers running `agy update` and optionally importing plugins from other AI coding tools found on the machine.

## Requirements

### Requirement: agy CLI update
The `agy` subcommand SHALL run `agy update` and report the `agy --version` before and after; if `agy` is not on `PATH` it SHALL say so without failing other commands.

#### Scenario: agy missing
- **WHEN** `agy` is not installed
- **THEN** the command reports it and exits non-zero with a hint

### Requirement: Harness migration
The `migrate` subcommand SHALL detect other harnesses (`~/.claude`, `~/.gemini`, `~/.codex`, `~/.cursor`, `~/.config/opencode`), offer `agy plugin import claude|gemini` for supported sources, then run `agy plugin list`; unsupported harnesses are only reported. It SHALL be offered after a fresh install and never run without confirmation (or `--yes`).

#### Scenario: Claude detected
- **WHEN** `~/.claude` exists and the user confirms
- **THEN** `agy plugin import claude` and `agy plugin list` are run and their output shown
