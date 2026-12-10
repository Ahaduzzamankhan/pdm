//! Install manifests: thesigned-by-hash inventory of a staged application.
//!
//! A manifest lists every file of a staged install tree with its SHA-256
//! and size. It is generated at packaging time (`pdm-packager manifest`),
//! verified before anything is copied, and written into the install tree
//! as the uninstall record. The on-disk app updater (`update-manifest.json`
//! in GitHub releases) is a separate format and is not changed by this.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{InstallerError, Result};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path relative to the install root, `/`-separated (portable).
    pub path: String,
    /// Lowercase hex SHA-256 of the file contents.
    pub sha256: String,
    pub size: u64,
    /// Mark executable on Unix install targets.
    #[serde(default)]
    pub executable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub product: String,
    pub version: String,
    /// e.g. `windows`, `linux`, `macos`.
    pub os: String,
    /// e.g. `x86_64`, `aarch64`.
    pub arch: String,
    pub files: Vec<FileEntry>,
}

impl Manifest {
    pub fn new(
        product: impl Into<String>,
        version: impl Into<String>,
        os: impl Into<String>,
        arch: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            product: product.into(),
            version: version.into(),
            os: os.into(),
            arch: arch.into(),
            files: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(InstallerError::InvalidManifest(format!(
                "unsupported schema_version {} (expected {SCHEMA_VERSION})",
                self.schema_version
            )));
        }
        if self.product.trim().is_empty() || self.version.trim().is_empty() {
            return Err(InstallerError::InvalidManifest(
                "product and version must not be empty".to_string(),
            ));
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for entry in &self.files {
            if !is_safe_relative_path(&entry.path) {
                return Err(InstallerError::UnsafePath(entry.path.clone()));
            }
            if !seen.insert(entry.path.as_str()) {
                return Err(InstallerError::InvalidManifest(format!(
                    "duplicate file entry: {}",
                    entry.path
                )));
            }
            if entry.sha256.len() != 64 || !entry.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(InstallerError::InvalidManifest(format!(
                    "invalid sha256 for {}: {}",
                    entry.path, entry.sha256
                )));
            }
        }
        Ok(())
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let manifest: Manifest = serde_json::from_str(text)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_json_pretty()?)?;
        Ok(())
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|entry| entry.size).sum()
    }
}

/// A manifest path must be relative, portable, and incapable of escaping
/// the install root: no leading `/`, no drive prefix (`C:`), no backslashes,
/// no empty / `.` / `..` components, no NUL.
pub fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.contains('\\') || path.contains('\0') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.first() == Some(&b'/') {
        return false;
    }
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    path.split('/')
        .all(|component| !component.is_empty() && component != "." && component != "..")
}

/// Join a validated `/`-separated relative path onto a base directory.
pub fn join_relative(base: &Path, relative: &str) -> std::path::PathBuf {
    let mut joined = base.to_path_buf();
    for component in relative.split('/') {
        joined.push(component);
    }
    joined
}
