//! Application use cases orchestrating config, install, system, and UI modules.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use semver::Version;
use serde::Serialize;

use crate::cli::ui::Ui;
use crate::core::config::Config;
use crate::core::domain::{Arch, Backup, Cancel, Release, Stage, TransactionState};
use crate::core::error::{AppError, Result};
use crate::install::{archive, fs_ops, http};
use crate::system::{agy, desktop, process};

const STATE_SCHEMA: u32 = 1;
const TARBALL_NAME: &str = "Antigravity.tar.gz";

#[derive(Debug, Clone, Serialize)]
pub struct CheckReport {
    pub arch: String,
    pub installed_version: Option<String>,
    pub latest_version: String,
    pub download_url: String,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListReport {
    pub arch: String,
    pub install_dir: PathBuf,
    pub installed_version: Option<String>,
    pub backups: Vec<Backup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyReport {
    pub before: Option<String>,
    pub after: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrateReport {
    pub detected: Vec<String>,
    pub imported: Vec<String>,
    pub plugin_list: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InstallOptions {
    pub force: bool,
    pub kill: bool,
    pub yes: bool,
    pub launch: Option<bool>,
    pub keep_tarball: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryChoice {
    Resume,
    RollbackAndClean,
    CleanOnly,
}

/// Default location of Antigravity's `main.log` for fallback version detection.
#[must_use]
pub fn main_log_path(home: &Path) -> PathBuf {
    home.join(".config")
        .join("Antigravity")
        .join("logs")
        .join("main.log")
}

/// Check installed vs latest release without modifying disk.
pub fn check(cfg: &Config, arch: Arch, home: &Path) -> Result<CheckReport> {
    let app_dir = cfg.app_dir(arch);
    let installed =
        archive::detect_installed_version(&app_dir, &cfg.install_dir, &main_log_path(home));
    let client = build_http_client()?;
    let release = run_async(http::fetch_latest(&client, &cfg.download_page, arch))??;
    let update_available = is_update_available(installed.as_deref(), &release.version);

    Ok(CheckReport {
        arch: arch.url_segment().to_string(),
        installed_version: installed,
        latest_version: release.version.to_string(),
        download_url: release.url.to_string(),
        update_available,
    })
}

/// Install or update Antigravity Desktop using the crash-resumable state machine.
pub fn install_or_update(
    cfg: &Config,
    arch: Arch,
    home: &Path,
    ui: Ui,
    opts: &InstallOptions,
    cancel: &Cancel,
) -> Result<Option<Release>> {
    if let Some(stale) = fs_ops::load_state(&cfg.state_dir())? {
        ui.warn(&format!(
            "Found interrupted transaction for {} at stage {:?}",
            stale.release.version, stale.stage
        ));
        if ui.is_interactive() {
            let choice = prompt_recovery(ui)?;
            recover(cfg, arch, home, ui, Some(choice), opts, cancel)?;
            if choice == RecoveryChoice::Resume {
                return Ok(Some(stale.release));
            }
        } else {
            return Err(AppError::State(format!(
                "interrupted transaction for {} at stage {:?}; run `make-agy recover`",
                stale.release.version, stale.stage
            )));
        }
    }

    let app_dir = cfg.app_dir(arch);
    let installed =
        archive::detect_installed_version(&app_dir, &cfg.install_dir, &main_log_path(home));
    let spinner = ui.spinner("Checking latest Antigravity release...");
    let client = build_http_client()?;
    let release = match run_async(http::fetch_latest(&client, &cfg.download_page, arch))? {
        Ok(rel) => {
            spinner.stop(&format!("Latest release: {}", rel.version));
            rel
        }
        Err(err) => {
            spinner.error("Failed to check latest release");
            return Err(err);
        }
    };

    if !opts.force && !is_update_available(installed.as_deref(), &release.version) {
        ui.success(&format!(
            "Already up to date ({})",
            installed.as_deref().unwrap_or("unknown")
        ));
        return Ok(None);
    }

    let is_fresh = installed.is_none();
    execute_transaction(
        cfg,
        arch,
        home,
        ui,
        &release,
        Stage::Downloading,
        installed.as_deref(),
        *opts,
        cancel,
    )?;

    if is_fresh && ui.is_interactive() {
        let do_migrate = ui.confirm(
            "Migrate plugins from detected AI harnesses (e.g. Claude / Gemini)?",
            false,
        )?;
        if do_migrate {
            let _ = migrate("agy", home, ui, true);
        }
    }

    Ok(Some(release))
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "ordered transaction state machine"
)]
fn execute_transaction(
    cfg: &Config,
    arch: Arch,
    home: &Path,
    ui: Ui,
    release: &Release,
    start_stage: Stage,
    previous_version: Option<&str>,
    opts: InstallOptions,
    cancel: &Cancel,
) -> Result<()> {
    let state_dir = cfg.state_dir();
    let staging_dir = cfg.staging_dir();
    let tarball = staging_dir.join(TARBALL_NAME);
    let extract_dir = staging_dir.join("extract");
    let app_dir = cfg.app_dir(arch);

    let mut state = TransactionState {
        schema: STATE_SCHEMA,
        release: release.clone(),
        stage: start_stage,
        previous_version: previous_version.map(ToOwned::to_owned),
        started_at: Utc::now(),
    };

    if start_stage <= Stage::Verifying {
        state.stage = Stage::Downloading;
        fs_ops::save_state(&state_dir, &state)?;
        let client = build_http_client()?;
        let mut progress = ui.progress(None, &format!("Downloading {}", release.version));
        run_async(http::download(
            &client,
            release,
            &tarball,
            cfg.sha256.as_deref(),
            &mut |done, total| {
                if let Some(len) = total {
                    progress.set_length(len);
                }
                progress.set_position(done);
            },
            cancel,
        ))??;
        progress.stop(&format!("Downloaded {}", release.version));

        state.stage = Stage::Verifying;
        fs_ops::save_state(&state_dir, &state)?;
    }

    let extracted_root = if start_stage <= Stage::Extracting {
        state.stage = Stage::Extracting;
        fs_ops::save_state(&state_dir, &state)?;
        if !tarball.is_file() {
            return Err(AppError::State(format!(
                "missing downloaded tarball at {}; choose rollback or restart",
                tarball.display()
            )));
        }
        let spinner = ui.spinner("Extracting archive...");
        match archive::extract_tar_gz(&tarball, &extract_dir, arch.dir_name()) {
            Ok(root) => {
                spinner.stop("Extracted archive");
                root
            }
            Err(err) => {
                spinner.error("Extraction failed");
                return Err(err);
            }
        }
    } else {
        extract_dir.join(arch.dir_name())
    };

    if start_stage <= Stage::StoppingProcess {
        state.stage = Stage::StoppingProcess;
        fs_ops::save_state(&state_dir, &state)?;
        let pids = process::find_running(Path::new("/proc"), &app_dir);
        if !pids.is_empty() {
            let should_kill = if opts.kill {
                true
            } else if ui.is_interactive() {
                ui.confirm(
                    &format!("Antigravity is running (pids {pids:?}). Stop it to continue?"),
                    true,
                )?
            } else {
                false
            };
            if !should_kill {
                return Err(AppError::AppRunning(pids));
            }
            let spinner = ui.spinner("Stopping running Antigravity processes...");
            process::stop(&pids, cfg.stop_timeout)?;
            spinner.stop("Stopped running processes");
        }
    }

    if start_stage <= Stage::Swapping {
        state.stage = Stage::Swapping;
        fs_ops::save_state(&state_dir, &state)?;
        if extracted_root.exists() {
            fs_ops::swap_in(
                &app_dir,
                &extracted_root,
                &cfg.backups_dir(),
                previous_version,
            )?;
        }
    }

    state.stage = Stage::Finalizing;
    fs_ops::save_state(&state_dir, &state)?;
    fs_ops::write_installed_version(&cfg.install_dir, &release.version.to_string())?;
    fs_ops::prune_backups(&cfg.backups_dir(), cfg.backup_count)?;

    if let Some(exe) = archive::find_executable(&app_dir) {
        let (desktop_apps_dir, icon_dir) = desktop::default_dirs(home);
        let icon = archive::read_asar_file(&app_dir, "icon.png").ok();
        desktop::write_entry(&desktop_apps_dir, &icon_dir, &exe, icon.as_deref())?;
    }

    let keep_tarball = opts.keep_tarball.unwrap_or(cfg.keep_tarball);
    if keep_tarball && tarball.is_file() {
        let kept = cfg
            .install_dir
            .join(format!("Antigravity-{}.tar.gz", release.version));
        let _ = fs::rename(&tarball, kept);
    }

    fs_ops::clean_staging(&staging_dir)?;
    fs_ops::clear_state(&state_dir)?;

    let should_launch = opts.launch.unwrap_or(cfg.auto_launch);
    if should_launch && let Some(exe) = archive::find_executable(&app_dir) {
        process::launch_detached(&exe)?;
        ui.info("Launched Antigravity");
    }

    ui.success(&format!("Installed Antigravity {}", release.version));
    Ok(())
}

/// Roll back to `version` (or the newest backup).
pub fn rollback(cfg: &Config, arch: Arch, home: &Path, version: Option<&str>) -> Result<Backup> {
    let app_dir = cfg.app_dir(arch);
    let current =
        archive::detect_installed_version(&app_dir, &cfg.install_dir, &main_log_path(home));
    let restored = fs_ops::rollback(&app_dir, &cfg.backups_dir(), version, current.as_deref())?;
    fs_ops::write_installed_version(&cfg.install_dir, &restored.version)?;
    if let Some(exe) = archive::find_executable(&app_dir) {
        let (desktop_apps_dir, icon_dir) = desktop::default_dirs(home);
        let icon = archive::read_asar_file(&app_dir, "icon.png").ok();
        desktop::write_entry(&desktop_apps_dir, &icon_dir, &exe, icon.as_deref())?;
    }
    Ok(restored)
}

/// List installed version and available backups.
pub fn list(cfg: &Config, arch: Arch, home: &Path) -> Result<ListReport> {
    let app_dir = cfg.app_dir(arch);
    let installed =
        archive::detect_installed_version(&app_dir, &cfg.install_dir, &main_log_path(home));
    let backups = fs_ops::list_backups(&cfg.backups_dir())?;
    Ok(ListReport {
        arch: arch.url_segment().to_string(),
        install_dir: cfg.install_dir.clone(),
        installed_version: installed,
        backups,
    })
}

/// Run `agy update` and report before/after versions.
pub fn update_agy(program: &str) -> Result<AgyReport> {
    let before = agy::version(program)?;
    if before.is_none() {
        return Err(AppError::External {
            program: program.to_string(),
            reason: "not found on PATH; install the `agy` CLI first".to_string(),
        });
    }
    let output = agy::update(program)?;
    let after = agy::version(program)?;
    Ok(AgyReport {
        before,
        after,
        output,
    })
}

/// Create/refresh or remove the desktop entry and icon.
pub fn desktop_action(cfg: &Config, arch: Arch, home: &Path, remove: bool) -> Result<()> {
    let (desktop_apps_dir, icon_dir) = desktop::default_dirs(home);
    if remove {
        return desktop::remove_entry(&desktop_apps_dir, &icon_dir);
    }
    let app_dir = cfg.app_dir(arch);
    let exe = archive::find_executable(&app_dir).ok_or_else(|| {
        AppError::State(format!(
            "no Antigravity executable found in {}",
            app_dir.display()
        ))
    })?;
    let icon = archive::read_asar_file(&app_dir, "icon.png").ok();
    desktop::write_entry(&desktop_apps_dir, &icon_dir, &exe, icon.as_deref())
}

/// Detect other harnesses and optionally import supported plugins into `agy`.
pub fn migrate(program: &str, home: &Path, ui: Ui, yes: bool) -> Result<MigrateReport> {
    let detected = agy::detect_harnesses(home);
    let detected_labels: Vec<String> = detected.iter().map(|h| h.label().to_string()).collect();
    let mut imported = Vec::new();
    let mut plugin_list = None;

    for harness in detected {
        if let Some(source) = harness.import_source() {
            let should_import = if yes {
                true
            } else if ui.is_interactive() {
                ui.confirm(&format!("Import plugins from {}?", harness.label()), false)?
            } else {
                false
            };
            if should_import {
                let out = agy::import_plugins(program, source)?;
                ui.info(&format!("Imported {source}: {out}"));
                imported.push(source.to_string());
            }
        } else {
            ui.info(&format!(
                "Detected {} (manual migration only)",
                harness.label()
            ));
        }
    }

    if !imported.is_empty() {
        plugin_list = agy::list_plugins(program).ok();
    }

    Ok(MigrateReport {
        detected: detected_labels,
        imported,
        plugin_list,
    })
}

/// Recover from an interrupted transaction.
pub fn recover(
    cfg: &Config,
    arch: Arch,
    home: &Path,
    ui: Ui,
    choice: Option<RecoveryChoice>,
    opts: &InstallOptions,
    cancel: &Cancel,
) -> Result<()> {
    let Some(state) = fs_ops::load_state(&cfg.state_dir())? else {
        ui.info("No interrupted transaction found.");
        return Ok(());
    };

    let selected = match choice {
        Some(c) => c,
        None => prompt_recovery(ui)?,
    };

    let app_dir = cfg.app_dir(arch);
    match selected {
        RecoveryChoice::CleanOnly => {
            fs_ops::clean_staging(&cfg.staging_dir())?;
            fs_ops::clear_state(&cfg.state_dir())?;
            ui.success("Cleaned staging directory and transaction state.");
            Ok(())
        }
        RecoveryChoice::RollbackAndClean => {
            if !app_dir.exists()
                && let Some(latest_backup) = fs_ops::list_backups(&cfg.backups_dir())?.first()
            {
                fs_ops::restore_backup(&app_dir, &latest_backup.path)?;
                ui.info(&format!("Restored backup {}", latest_backup.version));
            }
            fs_ops::clean_staging(&cfg.staging_dir())?;
            fs_ops::clear_state(&cfg.state_dir())?;
            ui.success("Rolled back and cleaned leftovers.");
            Ok(())
        }
        RecoveryChoice::Resume => execute_transaction(
            cfg,
            arch,
            home,
            ui,
            &state.release,
            state.stage,
            state.previous_version.as_deref(),
            *opts,
            cancel,
        ),
    }
}

fn prompt_recovery(ui: Ui) -> Result<RecoveryChoice> {
    ui.select(
        "How would you like to recover the interrupted transaction?",
        &[
            (
                RecoveryChoice::Resume,
                "Resume",
                "Continue from the last started stage",
            ),
            (
                RecoveryChoice::RollbackAndClean,
                "Rollback and clean",
                "Restore backup if app dir is missing and delete leftovers",
            ),
            (
                RecoveryChoice::CleanOnly,
                "Clean only",
                "Remove staging files and state.json",
            ),
        ],
    )
}

#[must_use]
pub fn is_update_available(installed: Option<&str>, latest: &Version) -> bool {
    let Some(installed_str) = installed else {
        return true;
    };
    let trimmed = installed_str.trim().trim_start_matches('v');
    Version::parse(trimmed).map_or_else(|_| trimmed != latest.to_string(), |inst| *latest > inst)
}

fn build_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("make-agy/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| AppError::Network(format!("build HTTP client: {err}")))
}

fn run_async<F: std::future::Future>(future: F) -> Result<F::Output> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| AppError::Network(format!("init async runtime: {err}")))?;
    Ok(rt.block_on(future))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use url::Url;

    #[test]
    fn compares_installed_and_latest_versions() {
        assert!(is_update_available(None, &Version::new(2, 0, 0)));
        assert!(is_update_available(Some("1.9.0"), &Version::new(2, 0, 0)));
        assert!(!is_update_available(Some("2.0.0"), &Version::new(2, 0, 0)));
        assert!(!is_update_available(Some("2.1.0"), &Version::new(2, 0, 0)));
        assert!(!is_update_available(Some("v2.0.0"), &Version::new(2, 0, 0)));
    }

    #[test]
    fn recover_rollback_restores_missing_app_and_clears_state() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            install_dir: dir.path().to_path_buf(),
            download_page: Url::parse("https://antigravity.google/download/").unwrap(),
            backup_count: 2,
            sha256: None,
            auto_launch: false,
            stop_timeout: std::time::Duration::from_secs(5),
            keep_tarball: false,
        };
        let app_dir = cfg.app_dir(Arch::X64);
        let bkp = cfg.backups_dir().join("1.0.0");
        fs::create_dir_all(&bkp).unwrap();
        fs::write(bkp.join("marker"), "restored").unwrap();
        fs::create_dir_all(cfg.staging_dir()).unwrap();

        let state = TransactionState {
            schema: STATE_SCHEMA,
            release: Release {
                version: Version::new(2, 0, 0),
                url: Url::parse("https://storage.googleapis.com/antigravity-public/antigravity-hub/2.0.0-x/linux-x64/Antigravity.tar.gz").unwrap(),
            },
            stage: Stage::Swapping,
            previous_version: Some("1.0.0".to_string()),
            started_at: Utc::now(),
        };
        fs_ops::save_state(&cfg.state_dir(), &state).unwrap();

        let ui = Ui::detect(false, true);
        let cancel = Arc::new(AtomicBool::new(false));
        let opts = InstallOptions::default();

        recover(
            &cfg,
            Arch::X64,
            dir.path(),
            ui,
            Some(RecoveryChoice::RollbackAndClean),
            &opts,
            &cancel,
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(app_dir.join("marker")).unwrap(),
            "restored"
        );
        assert!(!cfg.staging_dir().exists());
        assert!(fs_ops::load_state(&cfg.state_dir()).unwrap().is_none());
    }
}
