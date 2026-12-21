# make-agy

Small Rust CLI for installing, updating, and rolling back Antigravity Desktop on Linux, plus updating the `agy` CLI.

Google ships the Linux desktop build only as a `.tar.gz`, while the built-in Electron updater expects an AppImage, so it never self-updates. This tool handles fetching, unpacking, swapping, and rolling back cleanly.

## What it does

- Scrapes the download page for your architecture (`linux-x64` or `linux-arm64`), checks the URL against an HTTPS allowlist (`storage.googleapis.com/antigravity-public/antigravity-hub/`), resumes partial downloads via HTTP `Range`, and verifies SHA-256 if you provide one.
- Unpacks into a staging directory after rejecting absolute paths, `..`, escaping symlinks/hardlinks, and device/FIFO entries, then checks that the expected executable is there.
- Writes transaction state to `<INSTALL_DIR>/.make-agy/state.json` before each stage and swaps directories with `rename` on the same filesystem. If something crashes or gets interrupted, the next run lets you resume, roll back, or clean up leftovers. Keeps the last N versions in `.make-agy/backups/`.
- Creates or updates `~/.local/share/applications/antigravity.desktop` and extracts the icon from `resources/app.asar`.
- Runs `agy update` and checks for `~/.claude`, `~/.gemini`, `~/.codex`, `~/.cursor`, and `~/.config/opencode` to offer importing supported plugins.
- Scans common locations for already installed `Antigravity-x64` / `Antigravity-arm64` directories and explains what to add or replace in `.env` and `~/.bashrc`.
- Installs and automatically self-updates `make-agy` from prebuilt GitHub Releases (`ChiefC0de/antigravity-updater`) with SHA-256 verification.
- Uses compact inline output with colors and progress bars in a TTY, and falls back to plain text or JSON when piped, when `NO_COLOR` is set, or with `--json`.

## Install from GitHub Releases

```bash
curl -fsSL https://raw.githubusercontent.com/ChiefC0de/antigravity-updater/main/scripts/install.sh | sh
```

## Usage

```bash
make-agy                          # show status and prompt to update
make-agy check                    # compare installed vs latest version
make-agy check --json             # JSON output for scripts
make-agy install                  # fresh install
make-agy update [--force] [--kill] [--yes] [--launch | --no-launch] [--keep-tarball]
make-agy rollback [VERSION]       # restore a backup (latest if omitted)
make-agy list                     # show installed version and backups
make-agy agy                      # update `agy` CLI and print versions
make-agy desktop [--remove]       # write or delete .desktop entry and icon
make-agy migrate                  # detect other tools and import plugins
make-agy recover [--resume | --rollback | --clean]
make-agy self-update              # update make-agy from GitHub Releases
make-agy completions <shell>      # bash | zsh | fish | elvish | powershell
```

## Configuration

Settings resolve from highest to lowest priority:

1. CLI flags (`--install-dir`, `--env-file`, `--json`, `--yes`)
2. `MAKE_AGY_*` environment variables
3. `--env-file <PATH>`
4. `$XDG_CONFIG_HOME/make-agy/.env`
5. `./.env`
6. Defaults

See `.env.example` for a starter file:

| Key | Default | Notes |
|-----|---------|-------|
| `MAKE_AGY_INSTALL_DIR` | `~/.local/share/antigravity-desktop` | Base install directory (`~` expanded) |
| `MAKE_AGY_DOWNLOAD_PAGE` | `https://antigravity.google/download/` | Release page to scrape |
| `MAKE_AGY_BACKUP_COUNT` | `2` | How many old versions to keep |
| `MAKE_AGY_SHA256` | *(empty)* | Optional 64-char hex SHA-256 checksum |
| `MAKE_AGY_AUTO_LAUNCH` | `false` | Start Antigravity after install/update |
| `MAKE_AGY_STOP_TIMEOUT_SECS` | `15` | Wait time after SIGTERM before SIGKILL |
| `MAKE_AGY_KEEP_TARBALL` | `false` | Keep the downloaded `.tar.gz` in `INSTALL_DIR` |
| `MAKE_AGY_GITHUB_REPO` | `ChiefC0de/antigravity-updater` | GitHub `owner/repo` for `make-agy` releases |
| `MAKE_AGY_AUTO_SELF_UPDATE` | `true` | Automatically update `make-agy` from GitHub Releases on startup |

## Exit codes

| Code | Meaning |
|------|---------|
| `0` | Success or already up to date |
| `1` | Runtime error |
| `2` | Bad flags or invalid config |
| `130` | Interrupted (`SIGINT` / `SIGTERM`) |

## Building and testing

Builds and tests run in Docker:

```bash
docker compose run --rm dev cargo fmt --all --check
docker compose run --rm dev cargo clippy --all-targets --all-features -- -D warnings
docker compose run --rm dev cargo test --all-targets
```

Release binary:

```bash
docker compose run --rm dev cargo build --release
```
