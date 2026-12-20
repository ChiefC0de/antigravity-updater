//! The `agy` CLI and other harnesses.
//! `program` is `"agy"` in production, a fake script path in tests.

use std::path::Path;
use std::process::Command;

use crate::core::error::{AppError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harness {
    Claude,
    Gemini,
    Codex,
    Cursor,
    Opencode,
}

impl Harness {
    /// `agy plugin import <source>` argument, if supported (claude, gemini).
    #[must_use]
    pub const fn import_source(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude"),
            Self::Gemini => Some("gemini"),
            _ => None,
        }
    }

    /// Human-readable harness name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Gemini => "Gemini CLI",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Opencode => "OpenCode",
        }
    }
}

/// `Ok(None)` if `program` is not found.
pub fn version(program: &str) -> Result<Option<String>> {
    let output = match Command::new(program).arg("--version").output() {
        Ok(out) => out,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(AppError::External {
                program: program.to_string(),
                reason: err.to_string(),
            });
        }
    };
    if !output.status.success() {
        return Err(AppError::External {
            program: program.to_string(),
            reason: format_failure(output.status, &output.stdout, &output.stderr),
        });
    }
    Ok(Some(combine_output(&output.stdout, &output.stderr)))
}

/// Run `<program> update`, returning combined output.
pub fn update(program: &str) -> Result<String> {
    run_command(program, &["update"])
}

/// Harness config dirs present under `home` (`.claude`, `.gemini`, `.codex`, `.cursor`, `.config/opencode`).
#[must_use]
pub fn detect_harnesses(home: &Path) -> Vec<Harness> {
    let candidates = [
        (Harness::Claude, home.join(".claude")),
        (Harness::Gemini, home.join(".gemini")),
        (Harness::Codex, home.join(".codex")),
        (Harness::Cursor, home.join(".cursor")),
        (Harness::Opencode, home.join(".config").join("opencode")),
    ];
    candidates
        .into_iter()
        .filter_map(|(harness, path)| path.is_dir().then_some(harness))
        .collect()
}

/// Run `<program> plugin import <source>`, returning output.
pub fn import_plugins(program: &str, source: &str) -> Result<String> {
    run_command(program, &["plugin", "import", source])
}

/// Run `<program> plugin list`, returning output.
pub fn list_plugins(program: &str) -> Result<String> {
    run_command(program, &["plugin", "list"])
}

fn run_command(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program).args(args).output().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::External {
                program: program.to_string(),
                reason: "not found on PATH".to_string(),
            }
        } else {
            AppError::External {
                program: program.to_string(),
                reason: err.to_string(),
            }
        }
    })?;
    if !output.status.success() {
        return Err(AppError::External {
            program: program.to_string(),
            reason: format_failure(output.status, &output.stdout, &output.stderr),
        });
    }
    Ok(combine_output(&output.stdout, &output.stderr))
}

fn combine_output(stdout: &[u8], stderr: &[u8]) -> String {
    let out = String::from_utf8_lossy(stdout);
    let err = String::from_utf8_lossy(stderr);
    let out = out.trim();
    let err = err.trim();
    match (out.is_empty(), err.is_empty()) {
        (true, true) => String::new(),
        (false, true) => out.to_string(),
        (true, false) => err.to_string(),
        (false, false) => format!("{out}\n{err}"),
    }
}

fn format_failure(status: std::process::ExitStatus, stdout: &[u8], stderr: &[u8]) -> String {
    let combined = combine_output(stdout, stderr);
    if combined.is_empty() {
        format!("exited with {status}")
    } else {
        format!("exited with {status}: {combined}")
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn write_fake_agy(dir: &Path) -> String {
        let script = dir.join("fake-agy");
        let content = r#"#!/bin/sh
case "$1" in
  --version) echo "agy 1.2.3" ;;
  update) echo "updated to 1.2.4" ;;
  plugin)
    if [ "$2" = "import" ]; then
      echo "imported $3"
    elif [ "$2" = "list" ]; then
      echo "plugin-a"
    fi
    ;;
  *) exit 1 ;;
esac
"#;
        fs::write(&script, content).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();
        script.display().to_string()
    }

    #[test]
    fn detects_harnesses_present_in_home() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".claude")).unwrap();
        fs::create_dir_all(dir.path().join(".config/opencode")).unwrap();
        assert_eq!(
            detect_harnesses(dir.path()),
            vec![Harness::Claude, Harness::Opencode]
        );
    }

    #[test]
    fn returns_none_when_program_missing() {
        assert_eq!(version("definitely-missing-agy-binary-xyz").unwrap(), None);
    }

    #[test]
    fn runs_version_update_and_plugin_commands() {
        let dir = tempfile::tempdir().unwrap();
        let fake = write_fake_agy(dir.path());
        assert_eq!(version(&fake).unwrap(), Some("agy 1.2.3".to_string()));
        assert_eq!(update(&fake).unwrap(), "updated to 1.2.4");
        assert_eq!(import_plugins(&fake, "claude").unwrap(), "imported claude");
        assert_eq!(list_plugins(&fake).unwrap(), "plugin-a");
    }
}
