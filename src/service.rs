//! Application use cases orchestrating config, install, system, and UI modules.

use std::cell::OnceCell;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use semver::Version;
use serde::Serialize;

use crate::cli::ui::Ui;
use crate::core::config::Config;
use crate::core::domain::{Arch, Backup, Cancel, Release, Stage, TransactionState};
use crate::core::error::{AppError, Result};
use crate::install::http::Http;
use crate::install::{archive, fs_ops, self_update};
use crate::system::discovery::{self, ConfigAdvice, DiscoveredInstall};
use crate::system::{agy, desktop, process};

const STATE_SCHEMA: u32 = 1;
const TARBALL_NAME: &str = "Antigravity.tar.gz";
const GITHUB_API_BASE: &str = "https://api.github.com";

#[derive(Debug, Clone, Serialize)]
pub struct CheckReport {
    pub arch: String,
    pub installed_version: Option<String>,
    pub latest_version: String,
    pub download_url: String,
    pub update_available: bool,
    pub discovered_installs: Vec<DiscoveredInstall>,
    pub config_advice: ConfigAdvice,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelfUpdateReport {
    pub repo: String,
    pub current_version: String,
    pub latest_version: String,
    pub updated: bool,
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

/// Inputs shared by every use case, plus lazily created network state.
///
/// The HTTP client and the latest-release lookup are created on first use and then reused, so
/// commands that never touch the network (`list`, `rollback`, ...) pay nothing and the default
/// flow (`check` followed by `install`) hits the download page only once.
pub struct Context<'a> {
    pub cfg: &'a Config,
    pub arch: Arch,
    pub home: &'a Path,
    pub ui: Ui,
    pub cancel: &'a Cancel,
    http: OnceCell<Http>,
    latest: OnceCell<Release>,
}

impl<'a> Context<'a> {
    #[must_use]
    pub const fn new(
        cfg: &'a Config,
        arch: Arch,
        home: &'a Path,
        ui: Ui,
        cancel: &'a Cancel,
    ) -> Self {
        Self {
            cfg,
            arch,
            home,
            ui,
            cancel,
            http: OnceCell::new(),
            latest: OnceCell::new(),
        }
    }

    fn app_dir(&self) -> PathBuf {
        self.cfg.app_dir(self.arch)
    }

    fn installed_version(&self) -> Option<String> {
        archive::detect_installed_version(
            &self.app_dir(),
            &self.cfg.install_dir,
            &main_log_path(self.home),
        )
    }

    fn http(&self) -> Result<&Http> {
        if let Some(http) = self.http.get() {
            return Ok(http);
        }
        let http = Http::new()?;
        Ok(self.http.get_or_init(|| http))
    }

    /// Newest release for the host architecture; fetched once per run.
    fn latest_release(&self) -> Result<&Release> {
        if let Some(release) = self.latest.get() {
            return Ok(release);
        }
        let release = self
            .http()?
            .fetch_latest(&self.cfg.download_page, self.arch)?;
        Ok(self.latest.get_or_init(|| release))
    }

