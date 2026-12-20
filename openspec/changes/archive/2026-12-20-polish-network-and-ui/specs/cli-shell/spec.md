# cli-shell Specification (Delta)

## ADDED Requirements

### Requirement: Download progress display
In styled mode the download progress bar SHALL show elapsed time, transferred and total size in human-readable binary units, and an estimated remaining time. The total SHALL be taken from the server response (including resumed downloads).

#### Scenario: Known total size
- **WHEN** the server reports the archive size
- **THEN** the bar shows e.g. `47.68 MiB/95.37 MiB (1s)` and fills proportionally
