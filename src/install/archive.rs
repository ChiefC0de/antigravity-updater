//! Safe tar.gz extraction and Electron ASAR reading.

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;
use tar::{Archive, EntryType};

use crate::core::error::{AppError, Result};

/// Extract `tarball` into `dest` and return `<dest>/<expected_root>`.
///
/// Rejects absolute paths, `..`, links escaping `dest`, and device/FIFO entries.
/// Requires `<dest>/<expected_root>` and an executable inside it (see [`find_executable`]).
pub fn extract_tar_gz(tarball: &Path, dest: &Path, expected_root: &str) -> Result<PathBuf> {
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(AppError::io("remove dir", dest))?;
    }
    fs::create_dir_all(dest).map_err(AppError::io("create dir", dest))?;

    let result = extract_tar_gz_inner(tarball, dest, expected_root);
    if result.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    result
}

fn extract_tar_gz_inner(tarball: &Path, dest: &Path, expected_root: &str) -> Result<PathBuf> {
    let file = File::open(tarball).map_err(AppError::io("open", tarball))?;
    let gz = GzDecoder::new(BufReader::new(file));
    let mut archive = Archive::new(gz);
    archive.set_preserve_permissions(true);

    let entries = archive
        .entries()
        .map_err(|err| AppError::Archive(format!("read tar entries: {err}")))?;

    for entry_res in entries {
        let mut entry =
            entry_res.map_err(|err| AppError::Archive(format!("corrupt tar entry: {err}")))?;
        let entry_path = entry
            .path()
            .map_err(|err| AppError::Archive(format!("invalid entry path: {err}")))?
            .into_owned();

        let rel_path = validate_relative_path(&entry_path)?;
        let entry_type = entry.header().entry_type();

        match entry_type {
            EntryType::Regular | EntryType::Directory => {}
            EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(|err| AppError::Archive(format!("invalid symlink target: {err}")))?
                    .ok_or_else(|| AppError::Archive("symlink missing target".to_string()))?;
                validate_link_target(&rel_path, &target, true)?;
            }
            EntryType::Link => {
                let target = entry
                    .link_name()
                    .map_err(|err| AppError::Archive(format!("invalid hardlink target: {err}")))?
                    .ok_or_else(|| AppError::Archive("hardlink missing target".to_string()))?;
                validate_link_target(&rel_path, &target, false)?;
            }
            other => {
                return Err(AppError::Archive(format!(
                    "disallowed entry type {other:?} at {}",
                    entry_path.display()
                )));
            }
        }

        let target_path = dest.join(&rel_path);
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(AppError::io("create dir", parent))?;
        }
        entry
            .unpack(&target_path)
            .map_err(|err| AppError::Archive(format!("unpack {}: {err}", entry_path.display())))?;
    }

    let root = dest.join(expected_root);
    if !root.is_dir() {
        return Err(AppError::Archive(format!(
            "expected root directory `{expected_root}` not found in archive"
        )));
    }
    if find_executable(&root).is_none() {
        return Err(AppError::Archive(format!(
            "no Antigravity executable found inside `{expected_root}`"
        )));
    }
    Ok(root)
}

fn validate_relative_path(path: &Path) -> Result<PathBuf> {
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::Archive(format!(
                    "unsafe path in archive: {}",
                    path.display()
                )));
            }
        }
    }
    Ok(clean)
}

fn validate_link_target(entry_rel: &Path, target: &Path, relative_to_parent: bool) -> Result<()> {
    if target.is_absolute() {
        return Err(AppError::Archive(format!(
            "absolute link target rejected: {}",
            target.display()
        )));
    }
    let mut depth: isize = if relative_to_parent {
        entry_rel.parent().map_or(0, |p| {
            isize::try_from(p.components().count()).unwrap_or(isize::MAX)
        })
    } else {
        0
    };
    for comp in target.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return Err(AppError::Archive(format!(
                        "link escapes extraction root: {} -> {}",
                        entry_rel.display(),
                        target.display()
                    )));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::Archive(format!(
                    "absolute link target rejected: {}",
                    target.display()
                )));
            }
        }
    }
    Ok(())
}

