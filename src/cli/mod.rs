//! CLI definitions, command dispatch, and exit codes.

pub mod ui;

use std::io;
use std::path::{Path, PathBuf};

use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::{Shell, generate};

use crate::cli::ui::Ui;
use crate::core::config::Config;
use crate::core::domain::{Arch, Cancel};
use crate::core::error::{AppError, Result};
use crate::service::{self, InstallOptions, RecoveryChoice};

#[derive(Debug, Parser)]
#[command(
    name = "make-agy",
    version,
    about = "Install, update and roll back Antigravity Desktop on Linux"
)]
pub struct Cli {
    /// Load configuration from a specific `.env` file.
    #[arg(long, global = true)]
    pub env_file: Option<PathBuf>,

    /// Override `MAKE_AGY_INSTALL_DIR`.
    #[arg(long, global = true)]
    pub install_dir: Option<PathBuf>,

    /// Output machine-readable JSON with no prompts or ANSI escapes.
    #[arg(long, global = true)]
    pub json: bool,

    /// Assume yes / non-interactive mode where safe.
    #[arg(short = 'y', long, global = true)]
    pub yes: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show installed vs latest version without changing anything.
    Check,
    /// Install Antigravity Desktop.
    Install(UpdateArgs),
    /// Update Antigravity Desktop to the latest release.
    Update(UpdateArgs),
    /// Roll back to a previous backup (newest if version omitted).
    Rollback {
        /// Backup version directory name to restore.
        version: Option<String>,
    },
    /// List installed version and stored backups.
    List,
    /// Update the `agy` CLI and report before/after versions.
    Agy,
    /// Create/refresh (or remove) the `.desktop` entry and icon.
    Desktop {
        /// Delete the desktop entry and icon.
        #[arg(long)]
        remove: bool,
    },
    /// Detect other AI harnesses and import supported plugins into `agy`.
    Migrate,
    /// Recover from an interrupted install/update transaction.
    Recover(RecoverArgs),
    /// Print shell completion script.
    Completions {
        /// Target shell.
        shell: Shell,
    },
}

#[derive(Debug, Args)]
#[expect(clippy::struct_excessive_bools, reason = "clap CLI boolean flags")]
pub struct UpdateArgs {
    /// Reinstall even when already on the latest version.
    #[arg(long)]
    pub force: bool,
    /// Stop running Antigravity processes without prompting.
    #[arg(long)]
    pub kill: bool,
    /// Launch Antigravity after install/update.
    #[arg(long, conflicts_with = "no_launch")]
    pub launch: bool,
    /// Do not launch Antigravity after install/update.
    #[arg(long)]
    pub no_launch: bool,
    /// Keep the downloaded tarball in `INSTALL_DIR`.
    #[arg(long)]
    pub keep_tarball: bool,
}

#[derive(Debug, Args)]
pub struct RecoverArgs {
    /// Resume from the last started stage.
    #[arg(long, conflicts_with_all = ["rollback", "clean"])]
    pub resume: bool,
    /// Restore backup if app dir is missing and clean leftovers.
    #[arg(long, conflicts_with = "clean")]
    pub rollback: bool,
    /// Clean staging directory and state file only.
    #[arg(long)]
    pub clean: bool,
}

impl UpdateArgs {
    fn to_options(&self, yes: bool) -> InstallOptions {
        let launch = if self.launch {
            Some(true)
        } else if self.no_launch {
            Some(false)
        } else {
            None
        };
        InstallOptions {
            force: self.force,
            kill: self.kill,
            yes,
            launch,
            keep_tarball: self.keep_tarball.then_some(true),
        }
    }
}

/// Run the parsed CLI and return a process exit code.
pub fn run(cli: Cli, cancel: &Cancel) -> i32 {
    let ui = Ui::detect(cli.json, cli.yes);
    match dispatch(cli, ui, cancel) {
        Ok(()) => 0,
        Err(err) => {
            ui.error(&err.to_string());
            err.exit_code()
        }
    }
}

