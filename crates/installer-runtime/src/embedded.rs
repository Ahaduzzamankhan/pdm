//! Embedded-payload blob parsing/extraction shared by the setup stub.
//!
//! Blob format (written by `build.rs` when `PDM_PAYLOAD_DIR` is set), per
//! entry: name_len u32 LE, name bytes, orig_len u64 LE, comp_len u64 LE,
//! zlib-compressed bytes. Empty blob means a dev build without payload.

use std::io::Read as _;
use std::path::PathBuf;

pub fn embedded_payload_entries(blob: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= blob.len() {
        let name_len = u32::from_le_bytes(blob[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + name_len + 16 > blob.len() {
            return Vec::new();
        }
        let name = String::from_utf8_lossy(&blob[pos..pos + name_len]).into_owned();
        pos += name_len;
        let orig_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap());
        pos += 8;
        let comp_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        if pos + comp_len > blob.len() {
            return Vec::new();
        }
        let comp = &blob[pos..pos + comp_len];
        pos += comp_len;
        let mut data = Vec::with_capacity(orig_len as usize);
        let mut decoder = flate2::read::ZlibDecoder::new(comp);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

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
    }
}
