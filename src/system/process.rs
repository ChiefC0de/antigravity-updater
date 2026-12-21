//! Find, stop and launch the Antigravity process.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::signal::{self, Signal};
use nix::unistd::Pid;

use crate::core::error::{AppError, Result};

/// Pids (excluding our own) whose `/proc/<pid>/exe` resolves under `app_dir`.
/// `proc_root` is `/proc` in production, a fake tree in tests.
#[must_use]
pub fn find_running(proc_root: &Path, app_dir: &Path) -> Vec<u32> {
    let self_pid = std::process::id();
    let app_canon = fs::canonicalize(app_dir).unwrap_or_else(|_| app_dir.to_path_buf());

    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };

    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };
        if pid == self_pid {
            continue;
        }
        let exe_link = entry.path().join("exe");
        let Ok(target) = fs::read_link(&exe_link) else {
            continue;
        };
        let cleaned = strip_deleted_suffix(&target);
        if cleaned.starts_with(&app_canon) || cleaned.starts_with(app_dir) {
            pids.push(pid);
        }
    }

    pids.sort_unstable();
    pids
}

fn strip_deleted_suffix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    s.strip_suffix(" (deleted)")
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// SIGTERM all, poll until gone or `timeout`, then SIGKILL survivors.
pub fn stop(pids: &[u32], timeout: Duration) -> Result<()> {
    if pids.is_empty() {
        return Ok(());
    }

    for &pid in pids {
        send_signal(pid, Signal::SIGTERM)?;
    }

    let deadline = Instant::now() + timeout;
    loop {
        let alive: Vec<u32> = pids.iter().copied().filter(|&pid| is_alive(pid)).collect();
        if alive.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            for pid in alive {
                send_signal(pid, Signal::SIGKILL)?;
            }
            thread::sleep(Duration::from_millis(200));
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn send_signal(pid: u32, sig: Signal) -> Result<()> {
    let raw = i32::try_from(pid).map_err(|_| AppError::External {
        program: "kill".to_string(),
        reason: format!("pid {pid} out of range"),
    })?;
    match signal::kill(Pid::from_raw(raw), sig) {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(err) => Err(AppError::External {
            program: "kill".to_string(),
            reason: format!("failed to send {sig} to pid {pid}: {err}"),
        }),
    }
}

fn is_alive(pid: u32) -> bool {
    let Ok(raw) = i32::try_from(pid) else {
        return false;
    };
    !matches!(signal::kill(Pid::from_raw(raw), None), Err(Errno::ESRCH))
}

/// Spawn `exe` detached (new session, null stdio) so it outlives us.
///
/// When `no_sandbox` is `true`, `--no-sandbox` is passed to work around `AppArmor` userns limits.
pub fn launch_detached(exe: &Path, no_sandbox: bool) -> Result<()> {
    // Use `setsid` to create a new session without unsafe `pre_exec`.
    let mut setsid = Command::new("setsid");
    setsid.arg(exe);
    if no_sandbox {
        setsid.arg("--no-sandbox");
    }
    let setsid_result = setsid
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    match setsid_result {
        Ok(_child) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let mut cmd = Command::new(exe);
            if no_sandbox {
                cmd.arg("--no-sandbox");
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(AppError::io("launch", exe))?;
            Ok(())
        }
        Err(err) => Err(AppError::io("launch", exe)(err)),
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn finds_matching_pids_and_skips_unrelated_and_self() {
        let dir = tempfile::tempdir().unwrap();
        let proc_root = dir.path().join("proc");
        let app_dir = dir.path().join("Antigravity-x64");
        fs::create_dir_all(&app_dir).unwrap();

        let self_pid = std::process::id();
        let matching_pid = if self_pid == 1000 { 1001 } else { 1000 };
        let deleted_pid = matching_pid + 1;
        let other_pid = matching_pid + 2;

        fs::create_dir_all(proc_root.join(matching_pid.to_string())).unwrap();
        symlink(
            app_dir.join("antigravity-app"),
            proc_root.join(matching_pid.to_string()).join("exe"),
        )
        .unwrap();

        fs::create_dir_all(proc_root.join(deleted_pid.to_string())).unwrap();
        symlink(
            format!("{} (deleted)", app_dir.join("antigravity-app").display()),
            proc_root.join(deleted_pid.to_string()).join("exe"),
        )
        .unwrap();

        fs::create_dir_all(proc_root.join(other_pid.to_string())).unwrap();
        symlink(
            "/usr/bin/bash",
            proc_root.join(other_pid.to_string()).join("exe"),
        )
        .unwrap();

        fs::create_dir_all(proc_root.join(self_pid.to_string())).unwrap();
        symlink(
            app_dir.join("antigravity-app"),
            proc_root.join(self_pid.to_string()).join("exe"),
        )
        .unwrap();

        assert_eq!(
            find_running(&proc_root, &app_dir),
            vec![matching_pid, deleted_pid]
        );
    }
}