    /// Fetch the latest release under a spinner, skipping the spinner when already cached.
    fn resolve_latest(&self) -> Result<&Release> {
        if let Some(release) = self.latest.get() {
            return Ok(release);
        }
        self.ui.with_spinner(
            "Checking latest Antigravity release...",
            |release: &&Release| format!("Latest release: {}", release.version),
            "Failed to check latest release",
            || self.latest_release(),
        )
    }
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
pub fn check(ctx: &Context) -> Result<CheckReport> {
    let installed = ctx.installed_version();
    let release = ctx.latest_release()?;
    let (discovered_installs, config_advice) = discover_and_advise(ctx);
    Ok(CheckReport {
        arch: ctx.arch.url_segment().to_string(),
        update_available: is_update_available(installed.as_deref(), &release.version),
        installed_version: installed,
        latest_version: release.version.to_string(),
        download_url: release.url.to_string(),
        discovered_installs,
        config_advice,
    })
}

/// Scan existing Antigravity installations and build `.env` / `~/.bashrc` advice.
#[must_use]
pub fn discover_and_advise(ctx: &Context) -> (Vec<DiscoveredInstall>, ConfigAdvice) {
    let log = main_log_path(ctx.home);
    let installs = discovery::scan_default(ctx.home, ctx.arch, &ctx.cfg.install_dir, &log);
    let path_env = std::env::var("PATH").ok();
    let bashrc_text = fs::read_to_string(ctx.home.join(".bashrc")).ok();
    let advice = discovery::build_advice(
        &installs,
        &ctx.cfg.install_dir,
        ctx.home,
        path_env.as_deref(),
        bashrc_text.as_deref(),
    );
    (installs, advice)
}

/// Render any `.env` / `~/.bashrc` recommendations to the UI.
pub fn show_config_advice(ui: Ui, advice: &ConfigAdvice) {
    for note in &advice.env_notes {
        ui.warn(note);
    }
    for note in &advice.bashrc_notes {
        ui.info(note);
    }
}

/// Check GitHub Releases for a newer `make-agy` binary and atomically replace the current executable.
pub fn self_update_make_agy(ctx: &Context) -> Result<SelfUpdateReport> {
    let current_exe = std::env::current_exe()
        .map_err(|err| AppError::State(format!("locate current executable: {err}")))?;
    self_update_at(
        ctx,
        GITHUB_API_BASE,
        &current_exe,
        env!("CARGO_PKG_VERSION"),
    )
}

/// Best-effort automatic self-update called on startup; never fails the caller's command.
pub fn maybe_auto_self_update(ctx: &Context) {
    if !ctx.cfg.auto_self_update || ctx.ui.is_json() {
        return;
    }
    match self_update_make_agy(ctx) {
        Ok(report) if report.updated => {
            ctx.ui.success(&format!(
                "Updated make-agy from GitHub Releases: {} -> {}",
                report.current_version, report.latest_version
            ));
        }
        Ok(_) => {}
        Err(err) => {
            ctx.ui
                .warn(&format!("Skipped automatic make-agy self-update: {err}"));
        }
    }
}

fn self_update_at(
    ctx: &Context,
    api_base: &str,
    target_exe: &Path,
    current_version: &str,
) -> Result<SelfUpdateReport> {
    let http = ctx.http()?;
    let release = http.fetch_github_release(api_base, &ctx.cfg.github_repo, ctx.arch)?;
    let needs_update = is_update_available(Some(current_version), &release.version);
    if !needs_update {
        return Ok(SelfUpdateReport {
            repo: ctx.cfg.github_repo.clone(),
            current_version: current_version.to_string(),
            latest_version: release.version.to_string(),
            updated: false,
        });
    }

    let archive_bytes = http.download_github_asset(&release.asset_url)?;
    if let Some(checksums_url) = &release.checksums_url {
        let manifest_bytes = http.download_github_asset(checksums_url)?;
        let manifest = String::from_utf8_lossy(&manifest_bytes);
        if let Some(expected_sha) =
            self_update::parse_checksum_for_asset(&manifest, &release.asset_name)
        {
            self_update::verify_bytes_sha256(&archive_bytes, &expected_sha)?;
        }
    }

    self_update::replace_executable_from_tarball(&archive_bytes, target_exe)?;
    Ok(SelfUpdateReport {
        repo: ctx.cfg.github_repo.clone(),
        current_version: current_version.to_string(),
        latest_version: release.version.to_string(),
        updated: true,
    })
}

/// Install or update Antigravity Desktop using the crash-resumable state machine.
///
/// Returns the installed release, or `None` when already up to date.
pub fn install_or_update(ctx: &Context, opts: &InstallOptions) -> Result<Option<Release>> {
    if let Some(resumed) = resolve_stale_transaction(ctx, *opts)? {
        return Ok(Some(resumed));
    }

    let installed = ctx.installed_version();
    let release = ctx.resolve_latest()?;

    if !opts.force && !is_update_available(installed.as_deref(), &release.version) {
        ctx.ui.success(&format!(
            "Already up to date ({})",
            installed.as_deref().unwrap_or("unknown")
        ));
        return Ok(None);
    }

    let is_fresh = installed.is_none();
    Transaction::new(
        ctx,
        release,
        installed.as_deref(),
        *opts,
        Stage::Downloading,
    )
    .run()?;

    if is_fresh
        && ctx.ui.is_interactive()
        && ctx.ui.confirm(
            "Migrate plugins from detected AI harnesses (e.g. Claude / Gemini)?",
            false,
        )?
    {
        // Migration is a convenience after a successful install; its failure must not fail the run.
        let _ = migrate("agy", ctx.home, ctx.ui, true);
    }

    Ok(Some(release.clone()))
}

/// Deal with a leftover transaction before starting a new one.
///
/// Returns the release when the user chose to resume and it completed.
fn resolve_stale_transaction(ctx: &Context, opts: InstallOptions) -> Result<Option<Release>> {
    let Some(stale) = fs_ops::load_state(&ctx.cfg.state_dir())? else {
        return Ok(None);
    };
    ctx.ui.warn(&format!(
        "Found interrupted transaction for {} at stage {:?}",
        stale.release.version, stale.stage
    ));
    if !ctx.ui.is_interactive() {
        return Err(AppError::State(format!(
            "interrupted transaction for {} at stage {:?}; run `make-agy recover`",
            stale.release.version, stale.stage
        )));
    }

    let choice = prompt_recovery(ctx.ui)?;
    recover(ctx, Some(choice), &opts)?;
    Ok((choice == RecoveryChoice::Resume).then_some(stale.release))
}

/// One install/update run, resumable from any [`Stage`]. Each stage persists its marker
/// before doing work, so an interrupted run can continue from the last started stage.
struct Transaction<'a> {
    ctx: &'a Context<'a>,
    release: &'a Release,
    opts: InstallOptions,
    start_stage: Stage,
    state: TransactionState,
    state_dir: PathBuf,
    app_dir: PathBuf,
    tarball: PathBuf,
    extract_dir: PathBuf,
}

impl<'a> Transaction<'a> {
    fn new(
        ctx: &'a Context<'a>,
        release: &'a Release,
        previous_version: Option<&str>,
        opts: InstallOptions,
        start_stage: Stage,
    ) -> Self {
        let staging_dir = ctx.cfg.staging_dir();
        Self {
            ctx,
            release,
            opts,
            start_stage,
            state: TransactionState {
                schema: STATE_SCHEMA,
                release: release.clone(),
                stage: start_stage,
                previous_version: previous_version.map(ToOwned::to_owned),
                started_at: Utc::now(),
            },
            state_dir: ctx.cfg.state_dir(),
            app_dir: ctx.app_dir(),
            tarball: staging_dir.join(TARBALL_NAME),
            extract_dir: staging_dir.join("extract"),
        }
    }

