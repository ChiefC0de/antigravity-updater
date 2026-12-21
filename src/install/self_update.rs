//! Self-update helpers for `make-agy` via GitHub Releases.

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use flate2::read::GzDecoder;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tar::Archive;
use url::Url;

use crate::core::domain::Arch;
use crate::core::error::{AppError, Result};

const ALLOWED_GITHUB_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "api.github.com",
];
const BINARY_NAME: &str = "make-agy";
const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS";

/// Information about a `make-agy` GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfUpdateRelease {
    pub version: Version,
    pub asset_name: String,
    pub asset_url: Url,
    pub checksums_url: Option<Url>,
}

#[derive(Debug, Deserialize)]
struct GithubReleasePayload {
    tag_name: String,
    assets: Vec<GithubAssetPayload>,
}

#[derive(Debug, Deserialize)]
struct GithubAssetPayload {
    name: String,
    browser_download_url: String,
}

/// Expected release archive filename for `arch`.
#[must_use]
pub const fn asset_name_for_arch(arch: Arch) -> &'static str {
    match arch {
        Arch::X64 => "make-agy-linux-x64.tar.gz",
        Arch::Arm64 => "make-agy-linux-arm64.tar.gz",
    }
}

/// Allow only HTTPS GitHub release URLs.
pub fn validate_github_url(url: &Url) -> Result<()> {
    if url.scheme() != "https" {
        return Err(AppError::UrlRejected(format!(
            "scheme must be https, got `{}`",
            url.scheme()
        )));
    }
    let host = url.host_str().unwrap_or("<none>");
    if !ALLOWED_GITHUB_HOSTS.contains(&host) {
        return Err(AppError::UrlRejected(format!(
            "host `{host}` is not an allowed GitHub release host"
        )));
    }
    Ok(())
}

/// Parse a GitHub `/releases/latest` JSON payload into a [`SelfUpdateRelease`].
pub fn parse_github_release(json: &str, arch: Arch) -> Result<SelfUpdateRelease> {
    let payload: GithubReleasePayload = serde_json::from_str(json)
        .map_err(|err| AppError::Network(format!("parse GitHub release JSON: {err}")))?;
    let trimmed_tag = payload.tag_name.trim().trim_start_matches('v');
    let version = Version::parse(trimmed_tag).map_err(|err| {
        AppError::Network(format!("invalid release tag `{}`: {err}", payload.tag_name))
    })?;

    let wanted_asset = asset_name_for_arch(arch);
    let asset = payload
        .assets
        .iter()
        .find(|a| a.name == wanted_asset)
        .ok_or_else(|| AppError::ReleaseNotFound {
            arch: wanted_asset.to_string(),
            page: format!("GitHub release {}", payload.tag_name),
        })?;
    let asset_url = Url::parse(&asset.browser_download_url)
        .map_err(|err| AppError::UrlRejected(format!("invalid asset URL: {err}")))?;
    validate_github_url(&asset_url)?;

    let checksums_url = payload
        .assets
        .iter()
        .find(|a| a.name == CHECKSUMS_ASSET_NAME)
        .and_then(|a| Url::parse(&a.browser_download_url).ok())
        .filter(|u| validate_github_url(u).is_ok());

    Ok(SelfUpdateRelease {
        version,
        asset_name: wanted_asset.to_string(),
        asset_url,
        checksums_url,
    })
}

/// Parse a `SHA256SUMS` file and return the lowercase hex digest for `asset_name`.
#[must_use]
pub fn parse_checksum_for_asset(manifest: &str, asset_name: &str) -> Option<String> {
    for line in manifest.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Verify that `bytes` matches `expected_hex` (case-insensitive).
pub fn verify_bytes_sha256(bytes: &[u8], expected_hex: &str) -> Result<()> {
    let actual = hex::encode(Sha256::digest(bytes));
    if actual.eq_ignore_ascii_case(expected_hex) {
        return Ok(());
    }
    Err(AppError::ChecksumMismatch {
        expected: expected_hex.to_ascii_lowercase(),
        actual,
    })
}

/// Extract the `make-agy` binary from `tarball_bytes` and atomically replace `target_exe`.
pub fn replace_executable_from_tarball(tarball_bytes: &[u8], target_exe: &Path) -> Result<()> {
    let gz = GzDecoder::new(BufReader::new(tarball_bytes));
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|err| AppError::Archive(format!("read release archive: {err}")))?;

    let mut binary_bytes = None;
    for entry_res in entries {
        let mut entry =
            entry_res.map_err(|err| AppError::Archive(format!("corrupt release entry: {err}")))?;
        let path = entry
            .path()
            .map_err(|err| AppError::Archive(format!("invalid release entry path: {err}")))?;
        if path.file_name().and_then(|n| n.to_str()) == Some(BINARY_NAME) {
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|err| AppError::Archive(format!("read {BINARY_NAME} entry: {err}")))?;
            binary_bytes = Some(buf);
            break;
        }
    }

    let bytes = binary_bytes.ok_or_else(|| {
        AppError::Archive(format!(
            "`{BINARY_NAME}` binary not found in release archive"
        ))
    })?;

    atomic_replace_binary(target_exe, &bytes)
}

