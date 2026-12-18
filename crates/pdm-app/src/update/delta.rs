//! Windows delta bundles: changed portable files only, verified before
//! extraction; any failure falls back to the full setup download.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::Deserialize;

use super::manifest::ReleaseManifest;
use super::{
    Result, UpdateError, UpdateInfo, current_os_arch, current_version, downloader, verifier,
};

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
    let (os, _) = current_os_arch();
    if os != "windows" {
        return Ok(None);
    }
    let Ok(exe) = std::env::current_exe() else {
        return Ok(None);
    };
    let Some(exe_dir) = exe.parent() else {
        return Ok(None);
    };
    if !exe_dir.join("pdm-cli.exe").is_file() {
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
        if std::fs::metadata(&path).map(|meta| meta.len()) != Some(file.size) {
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
}
