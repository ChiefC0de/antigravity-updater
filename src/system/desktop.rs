//! `.desktop` entry and icon.

use std::fs;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, Result};

const DESKTOP_FILENAME: &str = "antigravity.desktop";
const ICON_FILENAME: &str = "antigravity.png";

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
pub fn write_entry(
    apps_dir: &Path,
    icon_dir: &Path,
    exe: &Path,
    icon_png: Option<&[u8]>,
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
    let contents = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Antigravity\n\
         Comment=Antigravity Desktop\n\
         Exec={exec_value} %U\n\
         Icon={icon_value}\n\
         Terminal=false\n\
         Categories=Development;IDE;\n\
         StartupWMClass=Antigravity\n"
    );

    let desktop_path = apps_dir.join(DESKTOP_FILENAME);
    fs::write(&desktop_path, contents).map_err(AppError::io("write", &desktop_path))?;
    Ok(())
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

    #[test]
    fn writes_desktop_entry_and_icon_then_removes_both() {
        let dir = tempfile::tempdir().unwrap();
        let (apps, icons) = default_dirs(dir.path());
        let exe = dir.path().join("Antigravity-x64/antigravity-app");
        let icon_bytes = b"\x89PNGfake";

        write_entry(&apps, &icons, &exe, Some(icon_bytes)).unwrap();

        let desktop_path = apps.join(DESKTOP_FILENAME);
        let icon_path = icons.join(ICON_FILENAME);
        let text = fs::read_to_string(&desktop_path).unwrap();
        assert!(text.contains(&format!("Exec={} %U", exe.display())));
        assert!(text.contains(&format!("Icon={}", icon_path.display())));
        assert_eq!(fs::read(&icon_path).unwrap(), icon_bytes);

        remove_entry(&apps, &icons).unwrap();
        assert!(!desktop_path.exists());
        assert!(!icon_path.exists());
        // Idempotent when already missing.
        remove_entry(&apps, &icons).unwrap();
    }
}
