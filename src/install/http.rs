//! Release discovery and verified, resumable download.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Response, StatusCode};
use semver::Version;
use sha2::{Digest, Sha256};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};
use url::Url;

use crate::core::domain::{Arch, Cancel, Release};
use crate::core::error::{AppError, Result};
use crate::install::self_update::{self, SelfUpdateRelease};

const ALLOWED_HOST: &str = "storage.googleapis.com";
const ALLOWED_PATH_PREFIX: &str = "/antigravity-public/antigravity-hub/";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum silence between received chunks, not a cap on the whole download.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_BUFFER_BYTES: usize = 256 * 1024;
const HASH_BUFFER_BYTES: usize = 64 * 1024;

/// Allow only `https://storage.googleapis.com/antigravity-public/antigravity-hub/...`.
pub fn validate_download_url(url: &Url) -> Result<()> {
    if url.scheme() != "https" {
        return Err(AppError::UrlRejected(format!(
            "scheme must be https, got `{}`",
            url.scheme()
        )));
    }
    if url.host_str() != Some(ALLOWED_HOST) {
        return Err(AppError::UrlRejected(format!(
            "host must be {ALLOWED_HOST}, got `{}`",
            url.host_str().unwrap_or("<none>")
        )));
    }
    if !url.path().starts_with(ALLOWED_PATH_PREFIX) {
        return Err(AppError::UrlRejected(format!(
            "path must start with {ALLOWED_PATH_PREFIX}, got `{}`",
            url.path()
        )));
    }
    if let Some(segments) = url.path_segments()
        && segments.clone().any(|seg| seg == "..")
    {
        return Err(AppError::UrlRejected(
            "path must not contain `..` segments".to_string(),
        ));
    }
    Ok(())
}

/// Extract the release for `arch` from the download page HTML (pure).
/// URL shape: `.../antigravity-hub/<semver>-<id>/<arch segment>/Antigravity.tar.gz`.
pub fn parse_release(html: &str, arch: Arch) -> Result<Release> {
    let pattern = format!(
        r#"https://storage\.googleapis\.com/antigravity-public/antigravity-hub/([0-9]+\.[0-9]+\.[0-9]+)-[^/"'\s<>]+/{}/Antigravity\.tar\.gz"#,
        regex::escape(arch.url_segment())
    );
    let re = Regex::new(&pattern)
        .map_err(|err| AppError::Network(format!("invalid release regex: {err}")))?;

    let mut best: Option<Release> = None;
    for caps in re.captures_iter(html) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        let Some(ver_match) = caps.get(1) else {
            continue;
        };
        let Ok(version) = Version::parse(ver_match.as_str()) else {
            continue;
        };
        let Ok(url) = Url::parse(full.as_str()) else {
            continue;
        };
        if validate_download_url(&url).is_err() {
            continue;
        }
        let is_newer = best.as_ref().is_none_or(|cur| version > cur.version);
        if is_newer {
            best = Some(Release { version, url });
        }
    }

    best.ok_or_else(|| AppError::ReleaseNotFound {
        arch: arch.url_segment().to_string(),
        page: "download page".to_string(),
    })
}

/// GET the page and parse it. The result URL must pass [`validate_download_url`].
async fn fetch_latest(client: &reqwest::Client, page: &Url, arch: Arch) -> Result<Release> {
    let response = client
        .get(page.clone())
        .send()
        .await
        .map_err(|err| AppError::Network(format!("GET {page}: {err}")))?;
    if !response.status().is_success() {
        return Err(AppError::Network(format!(
            "GET {page} returned HTTP {}",
            response.status()
        )));
    }
    let html = response
        .text()
        .await
        .map_err(|err| AppError::Network(format!("read {page}: {err}")))?;
    let release = parse_release(&html, arch).map_err(|err| match err {
        AppError::ReleaseNotFound { arch, .. } => AppError::ReleaseNotFound {
            arch,
            page: page.to_string(),
        },
        other => other,
    })?;
    validate_download_url(&release.url)?;
    Ok(release)
}

/// HTTP client bundled with the single-threaded runtime that drives it. Keeps every caller
/// synchronous: async code stays confined to this module.
pub struct Http {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl Http {
    /// Build a client with connect/read timeouts so a stalled server cannot hang the CLI.
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("make-agy/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(|err| AppError::Network(format!("build HTTP client: {err}")))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| AppError::Network(format!("init async runtime: {err}")))?;
        Ok(Self { client, runtime })
    }

    /// Scrape the download page for the newest release of `arch`.
    pub fn fetch_latest(&self, page: &Url, arch: Arch) -> Result<Release> {
        self.runtime
            .block_on(fetch_latest(&self.client, page, arch))
    }

