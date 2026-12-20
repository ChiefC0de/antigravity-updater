//! Transaction state, atomic swap, backups, rollback.
//! All paths are passed in; nothing here reads global state.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::core::domain::{Backup, TransactionState};
use crate::core::error::{AppError, Result};

const STATE_FILE: &str = "state.json";
const STATE_TMP: &str = "state.json.tmp";

/// Atomically write `<state_dir>/state.json` (tmp file, fsync, rename).
pub fn save_state(state_dir: &Path, state: &TransactionState) -> Result<()> {
    fs::create_dir_all(state_dir).map_err(AppError::io("create dir", state_dir))?;
    let tmp = state_dir.join(STATE_TMP);
    let target = state_dir.join(STATE_FILE);
    let json = serde_json::to_vec_pretty(state)
        .map_err(|err| AppError::State(format!("serialize state: {err}")))?;

    let mut file = File::create(&tmp).map_err(AppError::io("create", &tmp))?;
    file.write_all(&json).map_err(AppError::io("write", &tmp))?;
    file.sync_all().map_err(AppError::io("sync", &tmp))?;
    drop(file);

    fs::rename(&tmp, &target).map_err(AppError::io("rename", &target))?;
    Ok(())
}

/// `Ok(None)` if no state file. Corrupt file → `AppError::State`.
pub fn load_state(state_dir: &Path) -> Result<Option<TransactionState>> {
    let target = state_dir.join(STATE_FILE);
    let bytes = match fs::read(&target) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(AppError::io("read", &target)(err)),
    };
    let state = serde_json::from_slice(&bytes).map_err(|err| {
        AppError::State(format!("corrupt state file {}: {err}", target.display()))
    })?;
    Ok(Some(state))
}

pub fn clear_state(state_dir: &Path) -> Result<()> {
    let target = state_dir.join(STATE_FILE);
    match fs::remove_file(&target) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::io("remove", &target)(err)),
    }
}

/// Atomically swap `new_app` into `app_dir`, returning the backup path if one was created.
///
/// Moves an existing `app_dir` to `<backups_dir>/<old_version or "unknown">` (with `-N` on clash),
/// then moves `new_app` to `app_dir`. If the second move fails, restores the backup before returning.
pub fn swap_in(
    app_dir: &Path,
    new_app: &Path,
    backups_dir: &Path,
    old_version: Option<&str>,
) -> Result<Option<PathBuf>> {
    let backup_path = if app_dir.exists() {
        fs::create_dir_all(backups_dir).map_err(AppError::io("create dir", backups_dir))?;
        let base = sanitize_backup_name(old_version.unwrap_or("unknown"));
        let dest = unique_backup_path(backups_dir, &base);
        fs::rename(app_dir, &dest).map_err(AppError::io("rename", &dest))?;
        Some(dest)
    } else {
        None
    };

    if let Some(parent) = app_dir.parent() {
        fs::create_dir_all(parent).map_err(AppError::io("create dir", parent))?;
    }

    if let Err(err) = fs::rename(new_app, app_dir) {
        if let Some(ref bkp) = backup_path {
            let _ = fs::rename(bkp, app_dir);
        }
        return Err(AppError::io("rename", app_dir)(err));
    }

    Ok(backup_path)
}

/// Keep the newest `keep` backups by mtime, delete the rest.
pub fn prune_backups(backups_dir: &Path, keep: usize) -> Result<()> {
    let backups = list_backups(backups_dir)?;
    for backup in backups.into_iter().skip(keep) {
        fs::remove_dir_all(&backup.path).map_err(AppError::io("remove dir", &backup.path))?;
    }
    Ok(())
}

