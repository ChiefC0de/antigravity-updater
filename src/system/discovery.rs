//! Discovery of existing Antigravity Desktop installations and `.env` / `~/.bashrc` guidance.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::domain::Arch;
use crate::install::archive;
use crate::system::desktop;

const DEFAULT_EXTRA_ROOTS: &[&str] = &["/opt", "/usr/local/share"];
const BASHRC_PATH_EXPORT: &str = r#"export PATH="$HOME/.local/bin:$PATH""#;

/// An existing `<arch.dir_name()>` installation discovered on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscoveredInstall {
    /// Directory containing the executable (e.g. `~/AI-Workspace/Antigravity/Antigravity-x64`).
    pub app_dir: PathBuf,
    /// Parent directory suitable for `MAKE_AGY_INSTALL_DIR`.
    pub install_dir: PathBuf,
    /// Detected version, if available.
    pub version: Option<String>,
    /// True when this installation is already inside the configured `MAKE_AGY_INSTALL_DIR`.
    pub is_configured: bool,
    /// Where the path was found (e.g. `configured`, `desktop-entry`, `scan`).
    pub source: String,
}

/// Actionable configuration recommendations for `.env` and `~/.bashrc`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ConfigAdvice {
    /// Lines explaining what to add or replace in `.env`.
    pub env_notes: Vec<String>,
    /// Lines explaining what to add or replace in `~/.bashrc`.
    pub bashrc_notes: Vec<String>,
}

impl ConfigAdvice {
    /// True when there are no recommendations to display.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.env_notes.is_empty() && self.bashrc_notes.is_empty()
    }
}

/// Scan default host locations for existing `<arch.dir_name()>` installations.
#[must_use]
pub fn scan_default(
    home: &Path,
    arch: Arch,
    configured_install_dir: &Path,
    main_log: &Path,
) -> Vec<DiscoveredInstall> {
    let extra_roots: Vec<PathBuf> = DEFAULT_EXTRA_ROOTS.iter().map(PathBuf::from).collect();
    scan_installs(home, arch, configured_install_dir, &extra_roots, main_log)
}

/// Scan `configured_install_dir`, the desktop entry target, common `home` directories,
/// and `extra_roots` for valid `<arch.dir_name()>` installations.
#[must_use]
pub fn scan_installs(
    home: &Path,
    arch: Arch,
    configured_install_dir: &Path,
    extra_roots: &[PathBuf],
    main_log: &Path,
) -> Vec<DiscoveredInstall> {
    let dir_name = arch.dir_name();
    let configured_app = configured_install_dir.join(dir_name);
    let configured_canon = fs::canonicalize(&configured_app).ok();

    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    candidates.push((configured_app.clone(), "configured"));

    let (apps_dir, _) = desktop::default_dirs(home);
    let desktop_file = apps_dir.join("antigravity.desktop");
    if let Some(desktop_app) = parse_desktop_exec_dir(&desktop_file, dir_name) {
        candidates.push((desktop_app, "desktop-entry"));
    }

    let common_roots = [
        home.join("AI-Workspace").join("Antigravity"),
        home.join("AI-Workspace"),
        home.join("Applications"),
        home.join("Downloads"),
        home.join(".local").join("share"),
        home.join(".local").join("opt"),
        home.join("opt"),
    ];
    for root in common_roots
        .iter()
        .map(PathBuf::as_path)
        .chain(extra_roots.iter().map(PathBuf::as_path))
    {
        candidates.push((root.join(dir_name), "scan"));
    }

    // Also check one level beneath `home` for custom workspace folders (e.g. `~/tools/Antigravity-x64`).
    if let Ok(entries) = fs::read_dir(home) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let candidate = path.join(dir_name);
                if candidate.is_dir() {
                    candidates.push((candidate, "scan"));
                }
            }
        }
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut found = Vec::new();

    for (app_dir, source) in candidates {
        if !app_dir.is_dir() || archive::find_executable(&app_dir).is_none() {
            continue;
        }
        let dedup_key = fs::canonicalize(&app_dir).unwrap_or_else(|_| app_dir.clone());
        if !seen.insert(dedup_key.clone()) {
            continue;
        }
        let Some(install_dir) = app_dir.parent().map(Path::to_path_buf) else {
            continue;
        };
        let is_configured = match &configured_canon {
            Some(canon) => &dedup_key == canon,
            None => app_dir == configured_app,
        };
        let version = archive::detect_installed_version(&app_dir, &install_dir, main_log);
        found.push(DiscoveredInstall {
            app_dir,
            install_dir,
            version,
            is_configured,
            source: source.to_string(),
        });
    }

    found
}