    /// Fetch the latest `make-agy` release metadata from GitHub Releases.
    pub fn fetch_github_release(
        &self,
        api_base: &str,
        repo: &str,
        arch: Arch,
    ) -> Result<SelfUpdateRelease> {
        let url = self_update::github_latest_release_url(api_base, repo)?;
        let body = self.runtime.block_on(async {
            let response = self
                .client
                .get(url.clone())
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(|err| AppError::Network(format!("GET {url}: {err}")))?;
            if !response.status().is_success() {
                return Err(AppError::Network(format!(
                    "GET {url} returned HTTP {}",
                    response.status()
                )));
            }
            response
                .text()
                .await
                .map_err(|err| AppError::Network(format!("read {url}: {err}")))
        })?;
        self_update::parse_github_release(&body, arch)
    }

    /// Download a validated HTTPS GitHub release asset into memory.
    pub fn download_github_asset(&self, url: &Url) -> Result<Vec<u8>> {
        self_update::validate_github_url(url)?;
        self.runtime.block_on(async {
            let response = self
                .client
                .get(url.clone())
                .send()
                .await
                .map_err(|err| AppError::Network(format!("GET {url}: {err}")))?;
            if !response.status().is_success() {
                return Err(AppError::Network(format!(
                    "GET {url} returned HTTP {}",
                    response.status()
                )));
            }
            let final_url = response.url().clone();
            self_update::validate_github_url(&final_url)?;
            let bytes = response
                .bytes()
                .await
                .map_err(|err| AppError::Network(format!("read {url}: {err}")))?;
            Ok(bytes.to_vec())
        })
    }

    /// Download `release` to `dest` via a resumable `<dest>.part` file.
    ///
    /// Resumes with HTTP `Range` if `<dest>.part` exists, verifies `Content-Length` and optional
    /// SHA-256 (hex, case-insensitive), then renames to `dest`. On checksum mismatch deletes the
    /// part file. Calls `progress(done_bytes, total_bytes)` and polls `cancel` between chunks,
    /// returning `AppError::Interrupted` while keeping `.part`.
    pub fn download(
        &self,
        release: &Release,
        dest: &Path,
        expected_sha256: Option<&str>,
        progress: &mut (dyn FnMut(u64, Option<u64>) + Send),
        cancel: &Cancel,
    ) -> Result<()> {
        validate_download_url(&release.url)?;
        self.runtime.block_on(download_inner(
            &self.client,
            &release.url,
            dest,
            expected_sha256,
            progress,
            cancel,
        ))
    }
}

fn part_path_for(dest: &Path) -> PathBuf {
    let mut os: OsString = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total) = header_val.rsplit_once('/')?;
    if total == "*" {
        return None;
    }
    total.trim().parse::<u64>().ok()
}

async fn download_inner(
    client: &reqwest::Client,
    url: &Url,
    dest: &Path,
    expected_sha256: Option<&str>,
    progress: &mut (dyn FnMut(u64, Option<u64>) + Send),
    cancel: &Cancel,
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(AppError::io("create dir", parent))?;
    }

    let part_path = part_path_for(dest);
    let existing_len = tokio::fs::metadata(&part_path)
        .await
        .map_or(0, |meta| meta.len());

    let response = request_download(client, url, existing_len).await?;
    let resuming = response.status() == StatusCode::PARTIAL_CONTENT && existing_len > 0;
    let total = expected_total(&response, resuming, existing_len);

    // Hash while streaming so the finished tarball is not read back from disk; a resumed
    // download only needs its already-written prefix hashed.
    let mut hasher = expected_sha256.map(|_| Sha256::new());
    if resuming && let Some(hasher) = hasher.as_mut() {
        hash_file_into(hasher, &part_path).await?;
    }

    let mut file = open_part_file(&part_path, resuming).await?;
    let mut done = if resuming { existing_len } else { 0 };
    progress(done, total);

    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            // Best effort: the interrupt is reported regardless of flush errors.
            let _ = persist(file, &part_path).await;
            return Err(AppError::Interrupted);
        }
        let chunk = chunk.map_err(|err| AppError::Network(format!("stream {url}: {err}")))?;
        file.write_all(&chunk)
            .await
            .map_err(AppError::io("write", &part_path))?;
        if let Some(hasher) = hasher.as_mut() {
            hasher.update(&chunk);
        }
        done += chunk.len() as u64;
        progress(done, total);
    }
    persist(file, &part_path).await?;

    if let Some(expected_total) = total
        && done != expected_total
    {
        return Err(AppError::Network(format!(
            "incomplete download: expected {expected_total} bytes, got {done}"
        )));
    }

    if let (Some(expected), Some(hasher)) = (expected_sha256, hasher) {
        verify_checksum(expected, hasher, &part_path).await?;
    }

    tokio::fs::rename(&part_path, dest)
        .await
        .map_err(AppError::io("rename", dest))?;

    Ok(())
}

