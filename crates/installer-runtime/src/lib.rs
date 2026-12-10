//! Installer runtime: apply a verified manifest into a target directory,
//! register platform integration (shortcuts/uninstaller), write the
//! uninstall record, and reverse all of it on uninstall.
//!
//! User data (the app-data directory with `pdm.db`, settings and history)
//! is never touched by install/uninstall. Deleting user data is a separate
//! explicit step: `uninstall_from_record` only removes a data directory
//! when the caller passes it via `delete_user_data` (UI checkbox / CLI
//! `--delete-user-data` flag).

pub mod embedded;

pub use embedded::{embedded_payload_entries, extract_embedded_payload};

use std::path::{Path, PathBuf};

use installer_core::{InstallerError, Manifest};
use installer_platform::{current as current_platform, ShortcutOpts};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Core(#[from] InstallerError),
    #[error(transparent)]
    Platform(#[from] installer_platform::PlatformError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

pub type Result<T> = std::result::Result<T, RuntimeError>;

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub overwrite: bool,
    pub shortcuts: bool,
    pub desktop_shortcut: bool,
    pub register_uninstaller: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            overwrite: true,
            shortcuts: true,
            desktop_shortcut: false,
            register_uninstaller: true,
        }
    }
}

/// Uninstall record persisted inside the install directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeRecord {
    pub target_dir: PathBuf,
    pub files: Vec<PathBuf>,
    pub shortcuts: Vec<PathBuf>,
    pub version: String,
}

