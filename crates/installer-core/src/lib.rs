//! Shared installer logic for PDM: manifests, hashing, install plans,
//! atomic apply with rollback, and uninstall of exactly the recorded files.
//!
//! This crate has no GPUI or application dependencies so any installer
//! front-end (future GPUI wizard, silent CLI, or a packaged native
//! installer) can reuse the same engine. See `docs/INSTALLER_PLAN.md`.

pub mod error;
pub mod hash;
pub mod manifest;
pub mod plan;

pub use error::{InstallerError, Result};
pub use hash::{sha256_bytes, sha256_file, verify_file};
pub use manifest::{join_relative, FileEntry, Manifest, SCHEMA_VERSION};
pub use plan::{apply, apply_with_progress, uninstall, InstallPlan, InstallRecord, Step};