    fn run(mut self) -> Result<()> {
        if self.start_stage <= Stage::Verifying {
            self.download()?;
        }
        let extracted_root = if self.start_stage <= Stage::Extracting {
            self.extract()?
        } else {
            self.extract_dir.join(self.ctx.arch.dir_name())
        };
        if self.start_stage <= Stage::StoppingProcess {
            self.stop_running_app()?;
        }
        if self.start_stage <= Stage::Swapping {
            self.swap(&extracted_root)?;
        }
        self.finalize()
    }

    /// Record that `stage` has started.
    fn enter(&mut self, stage: Stage) -> Result<()> {
        self.state.stage = stage;
        fs_ops::save_state(&self.state_dir, &self.state)
    }

    fn download(&mut self) -> Result<()> {
        self.enter(Stage::Downloading)?;
        let version = &self.release.version;
        let ui = self.ctx.ui;
        let mut progress = None;
        let result = self.ctx.http()?.download(
            self.release,
            &self.tarball,
            self.ctx.cfg.sha256.as_deref(),
            &mut |done, total| {
                let bar = progress
                    .get_or_insert_with(|| ui.progress(total, &format!("Downloading {version}")));
                if let Some(len) = total {
                    bar.set_length(len);
                }
                bar.set_position(done);
            },
            self.ctx.cancel,
        );
        match (result, progress) {
            (Ok(()), Some(bar)) => bar.stop(&format!("Downloaded {version}")),
            (Err(err), Some(bar)) => {
                bar.error("Download failed");
                return Err(err);
            }
            (Ok(()), None) => {}
            (Err(err), None) => return Err(err),
        }
        self.enter(Stage::Verifying)
    }