impl RuntimeRecord {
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

#[derive(Debug, Clone)]
pub struct RuntimeInstall {
    pub record_file: PathBuf,
    pub files: Vec<PathBuf>,
    pub shortcuts: Vec<PathBuf>,
}

fn installed_main_exe(target_dir: &Path, files: &[PathBuf]) -> PathBuf {
    for candidate in files {
        if let Some(name) = candidate.file_name().and_then(|n| n.to_str()) {
            if name.eq_ignore_ascii_case("pdm.exe") || name == "pdm" {
                return candidate.clone();
            }
        }
    }
    if cfg!(windows) {
        target_dir.join("pdm.exe")
    } else {
        target_dir.join("pdm")
    }
}

/// Install from a manifest + payload directory into `target_dir`.
/// `on_step(completed, total)` returning `false` cancels (full rollback).
pub fn install_from_manifest(
    manifest_path: &Path,
    payload_dir: &Path,
    target_dir: &Path,
    opts: &InstallOptions,
    on_step: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<RuntimeInstall> {
    let manifest = Manifest::load(manifest_path)?;
    let plan = installer_core::InstallPlan::build(&manifest, payload_dir, target_dir)?;
    let installed = installer_core::apply_with_progress(&plan, opts.overwrite, on_step)?;

    let exe = installed_main_exe(target_dir, &installed.files);
    let platform = current_platform();
    let mut shortcuts: Vec<PathBuf> = Vec::new();
    if opts.shortcuts {
        let shortcut_opts = ShortcutOpts {
            exe: exe.clone(),
            working_dir: Some(target_dir.to_path_buf()),
            icon: Some(exe.clone()),
            ..Default::default()
        };
        match platform.install_shortcuts(&shortcut_opts, opts.desktop_shortcut) {
            Ok(created) => shortcuts = created,
            Err(err) => {
                // Roll the whole install back rather than leave a
                // half-integrated program behind.
                let _ = installer_core::uninstall(&installed, target_dir);
                return Err(err.into());
            }
        }
    }

    let record_file = target_dir.join("uninstall-record.json");
    let record = RuntimeRecord {
        target_dir: target_dir.to_path_buf(),
        files: installed.files.clone(),
        shortcuts: shortcuts.clone(),
        version: manifest.version.clone(),
    };
    if let Err(err) = record.save(&record_file) {
        let _ = platform.remove_shortcuts(&shortcuts);
        let _ = installer_core::uninstall(&installed, target_dir);
        return Err(err);
    }

    if opts.register_uninstaller {
        let cmd = format!(
            "\"{}\" uninstall --record \"{}\" --dir \"{}\"",
            std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "pdm-installer".to_string()),
            record_file.display(),
            target_dir.display()
        );
        // Registration failure (e.g. restricted policy) does not fail the
        // install; the record file still drives manual uninstall.
        if let Err(err) = platform.register_uninstaller(target_dir, &cmd, &manifest.version) {
            eprintln!("warning: could not register uninstaller: {err}");
        }
    }

    Ok(RuntimeInstall {
        record_file,
        files: installed.files,
        shortcuts,
    })
}

/// Uninstall exactly what `install_from_manifest` recorded. User data is
/// removed only when `delete_user_data` explicitly names a directory.
pub fn uninstall_from_record(
    record_path: &Path,
    delete_user_data: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let record = RuntimeRecord::load(record_path)?;
    let platform = current_platform();
    platform.remove_shortcuts(&record.shortcuts)?;
    let core_record = installer_core::InstallRecord {
        files: record.files.clone(),
    };
    let failed = installer_core::uninstall(&core_record, &record.target_dir)?;
    let _ = platform.unregister_uninstaller();
    let _ = std::fs::remove_file(record_path);
    if let Some(data_dir) = delete_user_data {
        std::fs::remove_dir_all(data_dir)?;
    }
    Ok(failed)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

/// CLI entry shared by the `pdm-installer` binary and the GPUI installer's
/// silent mode. Returns the process exit code.
pub fn run_cli(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("online") => cli_online(&args[1..]),
        Some("install") => cli_install(&args[1..]),
        Some("uninstall") => cli_uninstall(&args[1..]),
        Some("verify") => cli_verify(&args[1..]),
        _ => {
            eprintln!("usage: pdm-installer <install|uninstall|verify> [options]");
            eprintln!("  install   --manifest <m.json> --payload <dir> --dir <target> [--no-overwrite] [--no-shortcuts] [--desktop] [--no-register]");
            eprintln!("  uninstall --record <uninstall-record.json> [--delete-user-data <dir>]");
            eprintln!("  verify    --manifest <m.json> --stage <dir>");
            2
        }
    }
}

/// Online install (Windows setup flow): download the release manifest,
/// checksums and portable payload zip for `version`, verify the zip hash,
/// extract, then install. Progress callbacks report download bytes first
/// (`on_download`), then installed files (`on_step`).
pub fn install_online(
    version: &str,
    target_dir: &Path,
    opts: &InstallOptions,
    cancel: &std::sync::atomic::AtomicBool,
    on_download: &mut dyn FnMut(u64, u64) -> bool,
    on_step: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<RuntimeInstall> {
    if std::env::consts::OS != "windows" {
        return Err(RuntimeError::InvalidInput(
            "online installer is currently Windows-only; use the portable archive for this platform"
                .to_string(),
        ));
    }
    let work = std::env::temp_dir().join(format!("pdm-installer-online-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let manifest_bytes = embedded::http_get_bytes(&embedded::installer_manifest_url(version))?;
    let manifest_path = work.join("installer-manifest.json");
    std::fs::write(&manifest_path, &manifest_bytes)?;
    let zip_name = embedded::payload_zip_name(version);
    let expected = embedded::http_get_bytes(&embedded::checksums_url(version))
        .ok()
        .and_then(|bytes| {
            let text = String::from_utf8_lossy(&bytes);
            text.lines().find_map(|line| {
                let mut parts = line.split_whitespace();
                let hash = parts.next()?;
                let name = parts.next()?;
                if name.trim_start_matches('*') == zip_name && hash.len() == 64 {
                    Some(hash.to_string())
                } else {
                    None
                }
            })
        });
    let zip_path = work.join(&zip_name);
    embedded::download_payload_zip(
        &embedded::payload_zip_url(version),
        &zip_path,
        expected.as_deref(),
        cancel,
        on_download,
    )?;
    let payload_dir = work.join("payload");
    embedded::extract_zip(&zip_path, &payload_dir)?;
    install_from_manifest(&manifest_path, &payload_dir, target_dir, opts, on_step)
}

fn cli_install(args: &[String]) -> i32 {
    let (Some(manifest), Some(payload), Some(dir)) = (
        flag(args, "--manifest"),
        flag(args, "--payload").or_else(|| flag(args, "--stage")),
        flag(args, "--dir"),
    ) else {
        eprintln!("install: --manifest, --payload and --dir are required");
        return 2;
    };
    let opts = InstallOptions {
        overwrite: !has_flag(args, "--no-overwrite"),
        shortcuts: !has_flag(args, "--no-shortcuts"),
        desktop_shortcut: has_flag(args, "--desktop"),
        register_uninstaller: !has_flag(args, "--no-register"),
    };
    let mut last = 0usize;
    let result = install_from_manifest(
        Path::new(&manifest),
        Path::new(&payload),
        Path::new(&dir),
        &opts,
        &mut |completed, total| {
            if completed != last {
                println!("progress {completed}/{total}");
                last = completed;
            }
            true
        },
    );
    match result {
        Ok(installed) => {
            println!("installed to {}", dir);
            println!("uninstall record: {}", installed.record_file.display());
            0
        }
        Err(err) => {
            eprintln!("installation failed: {err}");
            1
        }
    }
}

fn cli_online(args: &[String]) -> i32 {
    let Some(dir) = flag(args, "--dir") else {
        eprintln!("online: --dir is required");
        return 2;
    };
    let version = flag(args, "--version").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let opts = InstallOptions {
        overwrite: !has_flag(args, "--no-overwrite"),
        shortcuts: !has_flag(args, "--no-shortcuts"),
        desktop_shortcut: has_flag(args, "--desktop"),
        register_uninstaller: !has_flag(args, "--no-register"),
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut last = 0u64;
    let result = install_online(
        &version,
        Path::new(&dir),
        &opts,
        &cancel,
        &mut |done, total| {
            if done != last {
                println!("download {done}/{total}");
                last = done;
            }
            true
        },
        &mut |completed, total| {
            println!("progress {completed}/{total}");
            true
        },
    );
    match result {
        Ok(installed) => {
            println!("installed to {dir}");
            println!("uninstall record: {}", installed.record_file.display());
            0
        }
        Err(err) => {
            eprintln!("online installation failed: {err}");
            1
        }
    }
}

fn cli_uninstall(args: &[String]) -> i32 {
    let Some(record) = flag(args, "--record") else {
        eprintln!("uninstall: --record is required");
        return 2;
    };
    let delete_data = flag(args, "--delete-user-data").map(PathBuf::from);
    match uninstall_from_record(Path::new(&record), delete_data.as_deref()) {
        Ok(failed) if failed.is_empty() => {
            println!("uninstalled");
            0
        }
        Ok(failed) => {
            eprintln!("some files could not be removed: {failed:?}");
            1
        }
        Err(err) => {
            eprintln!("uninstall failed: {err}");
            1
        }
    }
}

fn cli_verify(args: &[String]) -> i32 {
    let (Some(manifest), Some(stage)) = (flag(args, "--manifest"), flag(args, "--stage")) else {
        eprintln!("verify: --manifest and --stage are required");
        return 2;
    };
    let manifest = match Manifest::load(Path::new(&manifest)) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("failed to load manifest: {err}");
            return 1;
        }
    };
    let stage_path = PathBuf::from(&stage);
    let mut failures = 0usize;
    for entry in &manifest.files {
        let full = installer_core::join_relative(&stage_path, &entry.path);
        if !full.is_file() {
            eprintln!("missing: {}", entry.path);
            failures += 1;
        } else if let Err(err) = installer_core::verify_file(&full, &entry.sha256) {
            eprintln!("mismatch: {err}");
            failures += 1;
        }
    }
    if failures == 0 {
        println!("verified {} files OK", manifest.files.len());
        0
    } else {
        eprintln!("{failures} file(s) failed verification");
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use installer_core::{sha256_bytes, FileEntry, Manifest};
    use std::io::Write as _;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let stage = tempfile::tempdir().expect("stage");
        let mut manifest = Manifest::new("PDM", "0.0.0-test", "test", "x86_64");
        for (path, contents) in [("pdm", b"binary" as &[u8]), ("share/doc.txt", b"docs")] {
            let full = stage.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, contents).unwrap();
            manifest.files.push(FileEntry {
                path: path.to_string(),
                sha256: sha256_bytes(contents),
                size: contents.len() as u64,
                executable: path == "pdm",
            });
        }
        let manifest_path = stage.path().join("installer-manifest.json");
        manifest.save(&manifest_path).expect("save manifest");
        // The manifest itself is not payload; build the plan will ignore it
        // because it is not listed in the manifest.
        (stage, manifest_path)
    }

    #[test]
    fn install_then_uninstall_preserves_user_data_by_default() {
        let (stage, manifest_path) = fixture();
        let target = tempfile::tempdir().expect("target");
        let user_data = tempfile::tempdir().expect("user data");
        std::fs::write(user_data.path().join("pdm.db"), b"history").unwrap();
        let opts = InstallOptions {
            shortcuts: false,
            register_uninstaller: false,
            ..Default::default()
        };
        let installed = install_from_manifest(
            &manifest_path,
            stage.path(),
            target.path(),
            &opts,
            &mut |_, _| true,
        )
        .expect("install");
        assert!(installed.record_file.exists());
        assert_eq!(std::fs::read(target.path().join("pdm")).unwrap(), b"binary");

        let failed = uninstall_from_record(&installed.record_file, None).expect("uninstall");
        assert!(failed.is_empty());
        assert!(!target.path().join("pdm").exists());
        assert!(
            user_data.path().join("pdm.db").exists(),
            "user data preserved"
        );

        // Explicit consent path removes the named data directory.
        let stage2 = fixture();
        let target2 = tempfile::tempdir().expect("target2");
        let installed2 = install_from_manifest(
            &manifest_path,
            stage2.0.path(),
            target2.path(),
            &opts,
            &mut |_, _| true,
        )
        .expect("reinstall");
        uninstall_from_record(&installed2.record_file, Some(user_data.path())).expect("uninstall2");
        assert!(!user_data.path().exists(), "explicit data removal happened");
        let _ = std::io::stdout().flush();
    }
}
