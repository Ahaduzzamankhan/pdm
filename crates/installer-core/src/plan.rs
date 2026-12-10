//! Install plans and their application.
//!
//! A plan is built from a validated manifest plus a staging directory and a
//! target (program) directory. Applying a plan copies each file to a
//! temporary sibling, verifies its hash, backs up any existing destination,
//! and renames it into place. Any failure rolls the journal back: created
//! files are removed and backups restored, so a failed install never leaves
//! a half-updated program behind. Plans can only write under the target
//! directory — user data (databases, settings, downloads) lives outside it
//! and is never touched here; uninstall removes exactly the recorded files
//! and likewise never touches user data without an explicit separate step
//! owned by the caller.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::error::{InstallerError, Result};
use crate::hash::verify_file;
use crate::manifest::{join_relative, Manifest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    CopyFile {
        source: PathBuf,
        dest: PathBuf,
        sha256: String,
        size: u64,
        executable: bool,
    },
}

#[derive(Debug, Clone)]
pub struct InstallPlan {
    pub target_dir: PathBuf,
    pub steps: Vec<Step>,
}

impl InstallPlan {
    pub fn build(manifest: &Manifest, source_dir: &Path, target_dir: &Path) -> Result<Self> {
        manifest.validate()?;
        let mut steps = Vec::with_capacity(manifest.files.len());
        for entry in &manifest.files {
            let source = join_relative(source_dir, &entry.path);
            if !source.is_file() {
                return Err(InstallerError::NotFound(source));
            }
            steps.push(Step::CopyFile {
                source,
                dest: join_relative(target_dir, &entry.path),
                sha256: entry.sha256.clone(),
                size: entry.size,
                executable: entry.executable,
            });
        }
        Ok(Self {
            target_dir: target_dir.to_path_buf(),
            steps,
        })
    }

    pub fn total_bytes(&self) -> u64 {
        self.steps
            .iter()
            .map(|step| match step {
                Step::CopyFile { size, .. } => *size,
            })
            .sum()
    }
}

/// Files installed by a successful apply; pass to `uninstall` to remove
/// exactly those files (and prune directories they leave empty).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallRecord {
    pub files: Vec<PathBuf>,
}

impl InstallRecord {
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)? + "\n")?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
    }
}

struct JournalEntry {
    dest: PathBuf,
    backup: Option<PathBuf>,
}

fn rollback(journal: Vec<JournalEntry>) {
    for entry in journal.into_iter().rev() {
        match &entry.backup {
            Some(backup) => {
                let _ = std::fs::remove_file(&entry.dest);
                let _ = std::fs::rename(backup, &entry.dest);
            }
            None => {
                let _ = std::fs::remove_file(&entry.dest);
            }
        }
    }
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn apply(plan: &InstallPlan, overwrite: bool) -> Result<InstallRecord> {
    apply_with_progress(plan, overwrite, &mut |_, _| true)
}

/// Apply with a progress callback invoked after each installed file as
/// `on_step(completed, total)`. Returning `false` aborts the install and
/// rolls back everything installed so far (`InstallerError::Cancelled`).
pub fn apply_with_progress(
    plan: &InstallPlan,
    overwrite: bool,
    on_step: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<InstallRecord> {
    std::fs::create_dir_all(&plan.target_dir)?;
    let mut journal: Vec<JournalEntry> = Vec::new();
    let mut record = InstallRecord::default();
    let total = plan.steps.len();

    for (index, step) in plan.steps.iter().enumerate() {
        let Step::CopyFile {
            source,
            dest,
            sha256,
            executable,
            ..
        } = step;
        if let Err(err) = apply_one(source, dest, sha256, *executable, overwrite, &mut journal) {
            rollback(journal);
            return Err(err);
        }
        record.files.push(dest.clone());
        if !on_step(index + 1, total) {
            rollback(journal);
            return Err(InstallerError::Cancelled);
        }
    }

    // Success: installed backups are no longer needed.
    for entry in &journal {
        if let Some(backup) = &entry.backup {
            let _ = std::fs::remove_file(backup);
        }
    }
    Ok(record)
}

fn apply_one(
    source: &Path,
    dest: &Path,
    expected_sha256: &str,
    executable: bool,
    overwrite: bool,
    journal: &mut Vec<JournalEntry>,
) -> Result<()> {
    verify_file(source, expected_sha256)?;
    if dest.exists() && !overwrite {
        return Err(InstallerError::AlreadyExists(dest.to_path_buf()));
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let temp = sibling_with_suffix(dest, ".pdm-tmp");
    let _ = std::fs::remove_file(&temp);
    std::fs::copy(source, &temp)?;
    // Verify the staged copy before it becomes the installed file.
    if let Err(err) = verify_file(&temp, expected_sha256) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }

    let backup = if dest.exists() {
        let backup = sibling_with_suffix(dest, ".pdm-bak");
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(dest, &backup)?;
        Some(backup)
    } else {
        None
    };
    if let Err(err) = std::fs::rename(&temp, dest) {
        let _ = std::fs::remove_file(&temp);
        if let Some(backup) = &backup {
            let _ = std::fs::rename(backup, dest);
        }
        return Err(err.into());
    }

    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(dest) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(permissions.mode() | 0o755);
            let _ = std::fs::set_permissions(dest, permissions);
        }
    }
    #[cfg(not(unix))]
    let _ = executable;

    journal.push(JournalEntry {
        dest: dest.to_path_buf(),
        backup,
    });
    Ok(())
}

