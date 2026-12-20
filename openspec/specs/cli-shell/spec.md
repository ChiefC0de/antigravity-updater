# cli-shell Specification

## Purpose

Covers CLI subcommands, the default interactive flow, styled inline output with plain/JSON fallbacks, shell completions, and exit codes.

## Requirements

### Requirement: Subcommands and default flow
The binary `make-agy` SHALL provide `check`, `install`, `update [--force] [--kill] [--yes]`, `rollback [VERSION]`, `list`, `agy`, `desktop`, `migrate`, `recover`, `completions <shell>`. With no subcommand it SHALL handle stale state, show installed vs latest, and ask Y/n to install/update.

#### Scenario: No args, update available
- **WHEN** run without arguments and a newer version exists
- **THEN** a status card is shown and the user is asked to update

### Requirement: Styled inline output with plain fallback
Output SHALL be minimal, inline (no alternate screen), styled with colors and spinners/progress bars. When stdout/stdin is not a TTY, `NO_COLOR` is set, or `--json` is used, output SHALL be plain or JSON with no prompts and no ANSI codes.

#### Scenario: Piped output
- **WHEN** `make-agy check --json | cat`
- **THEN** stdout is valid JSON without ANSI escapes

### Requirement: Shell completions
`completions <shell>` SHALL print a valid completion script for bash, zsh, fish, elvish and powershell.

#### Scenario: Zsh
- **WHEN** `make-agy completions zsh`
- **THEN** a script starting with `#compdef make-agy` is printed and exit code is 0

### Requirement: Exit codes
The system SHALL exit 0 on success or up-to-date, 1 on failure, 2 on usage errors, 130 on user interrupt.

#### Scenario: Ctrl+C
- **WHEN** the user interrupts an install
- **THEN** state is preserved and exit code is 130

### Requirement: Download progress display
In styled mode the download progress bar SHALL show elapsed time, transferred and total size in human-readable binary units, and an estimated remaining time. The total SHALL be taken from the server response (including resumed downloads).

#### Scenario: Known total size
- **WHEN** the server reports the archive size
- **THEN** the bar shows e.g. `47.68 MiB/95.37 MiB (1s)` and fills proportionally