    fn extract(&mut self) -> Result<PathBuf> {
        self.enter(Stage::Extracting)?;
        if !self.tarball.is_file() {
            return Err(AppError::State(format!(
                "missing downloaded tarball at {}; choose rollback or restart",
                self.tarball.display()
            )));
        }
        self.ctx.ui.with_spinner(
            "Extracting archive...",
            |_| "Extracted archive".to_string(),
            "Extraction failed",
            || archive::extract_tar_gz(&self.tarball, &self.extract_dir, self.ctx.arch.dir_name()),
        )
    }

    fn stop_running_app(&mut self) -> Result<()> {
        self.enter(Stage::StoppingProcess)?;
        let pids = process::find_running(Path::new("/proc"), &self.app_dir);
        if pids.is_empty() {
            return Ok(());
        }
        if !self.confirm_stop(&pids)? {
            return Err(AppError::AppRunning(pids));
        }
        self.ctx.ui.with_spinner(
            "Stopping running Antigravity processes...",
            |()| "Stopped running processes".to_string(),
            "Failed to stop running processes",
            || process::stop(&pids, self.ctx.cfg.stop_timeout),
        )
    }

    fn confirm_stop(&self, pids: &[u32]) -> Result<bool> {
        if self.opts.kill {
            return Ok(true);
        }
        if !self.ctx.ui.is_interactive() {
            return Ok(false);
        }
        self.ctx.ui.confirm(
            &format!("Antigravity is running (pids {pids:?}). Stop it to continue?"),
            true,
        )
    }

