# Configuration Spec Delta

## ADDED Requirements

### Requirement: Self-update configuration keys
Configuration SHALL support `MAKE_AGY_GITHUB_REPO` (default `ChiefC0de/antigravity-updater`, format `owner/repo`) and `MAKE_AGY_AUTO_SELF_UPDATE` (default `true`, boolean).

#### Scenario: Invalid GitHub repository format
- **WHEN** `MAKE_AGY_GITHUB_REPO` is not in `owner/repo` format
- **THEN** configuration loading fails with exit code 2
