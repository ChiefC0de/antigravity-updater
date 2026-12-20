#![expect(clippy::unwrap_used, reason = "test assertions")]

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn prints_zsh_completions() {
    let mut cmd = Command::cargo_bin("make-agy").unwrap();
    cmd.args(["completions", "zsh"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("#compdef make-agy"));
}

#[test]
fn list_outputs_valid_json_when_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::cargo_bin("make-agy").unwrap();
    cmd.args(["--json", "--install-dir"])
        .arg(dir.path())
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"backups\": []"));
}

#[test]
fn recover_clean_removes_stale_state_and_staging() {
    let dir = tempfile::tempdir().unwrap();
    let state_dir = dir.path().join(".make-agy");
    let staging_dir = state_dir.join("staging");
    std::fs::create_dir_all(&staging_dir).unwrap();
    std::fs::write(
        state_dir.join("state.json"),
        r#"{
            "schema": 1,
            "release": {
                "version": "2.39.0",
                "url": "https://storage.googleapis.com/antigravity-public/antigravity-hub/2.39.0-x/linux-x64/Antigravity.tar.gz"
            },
            "stage": "Downloading",
            "previous_version": null,
            "started_at": "2026-01-01T00:00:00Z"
        }"#,
    )
    .unwrap();

    let mut cmd = Command::cargo_bin("make-agy").unwrap();
    cmd.args(["--yes", "--install-dir"])
        .arg(dir.path())
        .args(["recover", "--clean"])
        .assert()
        .success();

    assert!(!state_dir.join("state.json").exists());
    assert!(!staging_dir.exists());
}
