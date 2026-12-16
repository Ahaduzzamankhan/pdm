//! Payload blob parsing (build.rs format: name_len/name/orig_len/comp_len/
//! zlib per entry); empty blob = dev build.

use std::io::Read as _;
use std::path::PathBuf;

/// Bounded entry size; payloads are binaries, not media.
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

pub fn embedded_payload_entries(blob: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= blob.len() {
        let name_len = u32::from_le_bytes(blob[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        let Some(name_end) = pos
            .checked_add(name_len)
            .and_then(|end| end.checked_add(16))
        else {
            return Vec::new();
        };
        if name_end > blob.len() {
            return Vec::new();
        }
        let name = String::from_utf8_lossy(&blob[pos..pos + name_len]).into_owned();
        pos += name_len;
        let orig_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap());
        if orig_len > MAX_ENTRY_BYTES {
            return Vec::new();
        }
        pos += 8;
        let comp_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        let Some(comp_end) = pos.checked_add(comp_len) else {
            return Vec::new();
        };
        if comp_end > blob.len() {
            return Vec::new();
        }
        let comp = &blob[pos..pos + comp_len];
        pos = comp_end;
        let mut data = Vec::new();
        if data.try_reserve_exact(orig_len as usize).is_err() {
            return Vec::new();
        }
        let mut decoder = flate2::read::ZlibDecoder::new(comp).take(orig_len + 1);
        if decoder.read_to_end(&mut data).is_err() {
            return Vec::new();
        }
        if data.len() as u64 != orig_len {
            return Vec::new();
        }
        out.push((name, data));
    }
    out
}

/// Extract entries to a temp staging dir and build its manifest.
/// Returns (staging dir, manifest path, manifest).
pub fn extract_embedded_payload(
    entries: &[(String, Vec<u8>)],
) -> Option<(PathBuf, PathBuf, installer_core::Manifest)> {
    if entries.is_empty() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("pdm-setup-payload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let mut manifest = installer_core::Manifest::new(
        "PDM",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    for (name, data) in entries {
        if !installer_core::manifest::is_safe_relative_path(name) {
            continue;
        }
        let dest = installer_core::join_relative(&dir, name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).ok()?;
        }
        std::fs::write(&dest, data).ok()?;
        let base = name.rsplit('/').next().unwrap_or(name);
        manifest.files.push(installer_core::FileEntry {
            path: name.clone(),
            sha256: installer_core::sha256_bytes(data),
            size: data.len() as u64,
            executable: matches!(
                base,
                "pdm"
                    | "pdm.exe"
                    | "pdm-native-host"
                    | "pdm-native-host.exe"
                    | "pdm-installer"
                    | "pdm-installer.exe"
                    | "pdm-installer-ui"
                    | "pdm-installer-ui.exe"
            ),
        });
    }
    if manifest.files.is_empty() {
        return None;
    }
    let manifest_path = dir.join("installer-manifest.json");
    manifest.save(&manifest_path).ok()?;
    Some((dir, manifest_path, manifest))
}

/// Portable payload zip asset name for a release version (Windows).
pub fn payload_zip_name(version: &str) -> String {
    format!("pdm-{version}-windows-x86_64-portable.zip")
}

pub fn payload_zip_url(version: &str) -> String {
    format!(
        "https://github.com/Ahaduzzamankhan/pdm/releases/download/v{version}/{}",
        payload_zip_name(version)
    )
}

pub fn installer_manifest_url(version: &str) -> String {
    format!(
        "https://github.com/Ahaduzzamankhan/pdm/releases/download/v{version}/pdm-installer-manifest-windows-x86_64.json"
    )
}

pub fn checksums_url(version: &str) -> String {
    format!("https://github.com/Ahaduzzamankhan/pdm/releases/download/v{version}/checksums.txt")
}

fn http_client() -> Result<reqwest::blocking::Client, crate::RuntimeError> {
    reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .redirect(pdm_network::redirect_policy(10))
        .build()
        .map_err(|err| {
            crate::RuntimeError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                err.to_string(),
            ))
        })
}

/// Cap for small text responses (manifests, checksums).
const MAX_SMALL_RESPONSE: usize = 64 * 1024 * 1024;

