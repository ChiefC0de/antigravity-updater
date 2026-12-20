//! Plain data types shared by all modules.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};
use semver::Version;
use serde::{Deserialize, Serialize};
use url::Url;

/// Set to `true` by the signal handler; long operations poll it.
pub type Cancel = Arc<AtomicBool>;

/// CPU architecture supported by Antigravity Linux builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

impl Arch {
    /// Detect from the running host; `None` if unsupported.
    #[must_use]
    pub fn detect() -> Option<Self> {
        match std::env::consts::ARCH {
            "x86_64" => Some(Self::X64),
            "aarch64" => Some(Self::Arm64),
            _ => None,
        }
    }

    /// Path segment used in download URLs: `linux-x64` / `linux-arm`.
    #[must_use]
    pub const fn url_segment(self) -> &'static str {
        match self {
            Self::X64 => "linux-x64",
            Self::Arm64 => "linux-arm",
        }
    }

    /// Root directory name inside the tarball: `Antigravity-x64` / `Antigravity-arm64`.
    #[must_use]
    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::X64 => "Antigravity-x64",
            Self::Arm64 => "Antigravity-arm64",
        }
    }
}

/// A downloadable release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    pub url: Url,
}

/// Install transaction stages, in order. Persisted in `state.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Stage {
    Downloading,
    Verifying,
    Extracting,
    StoppingProcess,
    Swapping,
    Finalizing,
}

/// Persistent record of an in-flight install/update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionState {
    pub schema: u32,
    pub release: Release,
    /// Last stage that was *started*.
    pub stage: Stage,
    /// Version found installed when the transaction began.
    pub previous_version: Option<String>,
    pub started_at: DateTime<Utc>,
}

/// A stored previous installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Backup {
    pub version: String,
    pub path: PathBuf,
    pub modified: DateTime<Utc>,
}