/// Build `.env` and `~/.bashrc` remediation notes from discovered installs and shell state.
#[must_use]
pub fn build_advice(
    installs: &[DiscoveredInstall],
    configured_install_dir: &Path,
    home: &Path,
    path_env: Option<&str>,
    bashrc_text: Option<&str>,
) -> ConfigAdvice {
    let mut env_notes = Vec::new();
    let mut bashrc_notes = Vec::new();

    let configured_exists = installs.iter().any(|i| i.is_configured);
    let external: Vec<&DiscoveredInstall> = installs.iter().filter(|i| !i.is_configured).collect();

    if !configured_exists && external.len() == 1 {
        let target = &external[0];
        env_notes.push(format!(
            "Found existing installation at {} ({}). To manage it in place instead of creating a duplicate, add or replace in .env: MAKE_AGY_INSTALL_DIR={}",
            target.app_dir.display(),
            target.version.as_deref().unwrap_or("unknown version"),
            target.install_dir.display()
        ));
    } else if !external.is_empty() {
        let list = installs
            .iter()
            .map(|i| {
                format!(
                    "{} ({}{})",
                    i.app_dir.display(),
                    i.version.as_deref().unwrap_or("unknown"),
                    if i.is_configured { ", configured" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let recommended = external[0].install_dir.display();
        env_notes.push(format!(
            "Multiple installations detected: {list}. Choose one in .env (replace or add): MAKE_AGY_INSTALL_DIR={recommended} and remove unused copies."
        ));
    }

    let local_bin = home.join(".local").join("bin");
    let local_bin_str = local_bin.to_string_lossy();
    let in_path = path_env.is_some_and(|raw| {
        raw.split(':')
            .any(|seg| seg == local_bin_str.as_ref() || seg == "$HOME/.local/bin")
    });
    let bashrc_has_local_bin =
        bashrc_text.is_some_and(|text| text.contains(".local/bin") && text.contains("PATH"));

    if !in_path && !bashrc_has_local_bin {
        bashrc_notes.push(format!(
            "~/.local/bin is not in PATH. Add to ~/.bashrc: {BASHRC_PATH_EXPORT} (then run `source ~/.bashrc`)."
        ));
    }

    if let Some(text) = bashrc_text
        && let Some(line) = find_bashrc_install_dir_export(text)
    {
        let expected_value = configured_install_dir.to_string_lossy();
        let matches_configured = line.contains(expected_value.as_ref());
        let preferred = if !configured_exists && external.len() == 1 {
            external[0].install_dir.display().to_string()
        } else {
            expected_value.to_string()
        };
        if !matches_configured {
            bashrc_notes.push(format!(
                "~/.bashrc contains `{line}` which overrides .env. Replace it with `export MAKE_AGY_INSTALL_DIR=\"{preferred}\"` or delete that line to manage it via .env."
            ));
        }
    }

    ConfigAdvice {
        env_notes,
        bashrc_notes,
    }
}

/// Extract the application directory from a `.desktop` file's `Exec=` line if it matches `dir_name`.
fn parse_desktop_exec_dir(desktop_file: &Path, dir_name: &str) -> Option<PathBuf> {
    let text = fs::read_to_string(desktop_file).ok()?;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("Exec=") else {
            continue;
        };
        let exe_str = extract_first_token(rest.trim())?;
        let exe_path = Path::new(exe_str);
        let app_dir = exe_path.parent()?;
        if app_dir.file_name().and_then(|n| n.to_str()) == Some(dir_name) {
            return Some(app_dir.to_path_buf());
        }
    }
    None
}

fn extract_first_token(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        return Some(&after_quote[..end]);
    }
    trimmed.split_whitespace().next()
}

fn find_bashrc_install_dir_export(bashrc: &str) -> Option<&str> {
    bashrc
        .lines()
        .map(str::trim)
        .find(|line| !line.starts_with('#') && line.contains("MAKE_AGY_INSTALL_DIR="))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn make_fake_install(parent: &Path, dir_name: &str) -> PathBuf {
        let app_dir = parent.join(dir_name);
        fs::create_dir_all(&app_dir).unwrap();
        let exe = app_dir.join("antigravity");
        fs::write(&exe, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        app_dir
    }

    #[test]
    fn scans_external_and_desktop_entry_installations() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let configured_dir = home.join(".local/share/antigravity-desktop");
        let existing_parent = home.join("AI-Workspace/Antigravity");
        let existing_app = make_fake_install(&existing_parent, Arch::X64.dir_name());
        fs::write(existing_parent.join(".installed-version"), "2.1.0\n").unwrap();

        let (apps_dir, _) = desktop::default_dirs(home);
        fs::create_dir_all(&apps_dir).unwrap();
        fs::write(
            apps_dir.join("antigravity.desktop"),
            format!(
                "Exec=\"{}\" --no-sandbox %U\n",
                existing_app.join("antigravity").display()
            ),
        )
        .unwrap();

        let log = home.join("missing.log");
        let found = scan_installs(home, Arch::X64, &configured_dir, &[], &log);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].app_dir, existing_app);
        assert_eq!(found[0].install_dir, existing_parent);
        assert_eq!(found[0].version.as_deref(), Some("2.1.0"));
        assert!(!found[0].is_configured);
    }

    #[test]
    fn advises_env_and_bashrc_updates_for_external_install() {
        let home = Path::new("/home/tester");
        let configured = Path::new("/home/tester/.local/share/antigravity-desktop");
        let installs = vec![DiscoveredInstall {
            app_dir: PathBuf::from("/home/tester/AI-Workspace/Antigravity/Antigravity-x64"),
            install_dir: PathBuf::from("/home/tester/AI-Workspace/Antigravity"),
            version: Some("2.1.0".to_string()),
            is_configured: false,
            source: "scan".to_string(),
        }];
        let bashrc = "export MAKE_AGY_INSTALL_DIR=\"/old/path\"\n";
        let advice = build_advice(
            &installs,
            configured,
            home,
            Some("/usr/bin:/bin"),
            Some(bashrc),
        );

        assert_eq!(advice.env_notes.len(), 1);
        assert!(
            advice.env_notes[0]
                .contains("MAKE_AGY_INSTALL_DIR=/home/tester/AI-Workspace/Antigravity")
        );
        assert_eq!(advice.bashrc_notes.len(), 2);
        assert!(advice.bashrc_notes[0].contains(BASHRC_PATH_EXPORT));
        assert!(advice.bashrc_notes[1].contains("export MAKE_AGY_INSTALL_DIR="));
    }

    #[test]
    fn reports_no_advice_when_configured_and_path_ok() {
        let home = Path::new("/home/tester");
        let configured = Path::new("/home/tester/.local/share/antigravity-desktop");
        let installs = vec![DiscoveredInstall {
            app_dir: configured.join("Antigravity-x64"),
            install_dir: configured.to_path_buf(),
            version: Some("2.2.0".to_string()),
            is_configured: true,
            source: "configured".to_string(),
        }];
        let advice = build_advice(
            &installs,
            configured,
            home,
            Some("/home/tester/.local/bin:/usr/bin"),
            Some("# clean\n"),
        );
        assert!(advice.is_empty());
    }

    #[test]
    fn warns_on_multiple_installations() {
        let home = Path::new("/home/tester");
        let configured = Path::new("/home/tester/.local/share/antigravity-desktop");
        let installs = vec![
            DiscoveredInstall {
                app_dir: configured.join("Antigravity-x64"),
                install_dir: configured.to_path_buf(),
                version: Some("2.2.0".to_string()),
                is_configured: true,
                source: "configured".to_string(),
            },
            DiscoveredInstall {
                app_dir: PathBuf::from("/opt/Antigravity-x64"),
                install_dir: PathBuf::from("/opt"),
                version: Some("2.0.0".to_string()),
                is_configured: false,
                source: "scan".to_string(),
            },
        ];
        let advice = build_advice(
            &installs,
            configured,
            home,
            Some("/home/tester/.local/bin:/usr/bin"),
            None,
        );
        assert_eq!(advice.env_notes.len(), 1);
        assert!(advice.env_notes[0].contains("Multiple installations detected"));
    }
}
