//! `.desktop` entry and icon.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::core::error::{AppError, Result};

const DESKTOP_FILENAME: &str = "antigravity.desktop";
const ICON_FILENAME: &str = "antigravity.png";

/// Sysctl exposed by Ubuntu/Debian kernels when `AppArmor` blocks unprivileged user namespaces.
pub const USERNS_SYSCTL_PATH: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

/// System `AppArmor` profile path allowing `userns` for the installed Antigravity executable.
pub const APPARMOR_PROFILE_PATH: &str = "/etc/apparmor.d/antigravity";

/// `(~/.local/share/applications, ~/.local/share/icons/hicolor/256x256/apps)` for `home`.
#[must_use]
pub fn default_dirs(home: &Path) -> (PathBuf, PathBuf) {
    let data_home = home.join(".local").join("share");
    (
        data_home.join("applications"),
        data_home
            .join("icons")
            .join("hicolor")
            .join("256x256")
            .join("apps"),
    )
}

/// Write `<apps_dir>/antigravity.desktop` (Exec=`exe`, Icon=absolute icon path if `icon_png` given)
/// and `<icon_dir>/antigravity.png`. Creates dirs. Idempotent.
///
/// When `no_sandbox` is `true`, `--no-sandbox` is appended to `Exec`.
pub fn write_entry(
    apps_dir: &Path,
    icon_dir: &Path,
    exe: &Path,
    icon_png: Option<&[u8]>,
    no_sandbox: bool,
) -> Result<()> {
    fs::create_dir_all(apps_dir).map_err(AppError::io("create dir", apps_dir))?;
    fs::create_dir_all(icon_dir).map_err(AppError::io("create dir", icon_dir))?;

    let icon_path = icon_dir.join(ICON_FILENAME);
    let icon_value = if let Some(bytes) = icon_png {
        fs::write(&icon_path, bytes).map_err(AppError::io("write", &icon_path))?;
        icon_path.display().to_string()
    } else if icon_path.is_file() {
        icon_path.display().to_string()
    } else {
        "antigravity".to_string()
    };

    let exec_value = format_exec(exe);
    let exec_args = if no_sandbox { "--no-sandbox %U" } else { "%U" };
    let contents = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Antigravity\n\
         Comment=Antigravity Desktop\n\
         Exec={exec_value} {exec_args}\n\
         Icon={icon_value}\n\
         Terminal=false\n\
         Categories=Development;IDE;\n\
         StartupWMClass=Antigravity\n"
    );

    let desktop_path = apps_dir.join(DESKTOP_FILENAME);
    fs::write(&desktop_path, contents).map_err(AppError::io("write", &desktop_path))?;
    Ok(())
}

/// Return `true` when Electron cannot use its sandbox under `AppArmor` userns restrictions
/// and neither a setuid-root `chrome-sandbox` nor a matching `AppArmor` profile is present.
#[must_use]
pub fn needs_sandbox_workaround(exe: &Path, userns_sysctl: &Path, apparmor_profile: &Path) -> bool {
    let restricted = fs::read_to_string(userns_sysctl).is_ok_and(|val| val.trim() == "1");
    if !restricted {
        return false;
    }

    let Some(app_dir) = exe.parent() else {
        return false;
    };
    let sandbox = app_dir.join("chrome-sandbox");
    let Ok(meta) = fs::metadata(&sandbox) else {
        return false;
    };
    let is_suid_root = meta.uid() == 0 && meta.permissions().mode() & 0o4000 != 0;
    if is_suid_root {
        return false;
    }

    // Match the escaped executable path so moving `--install-dir` re-triggers setup.
    let needle = format!("\"{}\"", escape_apparmor_path(exe));
    let profile_matches =
        fs::read_to_string(apparmor_profile).is_ok_and(|text| text.contains(&needle));
    !profile_matches
}

/// Render an unconfined `AppArmor` profile granting `userns` to `exe`.
#[must_use]
pub fn apparmor_profile_content(exe: &Path) -> String {
    let escaped = escape_apparmor_path(exe);
    format!(
        "abi <abi/4.0>,\n\
         include <tunables/global>\n\
         \n\
         profile antigravity \"{escaped}\" flags=(unconfined) {{\n\
         \x20 userns,\n\
         \n\
         \x20 include if exists <local/antigravity>\n\
         }}\n"
    )
}

