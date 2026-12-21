//! Layered configuration: flags > env > --env-file > XDG .env > ./.env > defaults.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use url::Url;

use crate::core::domain::Arch;
use crate::core::error::{AppError, Result};

const DEFAULT_INSTALL_DIR: &str = "~/.local/share/antigravity-desktop";
const DEFAULT_DOWNLOAD_PAGE: &str = "https://antigravity.google/download/";
const DEFAULT_GITHUB_REPO: &str = "ChiefC0de/antigravity-updater";
const DEFAULT_BACKUP_COUNT: usize = 2;
const DEFAULT_STOP_TIMEOUT_SECS: u64 = 15;

const KEY_INSTALL_DIR: &str = "MAKE_AGY_INSTALL_DIR";
const KEY_DOWNLOAD_PAGE: &str = "MAKE_AGY_DOWNLOAD_PAGE";
const KEY_BACKUP_COUNT: &str = "MAKE_AGY_BACKUP_COUNT";
const KEY_SHA256: &str = "MAKE_AGY_SHA256";
const KEY_AUTO_LAUNCH: &str = "MAKE_AGY_AUTO_LAUNCH";
const KEY_STOP_TIMEOUT_SECS: &str = "MAKE_AGY_STOP_TIMEOUT_SECS";
const KEY_KEEP_TARBALL: &str = "MAKE_AGY_KEEP_TARBALL";
const KEY_GITHUB_REPO: &str = "MAKE_AGY_GITHUB_REPO";
const KEY_AUTO_SELF_UPDATE: &str = "MAKE_AGY_AUTO_SELF_UPDATE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub install_dir: PathBuf,
    pub download_page: Url,
    pub backup_count: usize,
    pub sha256: Option<String>,
    pub auto_launch: bool,
    pub stop_timeout: Duration,
    pub keep_tarball: bool,
    pub github_repo: String,
    pub auto_self_update: bool,
}

impl Config {
    /// Load from process env plus `.env` files. `env_file` is the `--env-file` flag.
    /// Real env vars are never overridden by files.
    pub fn load(env_file: Option<&Path>) -> Result<Self> {
        let mut layers: Vec<HashMap<String, String>> = Vec::new();

        if let Some(path) = env_file {
            layers.push(read_env_file(path, true)?);
        }
        if let Some(xdg_dir) = dirs::config_dir() {
            let xdg_env = xdg_dir.join("make-agy").join(".env");
            if xdg_env.is_file() {
                layers.push(read_env_file(&xdg_env, false)?);
            }
        }
        let local_env = Path::new(".env");
        if local_env.is_file() {
            layers.push(read_env_file(local_env, false)?);
        }

        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));

        Self::from_lookup(
            |key| {
                if let Ok(val) = std::env::var(key) {
                    return Some(val);
                }
                for layer in &layers {
                    if let Some(val) = layer.get(key) {
                        return Some(val.clone());
                    }
                }
                None
            },
            &home,
        )
    }

    /// Build from a key lookup (`MAKE_AGY_*` names, e.g. `MAKE_AGY_BACKUP_COUNT`). Pure; used by tests.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>, home: &Path) -> Result<Self> {
        let install_dir = match lookup(KEY_INSTALL_DIR) {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(config_err(KEY_INSTALL_DIR, "must not be empty"));
                }
                expand_tilde(trimmed, home)
            }
            None => expand_tilde(DEFAULT_INSTALL_DIR, home),
        };

        let download_page_raw =
            lookup(KEY_DOWNLOAD_PAGE).unwrap_or_else(|| DEFAULT_DOWNLOAD_PAGE.to_string());
        let download_page = Url::parse(download_page_raw.trim()).map_err(|err| {
            config_err(
                KEY_DOWNLOAD_PAGE,
                &format!("invalid URL `{download_page_raw}`: {err}"),
            )
        })?;
        if !matches!(download_page.scheme(), "http" | "https") {
            return Err(config_err(
                KEY_DOWNLOAD_PAGE,
                &format!(
                    "unsupported scheme `{}` (expected http or https)",
                    download_page.scheme()
                ),
            ));
        }

        let backup_count = match lookup(KEY_BACKUP_COUNT) {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    DEFAULT_BACKUP_COUNT
                } else {
                    trimmed.parse::<usize>().map_err(|_| {
                        config_err(
                            KEY_BACKUP_COUNT,
                            &format!("expected non-negative integer, got `{trimmed}`"),
                        )
                    })?
                }
            }
            None => DEFAULT_BACKUP_COUNT,
        };

        let sha256 = match lookup(KEY_SHA256) {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    let is_valid =
                        trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
                    if !is_valid {
                        return Err(config_err(
                            KEY_SHA256,
                            &format!("expected 64-character hex SHA-256, got `{trimmed}`"),
                        ));
                    }
                    Some(trimmed.to_ascii_lowercase())
                }
            }
            None => None,
        };

        let auto_launch = parse_bool_opt(lookup(KEY_AUTO_LAUNCH), KEY_AUTO_LAUNCH, false)?;
        let keep_tarball = parse_bool_opt(lookup(KEY_KEEP_TARBALL), KEY_KEEP_TARBALL, false)?;
        let auto_self_update =
            parse_bool_opt(lookup(KEY_AUTO_SELF_UPDATE), KEY_AUTO_SELF_UPDATE, true)?;

        let github_repo = parse_github_repo(lookup(KEY_GITHUB_REPO))?;

        let stop_timeout_secs = match lookup(KEY_STOP_TIMEOUT_SECS) {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    DEFAULT_STOP_TIMEOUT_SECS
                } else {
                    trimmed.parse::<u64>().map_err(|_| {
                        config_err(
                            KEY_STOP_TIMEOUT_SECS,
                            &format!("expected non-negative integer seconds, got `{trimmed}`"),
                        )
                    })?
                }
            }
            None => DEFAULT_STOP_TIMEOUT_SECS,
        };

        Ok(Self {
            install_dir,
            download_page,
            backup_count,
            sha256,
            auto_launch,
            stop_timeout: Duration::from_secs(stop_timeout_secs),
            keep_tarball,
            github_repo,
            auto_self_update,
        })
    }

    /// `<install_dir>/<Arch::dir_name>`
    #[must_use]
    pub fn app_dir(&self, arch: Arch) -> PathBuf {
        self.install_dir.join(arch.dir_name())
    }

    /// `<install_dir>/.make-agy` (holds state.json, staging, backups).
    #[must_use]
    pub fn state_dir(&self) -> PathBuf {
        self.install_dir.join(".make-agy")
    }

    #[must_use]
    pub fn backups_dir(&self) -> PathBuf {
        self.state_dir().join("backups")
    }

    #[must_use]
    pub fn staging_dir(&self) -> PathBuf {
        self.state_dir().join("staging")
    }
}