/// Newest first. Empty if dir missing.
pub fn list_backups(backups_dir: &Path) -> Result<Vec<Backup>> {
    let entries = match fs::read_dir(backups_dir) {
        Ok(it) => it,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(AppError::io("read dir", backups_dir)(err)),
    };

    let mut backups = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(AppError::io("read dir entry", backups_dir))?;
        let path = entry.path();
        let meta = entry.metadata().map_err(AppError::io("stat", &path))?;
        if !meta.is_dir() {
            continue;
        }
        let modified: DateTime<Utc> = meta.modified().map_or_else(|_| Utc::now(), DateTime::from);
        let version = entry.file_name().to_string_lossy().into_owned();
        backups.push(Backup {
            version,
            path,
            modified,
        });
    }

    backups.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.version.cmp(&a.version))
    });
    Ok(backups)
}

/// Restore `version` (or newest) into `app_dir`. The current install is moved into the backups dir
/// (named by `current_version`) so rollback is itself reversible; on failure restore the current one.
pub fn rollback(
    app_dir: &Path,
    backups_dir: &Path,
    version: Option<&str>,
    current_version: Option<&str>,
) -> Result<Backup> {
    let backups = list_backups(backups_dir)?;
    let chosen = match version {
        Some(target) => backups
            .into_iter()
            .find(|b| b.version == target)
            .ok_or_else(|| AppError::NoBackup(format!(": `{target}` not found")))?,
        None => backups
            .into_iter()
            .next()
            .ok_or_else(|| AppError::NoBackup(String::new()))?,
    };

    swap_in(app_dir, &chosen.path, backups_dir, current_version)?;
    Ok(chosen)
}

/// After an interrupted swap: if `app_dir` is missing and `backup` exists, move it back.
pub fn restore_backup(app_dir: &Path, backup: &Path) -> Result<()> {
    if !app_dir.exists() && backup.exists() {
        if let Some(parent) = app_dir.parent() {
            fs::create_dir_all(parent).map_err(AppError::io("create dir", parent))?;
        }
        fs::rename(backup, app_dir).map_err(AppError::io("rename", app_dir))?;
    }
    Ok(())
}

/// Delete the staging dir (and any `*.part` / tarball inside it). Missing is fine.
pub fn clean_staging(staging_dir: &Path) -> Result<()> {
    match fs::remove_dir_all(staging_dir) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::io("remove dir", staging_dir)(err)),
    }
}

/// Write `<install_dir>/.installed-version`.
pub fn write_installed_version(install_dir: &Path, version: &str) -> Result<()> {
    fs::create_dir_all(install_dir).map_err(AppError::io("create dir", install_dir))?;
    let tmp = install_dir.join(".installed-version.tmp");
    let target = install_dir.join(".installed-version");
    let mut file = File::create(&tmp).map_err(AppError::io("create", &tmp))?;
    writeln!(file, "{version}").map_err(AppError::io("write", &tmp))?;
    file.sync_all().map_err(AppError::io("sync", &tmp))?;
    drop(file);
    fs::rename(&tmp, &target).map_err(AppError::io("rename", &target))?;
    Ok(())
}