/// `antigravity-app` or `antigravity` inside `app_dir` (prefer `antigravity-app`).
#[must_use]
pub fn find_executable(app_dir: &Path) -> Option<PathBuf> {
    for name in ["antigravity-app", "antigravity"] {
        let candidate = app_dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Read a file from `<app_dir>/resources/app.asar` (e.g. `"package.json"`, `"icon.png"`).
pub fn read_asar_file(app_dir: &Path, name: &str) -> Result<Vec<u8>> {
    let asar_path = app_dir.join("resources").join("app.asar");
    let mut file = File::open(&asar_path).map_err(AppError::io("open", &asar_path))?;

    let mut prefix = [0_u8; 16];
    file.read_exact(&mut prefix)
        .map_err(|err| AppError::Archive(format!("read asar header: {err}")))?;

    let header_pickle_size = u32::from_le_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]);
    let json_len = u32::from_le_bytes([prefix[12], prefix[13], prefix[14], prefix[15]]) as usize;

    let mut json_bytes = vec![0_u8; json_len];
    file.read_exact(&mut json_bytes)
        .map_err(|err| AppError::Archive(format!("read asar json header: {err}")))?;

    let root: Value = serde_json::from_slice(&json_bytes)
        .map_err(|err| AppError::Archive(format!("invalid asar json header: {err}")))?;

    let mut current = &root;
    for part in name.split('/').filter(|seg| !seg.is_empty()) {
        current = current
            .get("files")
            .and_then(|files| files.get(part))
            .ok_or_else(|| AppError::Archive(format!("`{name}` not found in app.asar")))?;
    }

    if current.get("unpacked").and_then(Value::as_bool) == Some(true) {
        let unpacked = app_dir
            .join("resources")
            .join("app.asar.unpacked")
            .join(name.trim_start_matches('/'));
        return fs::read(&unpacked).map_err(AppError::io("read", &unpacked));
    }

    let offset = current
        .get("offset")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Archive(format!("missing offset for `{name}` in app.asar")))?
        .parse::<u64>()
        .map_err(|err| AppError::Archive(format!("invalid offset for `{name}`: {err}")))?;
    let size = current
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| AppError::Archive(format!("missing size for `{name}` in app.asar")))?;

    let data_start = 8_u64 + u64::from(header_pickle_size);
    file.seek(SeekFrom::Start(data_start + offset))
        .map_err(|err| AppError::Archive(format!("seek asar entry `{name}`: {err}")))?;

    let size_usize = usize::try_from(size)
        .map_err(|_| AppError::Archive(format!("asar entry `{name}` too large")))?;
    let mut buf = vec![0_u8; size_usize];
    file.read_exact(&mut buf)
        .map_err(|err| AppError::Archive(format!("read asar entry `{name}`: {err}")))?;
    Ok(buf)
}

/// Installed version: asar `package.json` → `<install_dir>/.installed-version` → last
/// `Starting app (vX.Y.Z)` in `main_log`. Returns `None` if `app_dir` does not exist
/// or nothing is found.
#[must_use]
pub fn detect_installed_version(
    app_dir: &Path,
    install_dir: &Path,
    main_log: &Path,
) -> Option<String> {
    // Do not fall back to a global main.log or stale marker when app_dir is absent.
    if !app_dir.is_dir() {
        return None;
    }

    if let Ok(bytes) = read_asar_file(app_dir, "package.json")
        && let Ok(val) = serde_json::from_slice::<Value>(&bytes)
        && let Some(ver) = val.get("version").and_then(Value::as_str)
        && !ver.trim().is_empty()
    {
        return Some(ver.trim().to_string());
    }

    let marker = install_dir.join(".installed-version");
    if let Ok(text) = fs::read_to_string(marker) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    fs::read_to_string(main_log)
        .ok()
        .and_then(|text| last_started_version(&text).map(ToOwned::to_owned))
}