fn config_err(key: &str, reason: &str) -> AppError {
    AppError::Config {
        key: key.to_string(),
        reason: reason.to_string(),
    }
}

fn expand_tilde(raw: &str, home: &Path) -> PathBuf {
    if raw == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn parse_bool_opt(raw: Option<String>, key: &str, default: bool) -> Result<bool> {
    let Some(val) = raw else {
        return Ok(default);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(config_err(
            key,
            &format!("expected boolean (true/false), got `{trimmed}`"),
        )),
    }
}

fn parse_github_repo(raw: Option<String>) -> Result<String> {
    let Some(val) = raw else {
        return Ok(DEFAULT_GITHUB_REPO.to_string());
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_GITHUB_REPO.to_string());
    }
    let is_valid = matches!(
        trimmed.split_once('/'),
        Some((owner, repo))
            if !owner.is_empty()
                && !repo.is_empty()
                && !repo.contains('/')
                && owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
                && repo
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    );
    if !is_valid {
        return Err(config_err(
            KEY_GITHUB_REPO,
            &format!("expected `owner/repo`, got `{trimmed}`"),
        ));
    }
    Ok(trimmed.to_string())
}

fn read_env_file(path: &Path, required: bool) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    let iter = match dotenvy::from_path_iter(path) {
        Ok(it) => it,
        Err(dotenvy::Error::Io(err)) if !required && err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(map);
        }
        Err(err) => {
            return Err(AppError::Config {
                key: "env-file".to_string(),
                reason: format!("failed to read {}: {err}", path.display()),
            });
        }
    };
    for item in iter {
        let (k, v) = item.map_err(|err| AppError::Config {
            key: "env-file".to_string(),
            reason: format!("failed to parse {}: {err}", path.display()),
        })?;
        map.insert(k, v);
    }
    Ok(map)
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn uses_defaults_when_lookup_is_empty() {
        let home = Path::new("/home/tester");
        let cfg = Config::from_lookup(|_| None, home).unwrap();
        assert_eq!(
            cfg.install_dir,
            PathBuf::from("/home/tester/.local/share/antigravity-desktop")
        );
        assert_eq!(cfg.download_page.as_str(), DEFAULT_DOWNLOAD_PAGE);
        assert_eq!(cfg.backup_count, 2);
        assert!(cfg.sha256.is_none());
        assert!(!cfg.auto_launch);
        assert_eq!(cfg.stop_timeout, Duration::from_secs(15));
        assert!(!cfg.keep_tarball);
        assert_eq!(cfg.github_repo, DEFAULT_GITHUB_REPO);
        assert!(cfg.auto_self_update);
    }

    #[test]
    fn rejects_invalid_github_repo() {
        for bad in ["just-a-repo", "a/b/c", "/repo", "owner/", "bad repo/name"] {
            let err = Config::from_lookup(
                |key| (key == KEY_GITHUB_REPO).then(|| bad.to_string()),
                Path::new("/home/tester"),
            )
            .unwrap_err();
            assert!(
                err.to_string().contains(KEY_GITHUB_REPO),
                "expected error for `{bad}`"
            );
        }
    }

    #[test]
    fn accepts_valid_github_repo_and_self_update_flag() {
        let cfg = Config::from_lookup(
            |key| match key {
                KEY_GITHUB_REPO => Some("org/custom-repo".to_string()),
                KEY_AUTO_SELF_UPDATE => Some("false".to_string()),
                _ => None,
            },
            Path::new("/home/tester"),
        )
        .unwrap();
        assert_eq!(cfg.github_repo, "org/custom-repo");
        assert!(!cfg.auto_self_update);
    }

    #[rstest]
    #[case("~", "/home/alice", "/home/alice")]
    #[case("~/opt/agy", "/home/alice", "/home/alice/opt/agy")]
    #[case("/var/opt/agy", "/home/alice", "/var/opt/agy")]
    fn expands_tilde_in_install_dir(#[case] raw: &str, #[case] home: &str, #[case] expected: &str) {
        let cfg = Config::from_lookup(
            |key| (key == KEY_INSTALL_DIR).then(|| raw.to_string()),
            Path::new(home),
        )
        .unwrap();
        assert_eq!(cfg.install_dir, PathBuf::from(expected));
    }

    #[test]
    fn rejects_invalid_backup_count() {
        let err = Config::from_lookup(
            |key| (key == KEY_BACKUP_COUNT).then(|| "abc".to_string()),
            Path::new("/home/tester"),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains(KEY_BACKUP_COUNT));
        assert!(msg.contains("abc"));
    }

    #[rstest]
    #[case("true", true)]
    #[case("YES", true)]
    #[case("1", true)]
    #[case("false", false)]
    #[case("no", false)]
    #[case("0", false)]
    fn parses_boolean_values(#[case] raw: &str, #[case] expected: bool) {
        let cfg = Config::from_lookup(
            |key| (key == KEY_AUTO_LAUNCH).then(|| raw.to_string()),
            Path::new("/home/tester"),
        )
        .unwrap();
        assert_eq!(cfg.auto_launch, expected);
    }

    #[test]
    fn rejects_invalid_sha256_length() {
        let err = Config::from_lookup(
            |key| (key == KEY_SHA256).then(|| "deadbeef".to_string()),
            Path::new("/home/tester"),
        )
        .unwrap_err();
        assert!(err.to_string().contains(KEY_SHA256));
    }

    #[test]
    fn normalizes_valid_sha256_to_lowercase() {
        let upper = "A".repeat(64);
        let cfg = Config::from_lookup(
            |key| (key == KEY_SHA256).then(|| upper.clone()),
            Path::new("/home/tester"),
        )
        .unwrap();
        assert_eq!(cfg.sha256, Some("a".repeat(64)));
    }

    #[test]
    fn derives_paths_from_install_dir() {
        let cfg = Config::from_lookup(
            |key| (key == KEY_INSTALL_DIR).then(|| "/tmp/agy".to_string()),
            Path::new("/home/tester"),
        )
        .unwrap();
        assert_eq!(
            cfg.app_dir(Arch::X64),
            PathBuf::from("/tmp/agy/Antigravity-x64")
        );
        assert_eq!(cfg.state_dir(), PathBuf::from("/tmp/agy/.make-agy"));
        assert_eq!(
            cfg.backups_dir(),
            PathBuf::from("/tmp/agy/.make-agy/backups")
        );
        assert_eq!(
            cfg.staging_dir(),
            PathBuf::from("/tmp/agy/.make-agy/staging")
        );
    }
}