/// Send the (possibly ranged) request, retrying once from byte 0 when the cached partial file
/// no longer aligns with the server copy.
async fn request_download(
    client: &reqwest::Client,
    url: &Url,
    existing_len: u64,
) -> Result<Response> {
    let mut response = send_download_request(client, url, existing_len).await?;
    if response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        response = send_download_request(client, url, 0).await?;
    }
    let status = response.status();
    if !status.is_success() {
        return Err(AppError::Network(format!(
            "download {url} returned HTTP {status}"
        )));
    }
    Ok(response)
}

async fn send_download_request(
    client: &reqwest::Client,
    url: &Url,
    offset: u64,
) -> Result<Response> {
    let mut req = client.get(url.clone());
    if offset > 0 {
        req = req.header(RANGE, format!("bytes={offset}-"));
    }
    req.send()
        .await
        .map_err(|err| AppError::Network(format!("GET {url}: {err}")))
}

/// Full file size in bytes, if the server disclosed it.
fn expected_total(response: &Response, resuming: bool, existing_len: u64) -> Option<u64> {
    if !resuming {
        return response.content_length();
    }
    response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range_total)
        .or_else(|| response.content_length().map(|len| len + existing_len))
}

async fn open_part_file(part_path: &Path, resuming: bool) -> Result<BufWriter<File>> {
    let file = if resuming {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(part_path)
            .await
            .map_err(AppError::io("open", part_path))?
    } else {
        File::create(part_path)
            .await
            .map_err(AppError::io("create", part_path))?
    };
    Ok(BufWriter::with_capacity(WRITE_BUFFER_BYTES, file))
}

/// Flush buffered bytes and fsync so a later resume sees everything that was received.
async fn persist(mut file: BufWriter<File>, part_path: &Path) -> Result<()> {
    file.flush()
        .await
        .map_err(AppError::io("flush", part_path))?;
    file.get_ref()
        .sync_all()
        .await
        .map_err(AppError::io("sync", part_path))
}

/// Compare the streamed digest with `expected_hex`; a mismatch discards the part file.
async fn verify_checksum(expected_hex: &str, hasher: Sha256, part_path: &Path) -> Result<()> {
    let actual_hex = hex::encode(hasher.finalize());
    if actual_hex.eq_ignore_ascii_case(expected_hex) {
        return Ok(());
    }
    let _ = tokio::fs::remove_file(part_path).await;
    Err(AppError::ChecksumMismatch {
        expected: expected_hex.to_ascii_lowercase(),
        actual: actual_hex,
    })
}