#[expect(clippy::too_many_lines, reason = "top-level subcommand dispatch table")]
fn dispatch(cli: Cli, ui: Ui, cancel: &Cancel) -> Result<()> {
    if let Some(Command::Completions { shell }) = cli.command {
        let mut cmd = Cli::command();
        generate(shell, &mut cmd, "make-agy", &mut io::stdout());
        return Ok(());
    }

    let mut cfg = Config::load(cli.env_file.as_deref())?;
    if let Some(dir) = cli.install_dir {
        cfg.install_dir = dir;
    }
    let arch = Arch::detect().ok_or_else(|| AppError::Config {
        key: "arch".to_string(),
        reason: format!("unsupported CPU architecture: {}", std::env::consts::ARCH),
    })?;
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));

    match cli.command {
        None => run_default(&cfg, arch, &home, ui, cli.yes, cancel),
        Some(Command::Check) => {
            let report = service::check(&cfg, arch, &home)?;
            if ui.is_json() {
                ui.print_json(&report)?;
            } else {
                ui.status_card(
                    report.installed_version.as_deref(),
                    Some(&report.latest_version),
                    report.update_available,
                    arch,
                );
            }
            Ok(())
        }
        Some(Command::Install(args) | Command::Update(args)) => {
            ui.intro("make-agy");
            let opts = args.to_options(cli.yes);
            let installed = service::install_or_update(&cfg, arch, &home, ui, &opts, cancel)?;
            if ui.is_json() {
                ui.print_json(&serde_json::json!({
                    "updated": installed.is_some(),
                    "version": installed.map(|r| r.version.to_string()),
                }))?;
            } else {
                ui.outro("Done");
            }
            Ok(())
        }
        Some(Command::Rollback { version }) => {
            let restored = service::rollback(&cfg, arch, &home, version.as_deref())?;
            if ui.is_json() {
                ui.print_json(&restored)?;
            } else {
                ui.success(&format!("Rolled back to {}", restored.version));
            }
            Ok(())
        }
        Some(Command::List) => {
            let report = service::list(&cfg, arch, &home)?;
            if ui.is_json() {
                ui.print_json(&report)?;
            } else {
                ui.info(&format!(
                    "Installed: {} ({})",
                    report
                        .installed_version
                        .as_deref()
                        .unwrap_or("not installed"),
                    report.install_dir.display()
                ));
                if report.backups.is_empty() {
                    ui.info("Backups: none");
                } else {
                    for bkp in &report.backups {
                        ui.info(&format!(
                            "Backup: {} ({})",
                            bkp.version,
                            bkp.modified.format("%Y-%m-%d %H:%M")
                        ));
                    }
                }
            }
            Ok(())
        }
        Some(Command::Agy) => {
            let report = service::update_agy("agy")?;
            if ui.is_json() {
                ui.print_json(&report)?;
            } else {
                ui.info(&format!(
                    "agy: {} -> {}",
                    report.before.as_deref().unwrap_or("unknown"),
                    report.after.as_deref().unwrap_or("unknown")
                ));
                if !report.output.is_empty() {
                    println!("{}", report.output);
                }
            }
            Ok(())
        }
        Some(Command::Desktop { remove }) => {
            service::desktop_action(&cfg, arch, &home, remove)?;
            if remove {
                ui.success("Removed desktop entry and icon");
            } else {
                ui.success("Updated desktop entry and icon");
            }
            Ok(())
        }
        Some(Command::Migrate) => {
            let report = service::migrate("agy", &home, ui, cli.yes)?;
            if ui.is_json() {
                ui.print_json(&report)?;
            } else {
                if let Some(list) = report.plugin_list {
                    println!("{list}");
                }
                ui.success("Migration check complete");
            }
            Ok(())
        }
        Some(Command::Recover(args)) => {
            let choice = if args.resume {
                Some(RecoveryChoice::Resume)
            } else if args.rollback {
                Some(RecoveryChoice::RollbackAndClean)
            } else if args.clean {
                Some(RecoveryChoice::CleanOnly)
            } else {
                None
            };
            let opts = InstallOptions {
                yes: cli.yes,
                ..InstallOptions::default()
            };
            service::recover(&cfg, arch, &home, ui, choice, &opts, cancel)
        }
        Some(Command::Completions { .. }) => Ok(()),
    }
}

fn run_default(
    cfg: &Config,
    arch: Arch,
    home: &Path,
    ui: Ui,
    yes: bool,
    cancel: &Cancel,
) -> Result<()> {
    ui.intro("make-agy");
    let report = service::check(cfg, arch, home)?;
    if ui.is_json() {
        ui.print_json(&report)?;
        return Ok(());
    }
    ui.status_card(
        report.installed_version.as_deref(),
        Some(&report.latest_version),
        report.update_available,
        arch,
    );
    if !report.update_available {
        ui.outro("Already up to date");
        return Ok(());
    }
    let proceed = if yes {
        true
    } else if ui.is_interactive() {
        ui.confirm(&format!("Update to {}?", report.latest_version), true)?
    } else {
        false
    };
    if proceed {
        let opts = InstallOptions {
            yes,
            ..InstallOptions::default()
        };
        service::install_or_update(cfg, arch, home, ui, &opts, cancel)?;
    }
    ui.outro("Done");
    Ok(())
}