fn sanitize_backup_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn unique_backup_path(backups_dir: &Path, base: &str) -> PathBuf {
    let candidate = backups_dir.join(base);
    if !candidate.exists() {
        return candidate;
    }
    for idx in 2.. {
        let next = backups_dir.join(format!("{base}-{idx}"));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use crate::core::domain::{Release, Stage};
    use semver::Version;
    use url::Url;

    fn sample_state(stage: Stage) -> TransactionState {
        TransactionState {
            schema: 1,
            release: Release {
                version: Version::new(2, 39, 0),
                url: Url::parse("https://storage.googleapis.com/antigravity-public/antigravity-hub/2.39.0-x/linux-x64/Antigravity.tar.gz").unwrap(),
            },
            stage,
            previous_version: Some("2.38.0".to_string()),
            started_at: Utc::now(),
        }
    }

    #[test]
    fn saves_loads_and_clears_state() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_state(dir.path()).unwrap().is_none());

        let state = sample_state(Stage::Downloading);
        save_state(dir.path(), &state).unwrap();
        let loaded = load_state(dir.path()).unwrap().unwrap();
        assert_eq!(loaded.stage, Stage::Downloading);
        assert_eq!(loaded.release.version, Version::new(2, 39, 0));

        clear_state(dir.path()).unwrap();
        assert!(load_state(dir.path()).unwrap().is_none());
    }

    #[test]
    fn reports_corrupt_state_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), "{not json").unwrap();
        assert!(matches!(load_state(dir.path()), Err(AppError::State(_))));
    }

    #[test]
    fn swaps_in_new_app_and_backs_up_old() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let new_app = dir.path().join("staging/Antigravity-x64");
        let backups = dir.path().join("backups");

        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("marker"), "old").unwrap();
        fs::create_dir_all(&new_app).unwrap();
        fs::write(new_app.join("marker"), "new").unwrap();

        let bkp = swap_in(&app_dir, &new_app, &backups, Some("1.0.0"))
            .unwrap()
            .unwrap();
        assert_eq!(fs::read_to_string(app_dir.join("marker")).unwrap(), "new");
        assert_eq!(fs::read_to_string(bkp.join("marker")).unwrap(), "old");
    }

    #[test]
    fn rolls_back_backup_if_second_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let missing_new = dir.path().join("does-not-exist");
        let backups = dir.path().join("backups");

        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("marker"), "old").unwrap();

        assert!(swap_in(&app_dir, &missing_new, &backups, Some("1.0.0")).is_err());
        assert_eq!(fs::read_to_string(app_dir.join("marker")).unwrap(), "old");
    }

    #[test]
    fn prunes_oldest_backups_beyond_keep() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        for name in ["1.0.0", "2.0.0", "3.0.0"] {
            let p = backups.join(name);
            fs::create_dir_all(&p).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        prune_backups(&backups, 2).unwrap();
        let remaining: Vec<String> = list_backups(&backups)
            .unwrap()
            .into_iter()
            .map(|b| b.version)
            .collect();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.contains(&"3.0.0".to_string()));
        assert!(remaining.contains(&"2.0.0".to_string()));
    }

    #[test]
    fn rollback_restores_selected_backup_and_preserves_current() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let backups = dir.path().join("backups");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("marker"), "2.0.0").unwrap();
        fs::create_dir_all(backups.join("1.0.0")).unwrap();
        fs::write(backups.join("1.0.0/marker"), "1.0.0").unwrap();

        let restored = rollback(&app_dir, &backups, Some("1.0.0"), Some("2.0.0")).unwrap();
        assert_eq!(restored.version, "1.0.0");
        assert_eq!(fs::read_to_string(app_dir.join("marker")).unwrap(), "1.0.0");
        assert_eq!(
            fs::read_to_string(backups.join("2.0.0/marker")).unwrap(),
            "2.0.0"
        );
    }

    #[test]
    fn restore_backup_recovers_missing_app_dir() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let bkp = dir.path().join("backups/1.0.0");
        fs::create_dir_all(&bkp).unwrap();
        fs::write(bkp.join("marker"), "ok").unwrap();

        restore_backup(&app_dir, &bkp).unwrap();
        assert_eq!(fs::read_to_string(app_dir.join("marker")).unwrap(), "ok");
    }

    #[cfg(unix)]
    #[test]
    fn list_backups_ignores_symlinks_to_directories() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        let real_backup = backups.join("1.0.0");
        let external = dir.path().join("external");
        fs::create_dir_all(&real_backup).unwrap();
        fs::create_dir_all(&external).unwrap();
        std::os::unix::fs::symlink(&external, backups.join("symlinked")).unwrap();

        let versions: Vec<String> = list_backups(&backups)
            .unwrap()
            .into_iter()
            .map(|b| b.version)
            .collect();
        assert_eq!(versions, vec!["1.0.0".to_string()]);
    }
}
