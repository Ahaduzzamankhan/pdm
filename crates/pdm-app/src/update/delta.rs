//! Delta bundles: changed portable files only, verified before extraction;
//! any failure falls back to the full setup download.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::Deserialize;

use super::manifest::ReleaseManifest;
use super::{Result, UpdateError, UpdateInfo, current_version, downloader, verifier};

#[derive(Debug, Clone, Deserialize)]
pub struct DeltaManifest {
    pub base_version: String,
    pub target_version: String,
    #[serde(default)]
    pub files: Vec<DeltaFile>,
    #[serde(default)]
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeltaFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// Portable relative path only: no absolute, drive, backslash, or traversal.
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

pub fn safe_join(base: &Path, relative: &str) -> Option<PathBuf> {
    if !is_safe_relative_path(relative) {
        return None;
    }
    let mut joined = base.to_path_buf();
    for component in relative.split('/') {
        joined.push(component);
    }
    Some(joined)
}

/// Pure gate: versions match, paths safe, hashes well-formed, no duplicates.
pub fn validate_delta(manifest: &DeltaManifest, target_version: &str) -> bool {
    if manifest.base_version != current_version()
        || manifest.target_version != target_version
        || manifest.files.is_empty()
        || manifest.files.len() > 512
        || manifest.removed.len() > 512
    {
        return false;
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for file in &manifest.files {
        if !is_safe_relative_path(&file.path)
            || !seen.insert(file.path.as_str())
            || file.sha256.len() != 64
            || !file.sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return false;
        }
    }
    manifest
        .removed
        .iter()
        .all(|path| is_safe_relative_path(path))
}

/// Directory delta entries are relative to (the `.app` root on macOS).
pub fn install_dir_for_delta(exe: &Path) -> PathBuf {
    let Some(parent) = exe.parent() else {
        return PathBuf::from(".");
    };
    let is_macos_bin = parent
        .file_name()
        .map(|name| name.to_string_lossy() == "MacOS")
        .unwrap_or(false);
    if is_macos_bin
        && let Some(contents) = parent.parent()
        && contents
            .file_name()
            .map(|name| name.to_string_lossy() == "Contents")
            .unwrap_or(false)
        && let Some(app) = contents.parent()
    {
        return app.to_path_buf();
    }
    parent.to_path_buf()
}

fn install_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".pdm-delta-probe-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn launch_installed_app(install_dir: &Path) {
    for relative in ["pdm.exe", "pdm", "Contents/MacOS/pdm"] {
        let exe = install_dir.join(relative);
        if exe.is_file() {
            let _ = std::process::Command::new(exe).spawn();
            return;
        }
    }
}