/// Version from the last `Starting app (vX.Y.Z)` entry of an Antigravity `main.log`.
fn last_started_version(log: &str) -> Option<&str> {
    const MARKER: &str = "Starting app (v";
    log.lines().rev().find_map(|line| {
        let mut remainder = line;
        while let Some((before, after)) = remainder.rsplit_once(MARKER) {
            if let Some((token, _)) = after.split_once(')')
                && !token.is_empty()
                && !token.chars().any(char::is_whitespace)
            {
                return Some(token);
            }
            remainder = before;
        }
        None
    })
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test assertions")]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;
    use tar::{Builder, Header};

    fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut json_files = serde_json::Map::new();
        let mut body = Vec::new();
        for (name, content) in files {
            let mut entry = serde_json::Map::new();
            entry.insert("size".into(), Value::from(content.len() as u64));
            entry.insert("offset".into(), Value::from(body.len().to_string()));
            json_files.insert((*name).into(), Value::Object(entry));
            body.extend_from_slice(content);
        }
        let mut root = serde_json::Map::new();
        root.insert("files".into(), Value::Object(json_files));
        let json = serde_json::to_vec(&root).unwrap();
        let json_len = json.len();
        let padded_len = (json_len + 3) & !3;
        let header_payload_size = 4 + padded_len;
        let header_pickle_size = 4 + header_payload_size;

        let mut out = Vec::new();
        out.extend_from_slice(&4_u32.to_le_bytes());
        out.extend_from_slice(&u32::try_from(header_pickle_size).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(header_payload_size).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(json_len).unwrap().to_le_bytes());
        out.extend_from_slice(&json);
        out.resize(out.len() + (padded_len - json_len), 0);
        out.extend_from_slice(&body);
        out
    }

    fn write_tar_gz(path: &Path, entries: impl FnOnce(&mut Builder<GzEncoder<File>>)) {
        let file = File::create(path).unwrap();
        let enc = GzEncoder::new(file, Compression::default());
        let mut builder = Builder::new(enc);
        entries(&mut builder);
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn extracts_valid_archive_and_finds_executable() {
        let dir = tempfile::tempdir().unwrap();
        let tarball = dir.path().join("ok.tar.gz");
        let dest = dir.path().join("out");

        write_tar_gz(&tarball, |b| {
            let data = b"#!/bin/sh\necho ok\n";
            let mut hdr = Header::new_gnu();
            hdr.set_size(data.len() as u64);
            hdr.set_mode(0o755);
            hdr.set_cksum();
            b.append_data(&mut hdr, "Antigravity-x64/antigravity-app", &data[..])
                .unwrap();
        });

        let root = extract_tar_gz(&tarball, &dest, "Antigravity-x64").unwrap();
        assert_eq!(root, dest.join("Antigravity-x64"));
        assert_eq!(find_executable(&root), Some(root.join("antigravity-app")));
    }

    #[test]
    fn rejects_path_traversal_entry() {
        let dir = tempfile::tempdir().unwrap();
        let tarball = dir.path().join("evil.tar.gz");
        let dest = dir.path().join("out");

        let file = File::create(&tarball).unwrap();
        let enc = GzEncoder::new(file, Compression::default());
        let mut builder = Builder::new(enc);
        let data = b"evil";
        let mut hdr = Header::new_gnu();
        hdr.set_size(data.len() as u64);
        hdr.set_mode(0o644);
        // Set raw path bypassing tar::Builder's traversal guard.
        let path_bytes = b"../evil";
        hdr.as_old_mut().name[..path_bytes.len()].copy_from_slice(path_bytes);
        hdr.set_cksum();
        builder.append(&hdr, &data[..]).unwrap();
        builder.into_inner().unwrap().finish().unwrap();

        let err = extract_tar_gz(&tarball, &dest, "Antigravity-x64").unwrap_err();
        assert!(matches!(err, AppError::Archive(_)));
        assert!(!dest.exists());
    }

    #[test]
    fn rejects_escaping_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let tarball = dir.path().join("sym.tar.gz");
        let dest = dir.path().join("out");

        write_tar_gz(&tarball, |b| {
            let mut hdr = Header::new_gnu();
            hdr.set_entry_type(EntryType::Symlink);
            hdr.set_size(0);
            hdr.set_mode(0o777);
            hdr.set_cksum();
            b.append_link(&mut hdr, "Antigravity-x64/link", "../../etc/passwd")
                .unwrap();
        });

        let err = extract_tar_gz(&tarball, &dest, "Antigravity-x64").unwrap_err();
        assert!(matches!(err, AppError::Archive(_)));
        assert!(!dest.exists());
    }

    #[test]
    fn reads_version_from_asar_package_json() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let res_dir = app_dir.join("resources");
        fs::create_dir_all(&res_dir).unwrap();
        let asar = build_asar(&[("package.json", br#"{"version":"2.39.0"}"#)]);
        fs::write(res_dir.join("app.asar"), asar).unwrap();
        fs::write(dir.path().join(".installed-version"), "1.0.0").unwrap();

        let ver = detect_installed_version(&app_dir, dir.path(), &dir.path().join("missing.log"));
        assert_eq!(ver, Some("2.39.0".to_string()));
    }

    #[rstest::rstest]
    #[case("Starting app (v1.2.3)\nStarting app (v2.0.1)\n", Some("2.0.1"))]
    #[case("noise\n[info] Starting app (v3.4.5) pid=1\nmore noise", Some("3.4.5"))]
    #[case("Starting app (v1.2.3) ... Starting app (v)", Some("1.2.3"))]
    #[case("Starting app (v1.2.3", None)]
    #[case("Starting app (v1.2.3 extra)", None)]
    #[case("Starting app (v)\n", None)]
    #[case("nothing relevant", None)]
    fn parses_last_started_version_from_log(#[case] log: &str, #[case] expected: Option<&str>) {
        assert_eq!(last_started_version(log), expected);
    }

    #[test]
    fn returns_none_when_app_dir_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        let log = dir.path().join("main.log");
        let mut f = File::create(&log).unwrap();
        writeln!(f, "Starting app (v2.42.0)").unwrap();
        fs::write(dir.path().join(".installed-version"), "2.5.0\n").unwrap();

        assert_eq!(detect_installed_version(&app_dir, dir.path(), &log), None);
    }

    #[test]
    fn falls_back_to_installed_version_then_main_log() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Antigravity-x64");
        fs::create_dir_all(&app_dir).unwrap();
        let log = dir.path().join("main.log");
        let mut f = File::create(&log).unwrap();
        writeln!(f, "Starting app (v1.2.3)").unwrap();
        writeln!(f, "Starting app (v2.0.1)").unwrap();

        assert_eq!(
            detect_installed_version(&app_dir, dir.path(), &log),
            Some("2.0.1".to_string())
        );

        fs::write(dir.path().join(".installed-version"), "2.5.0\n").unwrap();
        assert_eq!(
            detect_installed_version(&app_dir, dir.path(), &log),
            Some("2.5.0".to_string())
        );
    }
}
