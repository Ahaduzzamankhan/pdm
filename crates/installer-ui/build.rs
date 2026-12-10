//! Embedded-payload generation for the custom PDM setup.
//!
//! When `PDM_PAYLOAD_DIR` is set (release workflow), every file under it is
//! zlib-compressed into a single blob referenced by `payload::PAYLOAD_BLOB`,
//! turning the wizard binary into a self-contained setup executable. Dev
//! builds leave the env unset and embed nothing (the wizard then looks for
//! a manifest next to the executable instead).

use std::io::Write as _;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=PDM_PAYLOAD_DIR");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR set by cargo"));
    let mut blob: Vec<u8> = Vec::new();

    if let Ok(dir) = std::env::var("PDM_PAYLOAD_DIR") {
        let root = PathBuf::from(&dir);
        if root.is_dir() {
            let mut files = Vec::new();
            collect(&root, &mut files);
            files.sort();
            for full in files {
                let Ok(relative) = full.strip_prefix(&root) else {
                    continue;
                };
                let name = relative
                    .components()
                    .filter_map(|c| match c {
                        std::path::Component::Normal(part) => {
                            Some(part.to_string_lossy().into_owned())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if name.is_empty() {
                    continue;
                }
                println!("cargo:rerun-if-changed={}", full.display());
                let data = match std::fs::read(&full) {
                    Ok(data) => data,
                    Err(err) => panic!("failed to read payload file {}: {err}", full.display()),
                };
                let mut encoder =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
                encoder.write_all(&data).expect("compress payload file");
                let compressed = encoder.finish().expect("finish compression");
                blob.extend_from_slice(&(name.len() as u32).to_le_bytes());
                blob.extend_from_slice(name.as_bytes());
                blob.extend_from_slice(&(data.len() as u64).to_le_bytes());
                blob.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
                blob.extend_from_slice(&compressed);
            }
            eprintln!("embedded payload blob: {} bytes", blob.len());
        }
    }

    std::fs::write(out_dir.join("payload-blob.bin"), &blob).expect("write payload blob");
    std::fs::write(
        out_dir.join("payload.rs"),
        "pub const PAYLOAD_BLOB: &[u8] = include_bytes!(\"payload-blob.bin\");\n",
    )
    .expect("write payload.rs");
}
