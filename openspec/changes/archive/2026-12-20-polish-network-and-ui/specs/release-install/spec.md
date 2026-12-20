# release-install Specification (Delta)

## ADDED Requirements

### Requirement: Bounded network operations
The system SHALL apply connect and read timeouts to every HTTP request, and SHALL look up the latest release at most once per run, reusing the result for the check, install and update steps.

#### Scenario: Stalled server
- **WHEN** the server accepts the connection but sends no data within the read timeout
- **THEN** the command fails with a network error instead of waiting indefinitely

#### Scenario: Default flow
- **WHEN** `make-agy` is run without arguments and the user accepts the update
- **THEN** the download page is requested exactly once