/// Write `bytes` to a sibling temp file, mark it executable (`0755`), and rename over `target_exe`.
pub fn atomic_replace_binary(target_exe: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target_exe.parent().ok_or_else(|| {
        AppError::State(format!(
            "target executable {} has no parent directory",
            target_exe.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(AppError::io("create dir", parent))?;

    let tmp_path = parent.join(format!(".{BINARY_NAME}.tmp-{}", std::process::id()));
    let write_res = (|| {
        let mut file = File::create(&tmp_path).map_err(AppError::io("create", &tmp_path))?;
        std::io::Write::write_all(&mut file, bytes).map_err(AppError::io("write", &tmp_path))?;
        file.sync_all().map_err(AppError::io("sync", &tmp_path))?;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))
            .map_err(AppError::io("chmod", &tmp_path))?;
        fs::rename(&tmp_path, target_exe).map_err(AppError::io("rename", target_exe))
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Build the GitHub API URL for the latest release of `repo` (`owner/repo`).
pub fn github_latest_release_url(api_base: &str, repo: &str) -> Result<Url> {
    let trimmed = api_base.trim_end_matches('/');
    Url::parse(&format!("{trimmed}/repos/{repo}/releases/latest"))
        .map_err(|err| AppError::Network(format!("invalid GitHub API URL: {err}")))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tar::Builder;

    #[test]
    fn parses_github_release_payload_with_checksums() {
        let json = r#"{
            "tag_name": "v1.2.3",
            "assets": [
                {
                    "name": "make-agy-linux-x64.tar.gz",
                    "browser_download_url": "https://github.com/ChiefC0de/antigravity-updater/releases/download/v1.2.3/make-agy-linux-x64.tar.gz"
                },
                {
                    "name": "SHA256SUMS",
                    "browser_download_url": "https://github.com/ChiefC0de/antigravity-updater/releases/download/v1.2.3/SHA256SUMS"
                }
            ]
        }"#;
        let rel = parse_github_release(json, Arch::X64).unwrap();
        assert_eq!(rel.version, Version::new(1, 2, 3));
        assert_eq!(rel.asset_name, "make-agy-linux-x64.tar.gz");
        assert!(rel.checksums_url.is_some());
    }

    #[test]
    fn allows_github_release_redirect_hosts() {
        for raw in [
            "https://github.com/ChiefC0de/antigravity-updater/releases/download/v1.2.3/make-agy-linux-x64.tar.gz",
            "https://objects.githubusercontent.com/github-production-release-asset/foo",
            "https://release-assets.githubusercontent.com/github-production-release-asset/foo",
            "https://api.github.com/repos/ChiefC0de/antigravity-updater/releases/latest",
        ] {
            let url = Url::parse(raw).unwrap();
            assert!(
                validate_github_url(&url).is_ok(),
                "expected {raw} to be allowed"
            );
        }
    }

    #[test]
    fn rejects_non_github_asset_url() {
        let json = r#"{
            "tag_name": "v1.2.3",
            "assets": [
                {
                    "name": "make-agy-linux-x64.tar.gz",
                    "browser_download_url": "https://evil.example.com/make-agy-linux-x64.tar.gz"
                }
            ]
        }"#;
        let err = parse_github_release(json, Arch::X64).unwrap_err();
        assert!(matches!(err, AppError::UrlRejected(_)));
    }

    #[test]
    fn parses_sha256sums_line() {
        let hash = "a".repeat(64);
        let manifest = format!("{hash}  make-agy-linux-x64.tar.gz\n");
        assert_eq!(
            parse_checksum_for_asset(&manifest, "make-agy-linux-x64.tar.gz"),
            Some(hash)
        );
        assert!(parse_checksum_for_asset(&manifest, "other.tar.gz").is_none());
    }

    #[test]
    fn replaces_binary_atomically_from_tarball() {
        let mut tar_buf = Vec::new();
        {
            let gz = GzEncoder::new(&mut tar_buf, Compression::default());
            let mut builder = Builder::new(gz);
            let payload = b"#!/bin/sh\necho new-version\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "make-agy", payload.as_slice())
                .unwrap();
            builder.finish().unwrap();
        }

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("make-agy");
        fs::write(&target, b"old").unwrap();

        replace_executable_from_tarball(&tar_buf, &target).unwrap();
        let content = fs::read_to_string(&target).unwrap();
        assert!(content.contains("new-version"));
        let mode = fs::metadata(&target).unwrap().permissions().mode();
        assert_ne!(mode & 0o111, 0);
    }
}