pub fn http_get_bytes(url: &str) -> Result<Vec<u8>, crate::RuntimeError> {
    let mut response = http_client()?
        .get(url)
        .send()
        .map_err(|err| crate::RuntimeError::InvalidInput(format!("download failed: {err}")))?;
    if !response.status().is_success() {
        return Err(crate::RuntimeError::InvalidInput(format!(
            "download failed: HTTP {}",
            response.status()
        )));
    }
    let mut out = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = response.read(&mut buffer).map_err(|err| {
            crate::RuntimeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, err))
        })?;
        if read == 0 {
            break;
        }
        if out.len() + read > MAX_SMALL_RESPONSE {
            return Err(crate::RuntimeError::InvalidInput(
                "download failed: response too large".to_string(),
            ));
        }
        out.extend_from_slice(&buffer[..read]);
    }
    Ok(out)
}

/// Download `url` to `dest` with progress + cancellation; optionally verify
/// the SHA-256 of the finished file.
pub fn download_payload_zip(
    url: &str,
    dest: &std::path::Path,
    expected_sha256: Option<&str>,
    cancel: &std::sync::atomic::AtomicBool,
    on_progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<(), crate::RuntimeError> {
    use std::io::Read as _;
    let mut response = http_client()?
        .get(url)
        .send()
        .map_err(|err| crate::RuntimeError::InvalidInput(format!("download failed: {err}")))?;
    if !response.status().is_success() {
        return Err(crate::RuntimeError::InvalidInput(format!(
            "download failed: HTTP {}",
            response.status()
        )));
    }
    let total = response.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest)?;
    let mut downloaded: u64 = 0;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = std::fs::remove_file(dest);
            return Err(installer_core::InstallerError::Cancelled.into());
        }
        let read = response.read(&mut buffer).map_err(|err| {
            crate::RuntimeError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, err))
        })?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        downloaded += read as u64;
        if !on_progress(downloaded, total) {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err(installer_core::InstallerError::Cancelled.into());
        }
    }
    drop(file);
    if let Some(expected) = expected_sha256 {
        installer_core::verify_file(dest, expected)?;
    }
    Ok(())
}

use std::io::Write as _;

/// Extract a zip archive (stored/deflated entries) under `out_dir`,
/// skipping unsafe entry names.
pub fn extract_zip(
    zip_path: &std::path::Path,
    out_dir: &std::path::Path,
) -> Result<(), crate::RuntimeError> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| crate::RuntimeError::InvalidInput(format!("bad payload zip: {err}")))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| crate::RuntimeError::InvalidInput(format!("bad payload zip: {err}")))?;
        let name = entry
            .name()
            .map_err(|err| crate::RuntimeError::InvalidInput(format!("bad payload zip: {err}")))?
            .to_string();
        if !installer_core::manifest::is_safe_relative_path(&name) {
            continue;
        }
        let dest = installer_core::join_relative(out_dir, &name);
        if entry.is_dir() {
            std::fs::create_dir_all(&dest)?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compress(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut blob = Vec::new();
        for (name, data) in entries {
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(data).unwrap();
            let comp = encoder.finish().unwrap();
            blob.extend_from_slice(&(name.len() as u32).to_le_bytes());
            blob.extend_from_slice(name.as_bytes());
            blob.extend_from_slice(&(data.len() as u64).to_le_bytes());
            blob.extend_from_slice(&(comp.len() as u64).to_le_bytes());
            blob.extend_from_slice(&comp);
        }
        blob
    }

    #[test]
    fn blob_roundtrip_and_extract() {
        let blob = compress(&[("pdm.exe", b"fake-binary"), ("share/doc.txt", b"hello")]);
        let entries = embedded_payload_entries(&blob);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].1, b"fake-binary");

        let (dir, manifest_path, manifest) = extract_embedded_payload(&entries).expect("extract");
        assert!(manifest_path.exists());
        assert_eq!(manifest.files.len(), 2);
        for entry in &manifest.files {
            let full = installer_core::join_relative(&dir, &entry.path);
            installer_core::verify_file(&full, &entry.sha256).expect("hash verifies");
        }
        // Corrupt blobs safely yield no entries.
        assert!(embedded_payload_entries(b"junkjunkjunk").is_empty());
        assert!(embedded_payload_entries(&[]).is_empty());
        let mut evil = Vec::new();
        evil.extend_from_slice(&1u32.to_le_bytes());
        evil.extend_from_slice(b"a");
        evil.extend_from_slice(&u64::MAX.to_le_bytes());
        evil.extend_from_slice(&0u64.to_le_bytes());
        assert!(embedded_payload_entries(&evil).is_empty());
        let mut huge_name = Vec::new();
        huge_name.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(embedded_payload_entries(&huge_name).is_empty());
    }
}