async fn hash_file_into(hasher: &mut Sha256, path: &Path) -> Result<()> {
    let mut file = File::open(path).await.map_err(AppError::io("open", path))?;
    let mut buf = vec![0_u8; HASH_BUFFER_BYTES].into_boxed_slice();
    loop {
        let n = file
            .read(&mut buf)
            .await
            .map_err(AppError::io("read", path))?;
        if n == 0 {
            return Ok(());
        }
        hasher.update(&buf[..n]);
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn allows_google_storage_antigravity_hub_url() {
        let url = Url::parse(
            "https://storage.googleapis.com/antigravity-public/antigravity-hub/2.39.0-abc/linux-x64/Antigravity.tar.gz",
        )
        .unwrap();
        assert!(validate_download_url(&url).is_ok());
    }

    #[rstest]
    #[case(
        "http://storage.googleapis.com/antigravity-public/antigravity-hub/1.0.0-a/linux-x64/Antigravity.tar.gz"
    )]
    #[case(
        "https://evil.example.com/antigravity-public/antigravity-hub/1.0.0-a/linux-x64/Antigravity.tar.gz"
    )]
    #[case(
        "https://storage.googleapis.com/other-bucket/antigravity-hub/1.0.0-a/linux-x64/Antigravity.tar.gz"
    )]
    fn rejects_disallowed_download_urls(#[case] raw: &str) {
        let url = Url::parse(raw).unwrap();
        assert!(matches!(
            validate_download_url(&url),
            Err(AppError::UrlRejected(_))
        ));
    }

    #[test]
    fn parses_highest_matching_release_from_html() {
        let html = r#"
            <a href="https://storage.googleapis.com/antigravity-public/antigravity-hub/2.38.0-111/linux-x64/Antigravity.tar.gz">old</a>
            <a href="https://storage.googleapis.com/antigravity-public/antigravity-hub/2.39.1-222/linux-x64/Antigravity.tar.gz">new</a>
            <a href="https://storage.googleapis.com/antigravity-public/antigravity-hub/3.0.0-333/linux-arm/Antigravity.tar.gz">arm</a>
        "#;
        let rel = parse_release(html, Arch::X64).unwrap();
        assert_eq!(rel.version, Version::new(2, 39, 1));
        assert!(rel.url.as_str().contains("2.39.1-222/linux-x64"));
    }

    #[test]
    fn returns_release_not_found_when_no_matching_link() {
        let err = parse_release("<html>no links</html>", Arch::X64).unwrap_err();
        assert!(matches!(err, AppError::ReleaseNotFound { .. }));
    }

    #[tokio::test]
    async fn downloads_and_verifies_sha256() {
        let server = MockServer::start().await;
        let payload = b"hello antigravity tarball";
        let expected_sha = hex::encode(Sha256::digest(payload));

        Mock::given(method("GET"))
            .and(path("/pkg.tar.gz"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(payload.as_slice()))
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("pkg.tar.gz");
        let url = Url::parse(&format!("{}/pkg.tar.gz", server.uri())).unwrap();
        let client = reqwest::Client::new();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut last_done = 0;

        download_inner(
            &client,
            &url,
            &dest,
            Some(&expected_sha.to_ascii_uppercase()),
            &mut |done, _| last_done = done,
            &cancel,
        )
        .await
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), payload);
        assert_eq!(last_done, payload.len() as u64);
    }

    #[tokio::test]
    async fn discards_part_file_on_checksum_mismatch() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/pkg.tar.gz"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes("corrupt"))
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("pkg.tar.gz");
        let url = Url::parse(&format!("{}/pkg.tar.gz", server.uri())).unwrap();
        let client = reqwest::Client::new();
        let cancel = Arc::new(AtomicBool::new(false));

        let err = download_inner(
            &client,
            &url,
            &dest,
            Some(&"0".repeat(64)),
            &mut |_, _| {},
            &cancel,
        )
        .await
        .unwrap_err();

        assert!(matches!(err, AppError::ChecksumMismatch { .. }));
        assert!(!dest.exists());
        assert!(!part_path_for(&dest).exists());
    }

    #[tokio::test]
    async fn resumes_partial_download_with_range_header() {
        let server = MockServer::start().await;
        let full = b"0123456789";
        let expected_sha = hex::encode(Sha256::digest(full));

        Mock::given(method("GET"))
            .and(path("/pkg.tar.gz"))
            .and(header("range", "bytes=4-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .append_header("content-range", "bytes 4-9/10")
                    .set_body_bytes("456789"),
            )
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("pkg.tar.gz");
        std::fs::write(part_path_for(&dest), "0123").unwrap();
        let url = Url::parse(&format!("{}/pkg.tar.gz", server.uri())).unwrap();
        let client = reqwest::Client::new();
        let cancel = Arc::new(AtomicBool::new(false));

        download_inner(
            &client,
            &url,
            &dest,
            Some(&expected_sha),
            &mut |_, _| {},
            &cancel,
        )
        .await
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), full);
    }

    #[tokio::test]
    async fn fails_on_read_timeout_when_server_stalls() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/pkg.tar.gz"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(250))
                    .set_body_bytes("slow"),
            )
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("pkg.tar.gz");
        let url = Url::parse(&format!("{}/pkg.tar.gz", server.uri())).unwrap();
        let client = reqwest::Client::builder()
            .read_timeout(Duration::from_millis(60))
            .build()
            .unwrap();
        let cancel = Arc::new(AtomicBool::new(false));

        let err = download_inner(&client, &url, &dest, None, &mut |_, _| {}, &cancel)
            .await
            .unwrap_err();

        assert!(matches!(err, AppError::Network(_)));
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn cancels_download_and_preserves_part_file() {
        let server = MockServer::start().await;
        let payload = vec![b'a'; 1024];
        Mock::given(method("GET"))
            .and(path("/pkg.tar.gz"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(payload))
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("pkg.tar.gz");
        let url = Url::parse(&format!("{}/pkg.tar.gz", server.uri())).unwrap();
        let client = reqwest::Client::new();
        let cancel = Arc::new(AtomicBool::new(true));

        let err = download_inner(&client, &url, &dest, None, &mut |_, _| {}, &cancel)
            .await
            .unwrap_err();

        assert!(matches!(err, AppError::Interrupted));
        assert!(!dest.exists());
        assert!(part_path_for(&dest).exists());
    }
}
