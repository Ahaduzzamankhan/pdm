//! Shared installer logic: manifests, hashing, atomic plans/rollback,
//! exact-file uninstall; no GPUI deps, front-end agnostic.

pub mod error;
pub mod hash;
pub mod manifest;
pub mod plan;

pub use error::{InstallerError, Result};
pub use hash::{sha256_bytes, sha256_file, verify_file};
pub use manifest::{join_relative, FileEntry, Manifest, SCHEMA_VERSION};
pub use plan::{apply, apply_with_progress, uninstall, InstallPlan, InstallRecord, Step};
