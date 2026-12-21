//! CLI definitions, command dispatch, and exit codes.

pub mod ui;

use std::io;
use std::path::PathBuf;

use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::{Shell, generate};
use serde::Serialize;

use crate::cli::ui::Ui;
use crate::core::config::Config;
use crate::core::domain::{Arch, Cancel};
use crate::core::error::{AppError, Result};
use crate::service::{self, CheckReport, Context, InstallOptions, ListReport, RecoveryChoice};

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
    /// Check GitHub Releases and update `make-agy` itself.
    SelfUpdate,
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
        let launch = match (self.launch, self.no_launch) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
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

impl RecoverArgs {
    /// `None` means "ask the user".
    const fn choice(&self) -> Option<RecoveryChoice> {
        if self.resume {
            Some(RecoveryChoice::Resume)
        } else if self.rollback {
            Some(RecoveryChoice::RollbackAndClean)
        } else if self.clean {
            Some(RecoveryChoice::CleanOnly)
        } else {
            None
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

fn dispatch(cli: Cli, ui: Ui, cancel: &Cancel) -> Result<()> {
    // Completions need neither configuration nor a supported architecture.
    if let Some(Command::Completions { shell }) = cli.command {
        print_completions(shell);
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
    let ctx = Context::new(&cfg, arch, &home, ui, cancel);
    let yes = cli.yes;

    if !matches!(cli.command, Some(Command::SelfUpdate)) {
        service::maybe_auto_self_update(&ctx);
    }

    match cli.command {
        None => run_default(&ctx, yes),
        Some(Command::Check) => cmd_check(&ctx),
        Some(Command::Install(args) | Command::Update(args)) => cmd_install(&ctx, &args, yes),
        Some(Command::Rollback { version }) => cmd_rollback(&ctx, version.as_deref()),
        Some(Command::List) => cmd_list(&ctx),
        Some(Command::Agy) => cmd_agy(ui),
        Some(Command::Desktop { remove }) => cmd_desktop(&ctx, remove),
        Some(Command::Migrate) => cmd_migrate(&ctx, yes),
        Some(Command::Recover(args)) => {
            let opts = InstallOptions {
                yes,
                ..InstallOptions::default()
            };
            service::recover(&ctx, args.choice(), &opts)
        }
        Some(Command::SelfUpdate) => cmd_self_update(&ctx),
        // Already handled before configuration is loaded.
        Some(Command::Completions { .. }) => Ok(()),
    }
}

fn print_completions(shell: Shell) {
    let mut cmd = Cli::command();
    generate(shell, &mut cmd, "make-agy", &mut io::stdout());
}

/// Print `report` as JSON in `--json` mode, otherwise run the human-readable `render`.
fn present<T: Serialize>(ui: Ui, report: &T, render: impl FnOnce()) -> Result<()> {
    if ui.is_json() {
        ui.print_json(report)
    } else {
        render();
        Ok(())
    }
}

fn show_status(ctx: &Context, report: &CheckReport) {
    ctx.ui.status_card(
        report.installed_version.as_deref(),
        Some(&report.latest_version),
        report.update_available,
        ctx.arch,
    );
}

fn cmd_check(ctx: &Context) -> Result<()> {
    let report = service::check(ctx)?;
    present(ctx.ui, &report, || {
        show_status(ctx, &report);
        service::show_config_advice(ctx.ui, &report.config_advice);
    })
}

fn cmd_self_update(ctx: &Context) -> Result<()> {
    let report = service::self_update_make_agy(ctx)?;
    present(ctx.ui, &report, || {
        if report.updated {
            ctx.ui.success(&format!(
                "Updated make-agy: {} -> {} ({})",
                report.current_version, report.latest_version, report.repo
            ));
        } else {
            ctx.ui.success(&format!(
                "make-agy is already up to date ({})",
                report.current_version
            ));
        }
    })
}

fn cmd_install(ctx: &Context, args: &UpdateArgs, yes: bool) -> Result<()> {
    ctx.ui.intro("make-agy");
    let (_, advice) = service::discover_and_advise(ctx);
    service::show_config_advice(ctx.ui, &advice);
    let installed = service::install_or_update(ctx, &args.to_options(yes))?;
    let summary = serde_json::json!({
        "updated": installed.is_some(),
        "version": installed.map(|release| release.version.to_string()),
    });
    present(ctx.ui, &summary, || ctx.ui.outro("Done"))
}

fn cmd_rollback(ctx: &Context, version: Option<&str>) -> Result<()> {
    let restored = service::rollback(ctx, version)?;
    present(ctx.ui, &restored, || {
        ctx.ui
            .success(&format!("Rolled back to {}", restored.version));
    })
}

fn cmd_list(ctx: &Context) -> Result<()> {
    let report = service::list(ctx)?;
    present(ctx.ui, &report, || print_list(ctx.ui, &report))
}

fn print_list(ui: Ui, report: &ListReport) {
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
    }
    for backup in &report.backups {
        ui.info(&format!(
            "Backup: {} ({})",
            backup.version,
            backup.modified.format("%Y-%m-%d %H:%M")
        ));
    }
}

fn cmd_agy(ui: Ui) -> Result<()> {
    let report = service::update_agy("agy")?;
    present(ui, &report, || {
        ui.info(&format!(
            "agy: {} -> {}",
            report.before.as_deref().unwrap_or("unknown"),
            report.after.as_deref().unwrap_or("unknown")
        ));
        if !report.output.is_empty() {
            println!("{}", report.output);
        }
    })
}

fn cmd_desktop(ctx: &Context, remove: bool) -> Result<()> {
    service::desktop_action(ctx, remove)?;
    ctx.ui.success(if remove {
        "Removed desktop entry and icon"
    } else {
        "Updated desktop entry and icon"
    });
    Ok(())
}

fn cmd_migrate(ctx: &Context, yes: bool) -> Result<()> {
    let report = service::migrate("agy", ctx.home, ctx.ui, yes)?;
    present(ctx.ui, &report, || {
        if let Some(list) = &report.plugin_list {
            println!("{list}");
        }
        ctx.ui.success("Migration check complete");
    })
}

/// Default flow: show installed vs latest and offer to update.
fn run_default(ctx: &Context, yes: bool) -> Result<()> {
    let ui = ctx.ui;
    ui.intro("make-agy");
    let report = ui.with_spinner(
        "Checking latest Antigravity release...",
        |report: &CheckReport| format!("Latest release: {}", report.latest_version),
        "Failed to check latest release",
        || service::check(ctx),
    )?;
    if ui.is_json() {
        return ui.print_json(&report);
    }
    show_status(ctx, &report);
    service::show_config_advice(ui, &report.config_advice);
    if !report.update_available {
        ui.outro("Already up to date");
        return Ok(());
    }
    let proceed = yes
        || (ui.is_interactive()
            && ui.confirm(&format!("Update to {}?", report.latest_version), true)?);
    if proceed {
        let opts = InstallOptions {
            yes,
            ..InstallOptions::default()
        };
        service::install_or_update(ctx, &opts)?;
    }
    ui.outro("Done");
    Ok(())
}
