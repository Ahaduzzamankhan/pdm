//! Auto-updater pipeline: GitHub check → version compare → staged download
//! → SHA-256/Ed25519 verify → safe install → restart.

pub mod checker;
pub mod delta;
pub mod downloader;
pub mod installer;
pub mod manifest;
pub mod verifier;

use std::path::PathBuf;

use thiserror::Error;

/// GitHub repository publishing releases (owner/repo).
pub const REPO: &str = "Ahaduzzamankhan/pdm";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `(os, arch)` in the naming scheme release assets use.
pub fn current_os_arch() -> (&'static str, &'static str) {
    (std::env::consts::OS, std::env::consts::ARCH)
}

/// Directory where update payloads are staged before verification/install.
pub fn staging_dir() -> PathBuf {
    std::env::temp_dir().join("pdm-update")
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub asset: manifest::ManifestAsset,
    pub delta_asset: Option<manifest::ManifestAsset>,
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub asset_name: String,
    pub path: PathBuf,
}

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("network error: {0}")]
    Network(String),
    #[error("update server returned HTTP {0}")]
    Http(u16),
    #[error("invalid release metadata: {0}")]
    InvalidManifest(String),
    #[error("no update asset available for {os}/{arch}")]
    NoAsset { os: String, arch: String },
    #[error("download cancelled")]
    Cancelled,
    #[error("checksum mismatch (expected {expected}, got {actual})")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("signature verification failed: {0}")]
    Signature(String),
    #[error("not enough disk space: need {needed} bytes, have {free} bytes free")]
    DiskSpace { needed: u64, free: u64 },
    #[error("installation failed: {0}")]
    Install(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, UpdateError>;
