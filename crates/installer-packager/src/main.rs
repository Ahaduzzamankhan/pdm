//! `pdm-packager`: generate and verify installer manifests.
//!
//! ```text
//! pdm-packager manifest --stage <dir> --out <manifest.json> \
//!   [--product PDM] --version <v> --os <windows|linux|macos> --arch <x86_64|aarch64> \
//!   [--executable <relpath,relpath>]
//! pdm-packager verify --manifest <manifest.json> --stage <dir>
//! ```
//!
//! The manifest command walks the staging tree, hashes every file, and
//! writes a portable `installer-core` manifest. Release workflows call this
//! per architecture, then archive the same staging tree (zip/tar/Inno/…)
//! and publish the manifest next to the checksums.

use std::path::{Path, PathBuf};

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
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

/// Collect every regular file under `stage` as `/`-separated relative paths.
fn collect_relative_files(stage: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![stage.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && !path.is_symlink() {
                stack.push(path);
            } else if path.is_file() {
                if let Ok(relative) = path.strip_prefix(stage) {
                    let joined = relative
                        .components()
                        .filter_map(|c| match c {
                            std::path::Component::Normal(part) => {
                                Some(part.to_string_lossy().into_owned())
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("/");
                    if !joined.is_empty() {
                        out.push(joined);
                    }
                }
            }
        }
    }
    out.sort();
    out
}

const KNOWN_EXECUTABLES: &[&str] = &[
    "pdm",
    "pdm.exe",
    "pdm-native-host",
    "pdm-native-host.exe",
    "pdm-installer",
    "pdm-installer.exe",
    "pdm-installer-ui",
    "pdm-installer-ui.exe",
];

fn is_executable(relative: &str, extra: &[String]) -> bool {
    let base = relative.rsplit('/').next().unwrap_or(relative);
    KNOWN_EXECUTABLES.contains(&base) || extra.iter().any(|e| e == relative || e == base)
}

fn cmd_manifest(args: &[String]) -> i32 {
    let (Some(stage), Some(out), Some(version), Some(os), Some(arch)) = (
        flag(args, "--stage"),
        flag(args, "--out"),
        flag(args, "--version"),
        flag(args, "--os"),
        flag(args, "--arch"),
    ) else {
        eprintln!("manifest: --stage, --out, --version, --os and --arch are required");
        return 2;
    };
    let product = flag(args, "--product").unwrap_or_else(|| "PDM".to_string());
    let extra: Vec<String> = flag(args, "--executable")
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let stage_path = PathBuf::from(&stage);
    let out_path = PathBuf::from(&out);
    let out_absolute = absolutize(&out_path);

    let mut manifest = installer_core::Manifest::new(product, version, os, arch);
    for relative in collect_relative_files(&stage_path) {
        let full = installer_core::join_relative(&stage_path, &relative);
        if absolutize(&full) == out_absolute {
            continue; // never hash the manifest into itself
        }
        let Ok(size) = full.metadata().map(|m| m.len()) else {
            eprintln!("skipping unreadable file: {}", full.display());
            continue;
        };
        match installer_core::sha256_file(&full) {
            Ok(sha256) => manifest.files.push(installer_core::FileEntry {
                executable: is_executable(&relative, &extra),
                path: relative,
                sha256,
                size,
            }),
            Err(err) => {
                eprintln!("failed to hash {}: {err}", full.display());
                return 1;
            }
        }
    }

    match manifest.save(&out_path) {
        Ok(()) => {
            println!(
                "wrote {} ({} files, {} bytes)",
                out_path.display(),
                manifest.files.len(),
                manifest.total_bytes()
            );
            0
        }
        Err(err) => {
            eprintln!("failed to write manifest: {err}");
            1
        }
    }
}

fn cmd_verify(args: &[String]) -> i32 {
    let (Some(manifest_path), Some(stage)) = (flag(args, "--manifest"), flag(args, "--stage"))
    else {
        eprintln!("verify: --manifest and --stage are required");
        return 2;
    };
    let manifest = match installer_core::Manifest::load(Path::new(&manifest_path)) {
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("manifest") => cmd_manifest(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        _ => {
            eprintln!("usage: pdm-packager <manifest|verify> [options]");
            2
        }
    };
    std::process::exit(code);
}