/// Remove exactly the recorded files under `target_dir`, then prune any
/// directories they leave empty (never above `target_dir` itself). Returns
/// the paths that could not be removed, if any.
pub fn uninstall(record: &InstallRecord, target_dir: &Path) -> Result<Vec<PathBuf>> {
    let root = absolutize(target_dir);
    let mut failed = Vec::new();
    for file in &record.files {
        let absolute = absolutize(file);
        if !absolute.starts_with(&root) {
            failed.push(file.clone());
            continue;
        }
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                failed.push(file.clone());
                continue;
            }
        }
        let mut dir = file.parent().map(|p| absolutize(p));
        while let Some(current) = dir {
            if current == root || !current.starts_with(&root) {
                break;
            }
            match std::fs::remove_dir(&current) {
                Ok(()) => dir = current.parent().map(|p| absolutize(p)),
                Err(_) => break,
            }
        }
    }
    Ok(failed)
}

fn absolutize(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256_bytes;
    use crate::manifest::{FileEntry, Manifest};
    use std::io::Write as _;

    fn stage_with(files: &[(&str, &[u8])]) -> (tempfile::TempDir, Manifest) {
        let stage = tempfile::tempdir().expect("stage");
        let mut manifest = Manifest::new("PDM", "0.0.0-test", "test-os", "x86_64");
        for (path, contents) in files {
            let full = stage.path().join(path);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).expect("mkdir");
            }
            std::fs::write(&full, contents).expect("write fixture");
            manifest.files.push(FileEntry {
                path: path.to_string(),
                sha256: sha256_bytes(contents),
                size: contents.len() as u64,
                executable: path.ends_with("pdm"),
            });
        }
        manifest.validate().expect("manifest valid");
        (stage, manifest)
    }

    #[test]
    fn manifest_rejects_unsafe_paths_and_duplicates() {
        let mut manifest = Manifest::new("PDM", "1", "windows", "x86_64");
        let entry = |path: &str| FileEntry {
            path: path.to_string(),
            sha256: "0".repeat(64),
            size: 1,
            executable: false,
        };
        for bad in [
            "../evil",
            "/abs/path",
            "C:/evil",
            "a\\b",
            "a/../b",
            "a//b",
            "",
        ] {
            manifest.files = vec![entry(bad)];
            assert!(manifest.validate().is_err(), "should reject {bad:?}");
        }
        manifest.files = vec![entry("ok/file.txt"), entry("ok/file.txt")];
        assert!(manifest.validate().is_err(), "duplicates rejected");
        manifest.files = vec![entry("ok/file.txt")];
        manifest.files[0].sha256 = "xyz".to_string();
        assert!(manifest.validate().is_err(), "bad sha rejected");
    }

    #[test]
    fn apply_installs_and_uninstall_removes_only_recorded_files() {
        let (stage, manifest) = stage_with(&[("pdm", b"binary"), ("share/doc.txt", b"docs")]);
        let target = tempfile::tempdir().expect("target");
        // Unrelated pre-existing file must survive install and uninstall.
        std::fs::write(target.path().join("keep.txt"), b"keep").expect("keep");
        let plan = InstallPlan::build(&manifest, stage.path(), target.path()).expect("plan");
        assert_eq!(plan.total_bytes(), 10);

        let record = apply(&plan, false).expect("apply");
        assert_eq!(std::fs::read(target.path().join("pdm")).unwrap(), b"binary");
        assert_eq!(
            std::fs::read(target.path().join("share/doc.txt")).unwrap(),
            b"docs"
        );

        let failed = uninstall(&record, target.path()).expect("uninstall");
        assert!(failed.is_empty());
        assert!(!target.path().join("pdm").exists());
        assert!(!target.path().join("share").exists(), "empty dirs pruned");
        assert_eq!(
            std::fs::read(target.path().join("keep.txt")).unwrap(),
            b"keep"
        );
    }

    #[test]
    fn tampered_source_rolls_back() {
        let (stage, manifest) = stage_with(&[("a.txt", b"good"), ("b.txt", b"good-b")]);
        let target = tempfile::tempdir().expect("target");
        std::fs::write(target.path().join("a.txt"), b"previous").expect("previous");
        // Tamper with the second staged file after manifest generation.
        std::fs::write(stage.path().join("b.txt"), b"tampered!").expect("tamper");

        let plan = InstallPlan::build(&manifest, stage.path(), target.path()).expect("plan");
        let err = apply(&plan, true).expect_err("hash mismatch must fail");
        assert!(
            matches!(err, InstallerError::HashMismatch { .. }),
            "{err:?}"
        );
        // Rollback: the pre-existing file is restored, nothing half-installed.
        assert_eq!(
            std::fs::read(target.path().join("a.txt")).unwrap(),
            b"previous"
        );
        assert!(!target.path().join("b.txt").exists());
    }

    #[test]
    fn cancel_mid_apply_rolls_back() {
        let (stage, manifest) =
            stage_with(&[("a.txt", b"one"), ("b.txt", b"two"), ("c.txt", b"three")]);
        let target = tempfile::tempdir().expect("target");
        std::fs::write(target.path().join("a.txt"), b"previous").expect("previous");
        let plan = InstallPlan::build(&manifest, stage.path(), target.path()).expect("plan");
        // Cancel after the first file lands.
        let err = apply_with_progress(&plan, true, &mut |completed, _total| completed < 1)
            .expect_err("cancel must abort");
        assert!(matches!(err, InstallerError::Cancelled), "{err:?}");
        assert_eq!(
            std::fs::read(target.path().join("a.txt")).unwrap(),
            b"previous"
        );
        assert!(!target.path().join("b.txt").exists());
        assert!(!target.path().join("c.txt").exists());
    }

    #[test]
    fn apply_refuses_overwrite_when_not_allowed() {
        let (stage, manifest) = stage_with(&[("a.txt", b"new")]);
        let target = tempfile::tempdir().expect("target");
        std::fs::write(target.path().join("a.txt"), b"old").expect("old");
        let plan = InstallPlan::build(&manifest, stage.path(), target.path()).expect("plan");
        let err = apply(&plan, false).expect_err("must refuse overwrite");
        assert!(matches!(err, InstallerError::AlreadyExists(_)), "{err:?}");
        assert_eq!(std::fs::read(target.path().join("a.txt")).unwrap(), b"old");
        // Silence the unused-import warning path for Write in non-test builds.
        let _ = std::io::stdout().flush();
    }
}