fn delta_pid_alive(pid: i32) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .creation_flags(0x0800_0000)
            .output();
        match output {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .any(|token| token == pid.to_string()),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

fn swap_delta_file(src: &Path, dest: &Path) -> Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| UpdateError::Install("delta destination has no parent".to_string()))?;
    std::fs::create_dir_all(parent)?;
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp = parent.join(format!(".pdm-delta-tmp-{}-{file_name}", std::process::id()));
    let backup = parent.join(format!(".pdm-delta-bak-{}-{file_name}", std::process::id()));
    std::fs::copy(src, &tmp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if file_name.starts_with("pdm") {
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _ = std::fs::remove_file(&backup);
    let had_existing = dest.exists();
    if had_existing {
        std::fs::rename(dest, &backup).map_err(|err| {
            let _ = std::fs::remove_file(&tmp);
            UpdateError::Install(format!("delta move current {}: {err}", dest.display()))
        })?;
    }
    match std::fs::rename(&tmp, dest) {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(err) => {
            if had_existing {
                let _ = std::fs::rename(&backup, dest);
            }
            let _ = std::fs::remove_file(&tmp);
            Err(UpdateError::Install(format!(
                "delta install {}: {err}",
                dest.display()
            )))
        }
    }
}

/// Verify every file first, then swap them in and apply removals.
pub fn apply_delta_files(delta_dir: &Path, install_dir: &Path) -> Result<()> {
    let raw = std::fs::read(delta_dir.join("delta-manifest.json"))?;
    let manifest: DeltaManifest = serde_json::from_slice(&raw)
        .map_err(|err| UpdateError::InvalidManifest(format!("delta manifest: {err}")))?;
    if manifest.files.is_empty() || manifest.files.len() > 512 || manifest.removed.len() > 512 {
        return Err(UpdateError::InvalidManifest(
            "delta manifest rejected: bad entry count".to_string(),
        ));
    }
    for file in &manifest.files {
        if !is_safe_relative_path(&file.path)
            || file.sha256.len() != 64
            || !file.sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(UpdateError::InvalidManifest(format!(
                "unsafe delta entry: {}",
                file.path
            )));
        }
        let src = safe_join(delta_dir, &file.path)
            .ok_or_else(|| UpdateError::InvalidManifest("unsafe delta path".to_string()))?;
        if std::fs::metadata(&src).ok().map(|meta| meta.len()) != Some(file.size) {
            return Err(UpdateError::InvalidManifest(format!(
                "delta size mismatch: {}",
                file.path
            )));
        }
        verifier::verify_sha256(&src, &file.sha256)?;
    }
    for file in &manifest.files {
        let src = safe_join(delta_dir, &file.path)
            .ok_or_else(|| UpdateError::InvalidManifest("unsafe delta path".to_string()))?;
        let dest = safe_join(install_dir, &file.path)
            .ok_or_else(|| UpdateError::InvalidManifest("unsafe delta path".to_string()))?;
        swap_delta_file(&src, &dest)?;
    }
    for removed in &manifest.removed {
        if !is_safe_relative_path(removed) {
            return Err(UpdateError::InvalidManifest(format!(
                "unsafe delta removal: {removed}"
            )));
        }
        if let Some(path) = safe_join(install_dir, removed) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

/// `--apply-delta` helper mode: wait for app exit, apply, relaunch, exit code.
pub fn run_apply_delta_mode() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        args.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| pair[1].clone())
    };
    let (Some(delta_dir), Some(install_dir)) = (value("--delta-dir"), value("--install-dir"))
    else {
        return 2;
    };
    if let Some(pid) = value("--pid").and_then(|text| text.parse::<i32>().ok()) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while delta_pid_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if delta_pid_alive(pid) {
            return 1;
        }
    }
    let delta_path = Path::new(&delta_dir);
    let install_path = Path::new(&install_dir);
    match apply_delta_files(delta_path, install_path) {
        Ok(()) => {
            launch_installed_app(install_path);
            0
        }
        Err(err) => {
            let _ = std::fs::write(delta_path.join("apply-error.txt"), err.to_string());
            1
        }
    }
}