/// Install and reload the `AppArmor` profile at `profile_path` using `sudo`.
pub fn install_apparmor_profile(exe: &Path, profile_path: &Path) -> Result<()> {
    let content = apparmor_profile_content(exe);
    let mut tee = Command::new("sudo")
        .arg("tee")
        .arg(profile_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|err| AppError::External {
            program: "sudo".to_string(),
            reason: format!("failed to run `sudo tee`: {err}"),
        })?;

    if let Some(mut stdin) = tee.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .map_err(|err| AppError::External {
                program: "sudo".to_string(),
                reason: format!("failed to write AppArmor profile: {err}"),
            })?;
    }

    let tee_status = tee.wait().map_err(|err| AppError::External {
        program: "sudo".to_string(),
        reason: format!("failed waiting for `sudo tee`: {err}"),
    })?;
    if !tee_status.success() {
        return Err(AppError::External {
            program: "sudo".to_string(),
            reason: format!(
                "`sudo tee {}` exited with {tee_status}",
                profile_path.display()
            ),
        });
    }

    let parse_status = Command::new("sudo")
        .arg("apparmor_parser")
        .arg("-r")
        .arg(profile_path)
        .status()
        .map_err(|err| AppError::External {
            program: "apparmor_parser".to_string(),
            reason: format!("failed to run `sudo apparmor_parser`: {err}"),
        })?;
    if !parse_status.success() {
        return Err(AppError::External {
            program: "apparmor_parser".to_string(),
            reason: format!(
                "`sudo apparmor_parser -r {}` exited with {parse_status}",
                profile_path.display()
            ),
        });
    }
    Ok(())
}

fn escape_apparmor_path(exe: &Path) -> String {
    exe.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

/// Delete both files; missing is fine.
pub fn remove_entry(apps_dir: &Path, icon_dir: &Path) -> Result<()> {
    for path in [
        apps_dir.join(DESKTOP_FILENAME),
        icon_dir.join(ICON_FILENAME),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(AppError::io("remove", &path)(err)),
        }
    }
    Ok(())
}

fn format_exec(exe: &Path) -> String {
    let raw = exe.display().to_string();
    if raw.contains(' ') {
        let escaped = raw.replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        raw
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn writes_desktop_entry_and_icon_then_removes_both() {
        let dir = tempfile::tempdir().unwrap();
        let (apps, icons) = default_dirs(dir.path());
        let exe = dir.path().join("Antigravity-x64/antigravity-app");
        let icon_bytes = b"\x89PNGfake";

        write_entry(&apps, &icons, &exe, Some(icon_bytes), false).unwrap();

        let desktop_path = apps.join(DESKTOP_FILENAME);
        let icon_path = icons.join(ICON_FILENAME);
        let text = fs::read_to_string(&desktop_path).unwrap();
        assert!(text.contains(&format!("Exec={} %U", exe.display())));
        assert!(!text.contains("--no-sandbox"));
        assert!(text.contains(&format!("Icon={}", icon_path.display())));
        assert_eq!(fs::read(&icon_path).unwrap(), icon_bytes);

        remove_entry(&apps, &icons).unwrap();
        assert!(!desktop_path.exists());
        assert!(!icon_path.exists());
        // Idempotent when already missing.
        remove_entry(&apps, &icons).unwrap();
    }

    #[test]
    fn writes_no_sandbox_flag_when_requested() {
        let dir = tempfile::tempdir().unwrap();
        let (apps, icons) = default_dirs(dir.path());
        let exe = dir.path().join("Antigravity-x64/antigravity-app");

        write_entry(&apps, &icons, &exe, None, true).unwrap();

        let text = fs::read_to_string(apps.join(DESKTOP_FILENAME)).unwrap();
        assert!(text.contains(&format!("Exec={} --no-sandbox %U", exe.display())));
    }

    #[test]
    fn renders_apparmor_profile_with_escaped_path() {
        let exe = Path::new("/opt/My \"App\"/antigravity-app");
        let profile = apparmor_profile_content(exe);
        assert!(profile.contains("abi <abi/4.0>,"));
        assert!(profile.contains(
            r#"profile antigravity "/opt/My \"App\"/antigravity-app" flags=(unconfined)"#
        ));
        assert!(profile.contains("userns,"));
    }

    #[rstest]
    #[case(None, true, None, false)]
    #[case(Some("0\n"), true, None, false)]
    #[case(Some("1\n"), false, None, false)]
    #[case(Some("1\n"), true, None, true)]
    #[case(Some("1\n"), true, Some("stale"), true)]
    #[case(Some("1\n"), true, Some("match"), false)]
    fn detects_when_sandbox_workaround_is_needed(
        #[case] sysctl: Option<&str>,
        #[case] has_sandbox: bool,
        #[case] profile_state: Option<&str>,
        #[case] expected: bool,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        fs::create_dir_all(&app_dir).unwrap();
        let exe = app_dir.join("antigravity-app");
        fs::write(&exe, b"bin").unwrap();

        if has_sandbox {
            fs::write(app_dir.join("chrome-sandbox"), b"sb").unwrap();
        }

        let sysctl_path = dir.path().join("userns");
        if let Some(val) = sysctl {
            fs::write(&sysctl_path, val).unwrap();
        }

        let profile_path = dir.path().join("antigravity.profile");
        match profile_state {
            Some("stale") => {
                fs::write(
                    &profile_path,
                    apparmor_profile_content(Path::new("/other/path/antigravity-app")),
                )
                .unwrap();
            }
            Some("match") => {
                fs::write(&profile_path, apparmor_profile_content(&exe)).unwrap();
            }
            _ => {}
        }

        assert_eq!(
            needs_sandbox_workaround(&exe, &sysctl_path, &profile_path),
            expected
        );
    }
}
