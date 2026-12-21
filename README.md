# make-agy

**A simple, safe CLI tool to install, update, and roll back Antigravity Desktop on Linux — and keep the `agy` CLI up to date.**

## Why does this exist?

On Linux, Google distributes Antigravity Desktop only as a plain `.tar.gz` archive. However, the built-in Electron updater expects an AppImage, so **auto-updates don't work on Linux**.

Instead of manually downloading archives, unpacking them, closing the app, replacing files, fixing desktop icons, and hoping nothing breaks — run one command:

```bash
make-agy
```

It checks for a new version, downloads it safely, keeps backups of your previous versions so you can roll back anytime, updates your application menu shortcut and icon, and can even resume cleanly if an update gets interrupted.

---

## Quick Install

### Option 1: One-line installer (recommended, Linux `x86_64`)

```bash
curl -fsSL https://raw.githubusercontent.com/ChiefC0de/antigravity-updater/main/scripts/install.sh | sh
```

This downloads the latest prebuilt binary from [GitHub Releases](https://github.com/ChiefC0de/antigravity-updater/releases), verifies its SHA-256 checksum, and installs it to `~/.local/bin/make-agy`.

If you want to install to a different directory:

```bash
MAKE_AGY_INSTALL_BIN=/usr/local/bin curl -fsSL https://raw.githubusercontent.com/ChiefC0de/antigravity-updater/main/scripts/install.sh | sh
```

If `~/.local/bin` is not in your `PATH`, add it to `~/.bashrc` (or `~/.zshrc`):

```bash
export PATH="$HOME/.local/bin:$PATH"
source ~/.bashrc
```

> **Note on CPU architectures:** Prebuilt `make-agy` release binaries are currently built for **Linux `x86_64` (`linux-x64`)** only. On **Linux `arm64` (`aarch64`)**, build `make-agy` from source (below). Antigravity Desktop downloads themselves support both `linux-x64` and `linux-arm64`.

### Option 2: Building from source

**With Docker (no Rust toolchain needed on your host):**

```bash
git clone https://github.com/ChiefC0de/antigravity-updater.git
cd antigravity-updater
make install
```

This builds the release binary in Docker and installs it to `~/.local/bin/make-agy`.

**With Cargo (if Rust 1.85+ is installed locally):**

```bash
git clone https://github.com/ChiefC0de/antigravity-updater.git
cd antigravity-updater
cargo build --release --locked
install -Dm755 target/release/make-agy "$HOME/.local/bin/make-agy"
```

---

## Common Use Cases

### 1. First-time setup (fresh install)

Just run:

```bash
make-agy install
```

This downloads the latest Antigravity Desktop for your architecture, unpacks it into `~/.local/share/antigravity-desktop/`, and creates a `.desktop` launcher with the extracted app icon in your application menu.

Want it to launch immediately after installing?

```bash
make-agy install --launch
```

### 2. Everyday use (check & update interactively)

Run with no arguments:

```bash
make-agy
```

It shows your installed version vs. the latest available version and asks if you'd like to update.

### 3. Check for updates without changing anything

```bash
make-agy check
```

Perfect for checking quickly before starting work — or in scripts/cron jobs:

```bash
make-agy check --json
```

### 4. Unattended / one-shot update

Close running Antigravity processes without prompting and update automatically:

```bash
make-agy update --yes --kill
```

Useful options for `install` / `update`:

- `--force` — reinstall even if you're already on the latest version
- `--kill` — stop running Antigravity processes without asking
- `--yes` / `-y` — non-interactive mode (assume yes where safe)
- `--launch` / `--no-launch` — launch (or don't launch) Antigravity after finishing
- `--keep-tarball` — keep the downloaded `Antigravity.tar.gz` in the install folder

### 5. Already have Antigravity installed somewhere else?

When you run `make-agy` or `make-agy check`, it automatically scans common locations (`~/AI-Workspace`, `~/Applications`, `~/Downloads`, `~/.local/share`, `/opt`, etc.) and your existing `.desktop` entry for `Antigravity-x64` / `Antigravity-arm64`.

If it finds an existing installation outside the default folder, it tells you the exact line to put in your `.env` (for example, `MAKE_AGY_INSTALL_DIR=...`) and how to fix your `PATH` in `~/.bashrc` if needed.

You can also pass a custom folder per command:

```bash
make-agy --install-dir /path/to/parent-dir check
```

### 6. Roll back a bad update

Every update keeps backups of previous versions (default: last **2** versions) in `<INSTALL_DIR>/.make-agy/backups/`.

List what you have:

```bash
make-agy list
```

Roll back to the most recent backup:

```bash
make-agy rollback
```

Or roll back to a specific version:

```bash
make-agy rollback 2.38.0
```

### 7. Recover from an interrupted update or crash

If your computer lost power, your terminal closed, or you pressed `Ctrl+C` during an update, `make-agy` saves its transaction state in `<INSTALL_DIR>/.make-agy/state.json`.

The next time you run `make-agy`, it will offer to recover. You can also trigger recovery explicitly:

```bash
make-agy recover              # interactive prompt
make-agy recover --resume     # continue from where it stopped
make-agy recover --rollback   # restore backup and clean temporary files
make-agy recover --clean      # remove leftover staging files and state only
```

### 8. Update the `agy` CLI

```bash
make-agy agy
```

Runs `agy update` and prints the before/after version.

### 9. Fix or remove the desktop shortcut & icon

Create or refresh `~/.local/share/applications/antigravity.desktop` and extract the icon from `resources/app.asar`:

```bash
make-agy desktop
```

Remove the desktop entry and icon:

```bash
make-agy desktop --remove
```

### 10. Import plugins from other AI coding tools

`make-agy` checks for existing setups in `~/.claude`, `~/.gemini`, `~/.codex`, `~/.cursor`, and `~/.config/opencode`, and offers to import supported plugins into `agy`:

```bash
make-agy migrate
```

### 11. Keep `make-agy` itself up to date

By default, `make-agy` checks GitHub Releases (`ChiefC0de/antigravity-updater`) on startup and updates itself automatically with SHA-256 verification.

You can also trigger this manually:

```bash
make-agy self-update
```

To disable automatic self-updates on startup, set `MAKE_AGY_AUTO_SELF_UPDATE=false` in your `.env` or environment.

### 12. Shell completions

Generate autocompletion scripts for `bash`, `zsh`, `fish`, `elvish`, or `powershell`:

```bash
make-agy completions bash > ~/.local/share/bash-completion/completions/make-agy
make-agy completions zsh > "${fpath[1]}/_make-agy"
make-agy completions fish > ~/.config/fish/completions/make-agy.fish
```

---

## Command Reference

| Command | Description |
|---------|-------------|
| `make-agy` | Show installed vs. latest version and prompt to update |
| `make-agy check` | Check for updates without modifying anything |
| `make-agy install` | Fresh install of Antigravity Desktop |
| `make-agy update` | Update Antigravity Desktop to the latest version |
| `make-agy rollback [VERSION]` | Restore a backup (most recent if omitted) |
| `make-agy list` | Show the installed version and saved backups |
| `make-agy agy` | Update the `agy` CLI and print before/after versions |
| `make-agy desktop [--remove]` | Create/refresh or remove the `.desktop` shortcut and icon |
| `make-agy migrate` | Detect other AI tools and import supported plugins |
| `make-agy recover [--resume \| --rollback \| --clean]` | Recover from an interrupted install or update |
| `make-agy self-update` | Update `make-agy` itself from GitHub Releases |
| `make-agy completions <shell>` | Print shell completion script |

Global flags:

- `--install-dir <PATH>` — override `MAKE_AGY_INSTALL_DIR`
- `--env-file <PATH>` — load settings from a specific `.env` file
- `--json` — output machine-readable JSON (no prompts or ANSI colors)
- `-y`, `--yes` — non-interactive mode where safe

---

## Configuration

Settings are optional — defaults work out of the box. When configured, they resolve from highest to lowest priority:

1. CLI flags (`--install-dir`, `--env-file`, `--json`, `--yes`)
2. Environment variables (`MAKE_AGY_*`)
3. `--env-file <PATH>`
4. `$XDG_CONFIG_HOME/make-agy/.env` (usually `~/.config/make-agy/.env`)
5. `./.env`
6. Built-in defaults

Copy `.env.example` to `~/.config/make-agy/.env` to customize:

| Key | Default | Description |
|-----|---------|-------------|
| `MAKE_AGY_INSTALL_DIR` | `~/.local/share/antigravity-desktop` | Base install directory (`~` is expanded) |
| `MAKE_AGY_DOWNLOAD_PAGE` | `https://antigravity.google/download/` | Release page URL to scrape |
| `MAKE_AGY_BACKUP_COUNT` | `2` | Number of previous versions to keep for rollback |
| `MAKE_AGY_SHA256` | *(empty)* | Optional 64-char hex SHA-256 checksum for the tarball |
| `MAKE_AGY_AUTO_LAUNCH` | `false` | Launch Antigravity after a successful install/update |
| `MAKE_AGY_STOP_TIMEOUT_SECS` | `15` | Seconds to wait after `SIGTERM` before `SIGKILL` |
| `MAKE_AGY_KEEP_TARBALL` | `false` | Keep the downloaded `Antigravity.tar.gz` in `INSTALL_DIR` |
| `MAKE_AGY_AUTO_SELF_UPDATE` | `true` | Automatically update `make-agy` from GitHub Releases on startup |

---

## Safety & Reliability

- **Trusted download origins:** Antigravity download URLs must pass an HTTPS allowlist (`storage.googleapis.com/antigravity-public/antigravity-hub/`). Self-updates only allow HTTPS GitHub release hosts.
- **Resumable downloads:** Interrupted downloads resume cleanly using HTTP `Range` requests.
- **Safe extraction:** Archives are extracted into a staging directory after rejecting absolute paths, `..`, escaping symlinks/hardlinks, and device/FIFO entries.
- **Atomic swaps:** Old and new directories are swapped with `rename` on the same filesystem, minimizing the window where the app could be missing.
- **Checksum verification:** `make-agy` verifies its own release archives against `SHA256SUMS` when available, and supports `MAKE_AGY_SHA256` for Antigravity tarballs.
- **Script-friendly output:** Colored output and progress bars in interactive terminals; plain text or `--json` when piped or when `NO_COLOR` is set.

---

## Exit Codes

| Code | Meaning |
|------|---------|
| `0` | Success or already up to date |
| `1` | Runtime error |
| `2` | Invalid flags or configuration |
| `130` | Interrupted (`SIGINT` / `SIGTERM`) |

---

## Development & Testing

All Cargo checks run inside Docker so no host dependencies are required:

```bash
make fmt-check
make clippy
make test
```

Or run them all at once:

```bash
make check
```

Build a release binary:

```bash
make build
```

See [CONTRIBUTING.md](CONTRIBUTING.md) if you want to contribute.
