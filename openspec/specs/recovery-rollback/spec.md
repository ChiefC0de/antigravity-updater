# recovery-rollback Specification

## Purpose

Covers saving transaction state between stages, recovering after interrupted runs, and managing versioned backups and rollbacks.

## Requirements

### Requirement: Persistent transaction state
Before each stage (download, verify, extract, stop, swap, finalize) the system SHALL atomically persist `<INSTALL_DIR>/.make-agy/state.json` (write temp, fsync, rename) and remove it on success.

#### Scenario: Interrupted run
- **WHEN** the process is killed or power is lost mid-install
- **THEN** `state.json` records the last stage reached

### Requirement: Recovery on next run
When a stale state exists, the system SHALL offer: resume from the last completed stage, roll back and clean, or clean leftovers only. On SIGINT/SIGTERM it SHALL stop at a safe point, keep state and print how to recover.

#### Scenario: Interrupted during swap
- **WHEN** state is `Swapping` and the app dir is missing
- **THEN** "rollback and clean" restores the backup to the app dir and removes staging and state

#### Scenario: Interrupted download
- **WHEN** state is `Downloading` with a `.part` file
- **THEN** "resume" continues the download from the partial file

### Requirement: Backups and rollback
The system SHALL move the previous install into `.make-agy/backups/<version>/` by rename, keep at most `BACKUP_COUNT` (default 2, oldest pruned), list backups, and roll back to a chosen or most recent backup, restoring the current install if the rollback fails.

#### Scenario: Pruning
- **WHEN** a third backup is created with `BACKUP_COUNT=2`
- **THEN** the oldest backup is deleted