/// Try the delta bundle; `Ok(None)` means caller falls back to full setup.
pub async fn try_download_delta<F>(
    info: &UpdateInfo,
    manifest: &ReleaseManifest,
    dest_dir: &Path,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<Option<PathBuf>>
where
    F: FnMut(u64, u64),
{
    let Some(delta) = &info.delta_asset else {
        return Ok(None);
    };
    let Ok(exe) = std::env::current_exe() else {
        return Ok(None);
    };
    if !install_dir_writable(&install_dir_for_delta(&exe)) {
        return Ok(None);
    }
    let zip_path = dest_dir.join(&delta.name);
    match downloader::download(
        &delta.download_url,
        &zip_path,
        delta.size,
        cancel,
        on_progress,
    )
    .await
    {
        Ok(path) => path,
        Err(UpdateError::Cancelled) => return Err(UpdateError::Cancelled),
        Err(err) => {
            tracing::warn!(error = %err, "delta download failed; using full setup");
            return Ok(None);
        }
    };
    if verifier::verify_sha256(&zip_path, &delta.sha256).is_err()
        || verifier::verify_signature(manifest).is_err()
    {
        tracing::warn!("delta verification failed; using full setup");
        return Ok(None);
    }
    let extracted = dest_dir.join("delta-extracted");
    match extract_delta(&zip_path, &extracted, &info.version) {
        Ok(()) => Ok(Some(extracted)),
        Err(err) => {
            tracing::warn!(error = %err, "delta extraction failed; using full setup");
            Ok(None)
        }
    }
}

fn extract_delta(zip_path: &Path, out_dir: &Path, target_version: &str) -> Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|err| UpdateError::InvalidManifest(format!("delta zip: {err}")))?;
    if zip.len() > 1024 {
        return Err(UpdateError::InvalidManifest(
            "delta zip has too many entries".to_string(),
        ));
    }
    let manifest_bytes = {
        let mut entry = zip
            .by_name("delta-manifest.json")
            .map_err(|err| UpdateError::InvalidManifest(format!("delta manifest: {err}")))?;
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|err| UpdateError::InvalidManifest(format!("delta manifest: {err}")))?;
        buf
    };
    let manifest: DeltaManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|err| UpdateError::InvalidManifest(format!("delta manifest: {err}")))?;
    if !validate_delta(&manifest, target_version) {
        return Err(UpdateError::InvalidManifest(
            "delta manifest rejected".to_string(),
        ));
    }
    let _ = std::fs::remove_dir_all(out_dir);
    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("delta-manifest.json"), &manifest_bytes)?;
    let mut total: u64 = 0;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|err| UpdateError::InvalidManifest(format!("delta zip: {err}")))?;
        let name = entry
            .name()
            .map_err(|err| UpdateError::InvalidManifest(format!("delta zip: {err}")))?
            .into_owned();
        if name == "delta-manifest.json" || entry.is_dir() {
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > 1_000_000_000 {
            return Err(UpdateError::InvalidManifest(
                "delta zip expands too large".to_string(),
            ));
        }
        let dest = safe_join(out_dir, &name)
            .ok_or_else(|| UpdateError::InvalidManifest(format!("unsafe delta entry: {name}")))?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    for file in &manifest.files {
        let path = safe_join(out_dir, &file.path)
            .ok_or_else(|| UpdateError::InvalidManifest("unsafe delta path".to_string()))?;
        if std::fs::metadata(&path).ok().map(|meta| meta.len()) != Some(file.size) {
            return Err(UpdateError::InvalidManifest(format!(
                "delta size mismatch: {}",
                file.path
            )));
        }
        verifier::verify_sha256(&path, &file.sha256)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(target: &str) -> DeltaManifest {
        DeltaManifest {
            base_version: current_version().to_string(),
            target_version: target.to_string(),
            files: vec![DeltaFile {
                path: "pdm.exe".to_string(),
                sha256: "a".repeat(64),
                size: 10,
            }],
            removed: vec!["old.txt".to_string()],
        }
    }

    #[test]
    fn delta_validation_gates() {
        assert!(validate_delta(&sample("9.9.9"), "9.9.9"));
        assert!(!validate_delta(&sample("9.9.9"), "8.8.8"));
        let mut wrong_base = sample("9.9.9");
        wrong_base.base_version = "0.0.1".to_string();
        assert!(!validate_delta(&wrong_base, "9.9.9"));
        for bad in ["../evil", "/abs", "a\\b", "C:/evil", "a//b", "./x"] {
            assert!(!is_safe_relative_path(bad), "{bad}");
        }
        assert!(is_safe_relative_path("sub/dir/file.bin"));
        assert!(safe_join(Path::new("base"), "a/b.bin").is_some());
        assert!(safe_join(Path::new("base"), "../x").is_none());
    }

    #[test]
    fn install_dir_mac_bundle_root() {
        let mac = install_dir_for_delta(Path::new("/Applications/PDM.app/Contents/MacOS/pdm"));
        assert!(mac.ends_with("PDM.app"), "{}", mac.display());
        let plain = install_dir_for_delta(Path::new("/opt/pdm/pdm"));
        assert!(plain.ends_with("pdm"), "{}", plain.display());
    }
}
