//! Crate-wide error type.

use std::path::PathBuf;

use thiserror::Error;

/// Every failure `make-agy` can report.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("invalid configuration `{key}`: {reason}")]
    Config { key: String, reason: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("could not find a download link for {arch} on {page}")]
    ReleaseNotFound { arch: String, page: String },
    #[error("download URL rejected: {0}")]
    UrlRejected(String),
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("unsafe or invalid archive: {0}")]
    Archive(String),
    #[error("Antigravity is running (pids {0:?}); close it or pass --kill")]
    AppRunning(Vec<u32>),
    #[error("state error: {0}")]
    State(String),
    #[error("no backup available{0}")]
    NoBackup(String),
    #[error("`{program}` failed: {reason}")]
    External { program: String, reason: String },
    #[error("interrupted")]
    Interrupted,
    #[error("{op} {path}: {source}")]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl AppError {
    /// Process exit code for this error.
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::Interrupted => 130,
            Self::Config { .. } => 2,
            _ => 1,
        }
    }

    /// Build an [`AppError::Io`] mapper: `.map_err(AppError::io("read", &path))`.
    pub fn io(op: &'static str, path: &std::path::Path) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io { op, path, source }
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