    fn swap(&mut self, extracted_root: &Path) -> Result<()> {
        self.enter(Stage::Swapping)?;
        if extracted_root.exists() {
            fs_ops::swap_in(
                &self.app_dir,
                extracted_root,
                &self.ctx.cfg.backups_dir(),
                self.state.previous_version.as_deref(),
            )?;
        }
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        self.enter(Stage::Finalizing)?;
        let cfg = self.ctx.cfg;
        let version = self.release.version.to_string();
        fs_ops::write_installed_version(&cfg.install_dir, &version)?;
        fs_ops::prune_backups(&cfg.backups_dir(), cfg.backup_count)?;

        let exe = archive::find_executable(&self.app_dir);
        let mut no_sandbox = false;
        if let Some(exe) = &exe {
            no_sandbox = refresh_desktop_entry(self.ctx.home, &self.app_dir, exe, self.ctx.ui)?;
        }

        if self.opts.keep_tarball.unwrap_or(cfg.keep_tarball) && self.tarball.is_file() {
            let kept = cfg
                .install_dir
                .join(format!("Antigravity-{version}.tar.gz"));
            // Keeping the tarball is optional; a failed rename must not undo a finished install.
            let _ = fs::rename(&self.tarball, kept);
        }

        fs_ops::clean_staging(&cfg.staging_dir())?;
        fs_ops::clear_state(&self.state_dir)?;

        if self.opts.launch.unwrap_or(cfg.auto_launch)
            && let Some(exe) = &exe
        {
            process::launch_detached(exe, no_sandbox)?;
            self.ctx.ui.info("Launched Antigravity");
        }

        self.ctx
            .ui
            .success(&format!("Installed Antigravity {version}"));
        Ok(())
    }
}

/// (Re)write the `.desktop` entry for `exe`, using the icon bundled in the app when present.
///
/// Returns `true` if `--no-sandbox` was added as a fallback for `AppArmor` userns restrictions.
fn refresh_desktop_entry(home: &Path, app_dir: &Path, exe: &Path, ui: Ui) -> Result<bool> {
    let no_sandbox = ensure_launchable(exe, ui);
    let (entries_dir, icon_dir) = desktop::default_dirs(home);
    let icon = archive::read_asar_file(app_dir, "icon.png").ok();
    desktop::write_entry(&entries_dir, &icon_dir, exe, icon.as_deref(), no_sandbox)?;
    Ok(no_sandbox)
}

/// Ensure Antigravity can start when `AppArmor` restricts unprivileged user namespaces.
///
/// In interactive mode, offers once to install `/etc/apparmor.d/antigravity` via `sudo`.
/// Returns `true` when the `--no-sandbox` fallback should be used.
fn ensure_launchable(exe: &Path, ui: Ui) -> bool {
    let sysctl = Path::new(desktop::USERNS_SYSCTL_PATH);
    let profile = Path::new(desktop::APPARMOR_PROFILE_PATH);
    if !desktop::needs_sandbox_workaround(exe, sysctl, profile) {
        return false;
    }

    if ui.is_interactive() {
        let prompt = format!(
            "AppArmor restricts user namespaces on this system. \
             Configure {} with sudo to keep sandboxing enabled?",
            desktop::APPARMOR_PROFILE_PATH
        );
        if ui.confirm(&prompt, true).unwrap_or(false) {
            match desktop::install_apparmor_profile(exe, profile) {
                Ok(()) => {
                    ui.success(&format!(
                        "Configured AppArmor profile {}",
                        desktop::APPARMOR_PROFILE_PATH
                    ));
                    return false;
                }
                Err(err) => {
                    ui.warn(&format!("Failed to configure AppArmor profile: {err}"));
                }
            }
        }
    }

    ui.warn(&format!(
        "Using --no-sandbox fallback because AppArmor restricts user namespaces. \
         Re-run `make-agy desktop` to configure {} with sudo.",
        desktop::APPARMOR_PROFILE_PATH
    ));
    true
}

/// Roll back to `version` (or the newest backup).
pub fn rollback(ctx: &Context, version: Option<&str>) -> Result<Backup> {
    let app_dir = ctx.app_dir();
    let current = ctx.installed_version();
    let restored = fs_ops::rollback(
        &app_dir,
        &ctx.cfg.backups_dir(),
        version,
        current.as_deref(),
    )?;
    fs_ops::write_installed_version(&ctx.cfg.install_dir, &restored.version)?;
    if let Some(exe) = archive::find_executable(&app_dir) {
        let _ = refresh_desktop_entry(ctx.home, &app_dir, &exe, ctx.ui)?;
    }
    Ok(restored)
}

/// List installed version and available backups.
pub fn list(ctx: &Context) -> Result<ListReport> {
    Ok(ListReport {
        arch: ctx.arch.url_segment().to_string(),
        install_dir: ctx.cfg.install_dir.clone(),
        installed_version: ctx.installed_version(),
        backups: fs_ops::list_backups(&ctx.cfg.backups_dir())?,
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
pub fn desktop_action(ctx: &Context, remove: bool) -> Result<()> {
    if remove {
        let (entries_dir, icon_dir) = desktop::default_dirs(ctx.home);
        return desktop::remove_entry(&entries_dir, &icon_dir);
    }
    let app_dir = ctx.app_dir();
    let exe = archive::find_executable(&app_dir).ok_or_else(|| {
        AppError::State(format!(
            "no Antigravity executable found in {}",
            app_dir.display()
        ))
    })?;
    let _ = refresh_desktop_entry(ctx.home, &app_dir, &exe, ctx.ui)?;
    Ok(())
}

/// Detect other harnesses and optionally import supported plugins into `agy`.
pub fn migrate(program: &str, home: &Path, ui: Ui, yes: bool) -> Result<MigrateReport> {
    let detected = agy::detect_harnesses(home);
    let detected_labels = detected.iter().map(|h| h.label().to_string()).collect();
    let mut imported = Vec::new();

    for harness in detected {
        let Some(source) = harness.import_source() else {
            ui.info(&format!(
                "Detected {} (manual migration only)",
                harness.label()
            ));
            continue;
        };
        let should_import = yes
            || (ui.is_interactive()
                && ui.confirm(&format!("Import plugins from {}?", harness.label()), false)?);
        if should_import {
            let out = agy::import_plugins(program, source)?;
            ui.info(&format!("Imported {source}: {out}"));
            imported.push(source.to_string());
        }
    }

    let plugin_list = if imported.is_empty() {
        None
    } else {
        agy::list_plugins(program).ok()
    };

    Ok(MigrateReport {
        detected: detected_labels,
        imported,
        plugin_list,
    })
}

/// Recover from an interrupted transaction.
pub fn recover(ctx: &Context, choice: Option<RecoveryChoice>, opts: &InstallOptions) -> Result<()> {
    let Some(state) = fs_ops::load_state(&ctx.cfg.state_dir())? else {
        ctx.ui.info("No interrupted transaction found.");
        return Ok(());
    };

    let selected = match choice {
        Some(choice) => choice,
        None => prompt_recovery(ctx.ui)?,
    };

    match selected {
        RecoveryChoice::CleanOnly => {
            discard_transaction(ctx)?;
            ctx.ui
                .success("Cleaned staging directory and transaction state.");
            Ok(())
        }
        RecoveryChoice::RollbackAndClean => {
            let app_dir = ctx.app_dir();
            if !app_dir.exists()
                && let Some(latest_backup) = fs_ops::list_backups(&ctx.cfg.backups_dir())?.first()
            {
                fs_ops::restore_backup(&app_dir, &latest_backup.path)?;
                ctx.ui
                    .info(&format!("Restored backup {}", latest_backup.version));
            }
            discard_transaction(ctx)?;
            ctx.ui.success("Rolled back and cleaned leftovers.");
            Ok(())
        }
        RecoveryChoice::Resume => Transaction::new(
            ctx,
            &state.release,
            state.previous_version.as_deref(),
            *opts,
            state.stage,
        )
        .run(),
    }
}

/// Remove the staging directory and the persisted transaction state.
fn discard_transaction(ctx: &Context) -> Result<()> {
    fs_ops::clean_staging(&ctx.cfg.staging_dir())?;
    fs_ops::clear_state(&ctx.cfg.state_dir())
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
            github_repo: "ChiefC0de/antigravity-updater".to_string(),
            auto_self_update: false,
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

        let cancel = Arc::new(AtomicBool::new(false));
        let ctx = Context::new(
            &cfg,
            Arch::X64,
            dir.path(),
            Ui::detect(false, true),
            &cancel,
        );

        recover(
            &ctx,
            Some(RecoveryChoice::RollbackAndClean),
            &InstallOptions::default(),
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(app_dir.join("marker")).unwrap(),
            "restored"
        );
        assert!(!cfg.staging_dir().exists());
        assert!(fs_ops::load_state(&cfg.state_dir()).unwrap().is_none());
    }

    #[test]
    fn fetches_latest_release_only_once_per_context() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (server, uri) = rt.block_on(async {
            let server = wiremock::MockServer::start().await;
            let html = r#"<a href="https://storage.googleapis.com/antigravity-public/antigravity-hub/2.39.0-abc/linux-x64/Antigravity.tar.gz">dl</a>"#;
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/download/"))
                .respond_with(wiremock::ResponseTemplate::new(200).set_body_string(html))
                .expect(1)
                .mount(&server)
                .await;
            let uri = server.uri();
            (server, uri)
        });
        drop(rt);

        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            install_dir: dir.path().to_path_buf(),
            download_page: Url::parse(&format!("{uri}/download/")).unwrap(),
            backup_count: 2,
            sha256: None,
            auto_launch: false,
            stop_timeout: std::time::Duration::from_secs(5),
            keep_tarball: false,
            github_repo: "ChiefC0de/antigravity-updater".to_string(),
            auto_self_update: false,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let ctx = Context::new(
            &cfg,
            Arch::X64,
            dir.path(),
            Ui::detect(false, true),
            &cancel,
        );

        let report = check(&ctx).unwrap();
        let cached = ctx.resolve_latest().unwrap();
        assert_eq!(report.latest_version, "2.39.0");
        assert_eq!(cached.version, Version::new(2, 39, 0));
        drop(server);
    }
}
