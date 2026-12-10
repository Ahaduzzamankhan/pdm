//! `pdm-setup`: the small native stub shipped as `PDM-Setup*.exe`.
//!
//! It carries the compressed embedded payload (the app, native host, and
//! the GPUI wizard). With no arguments it extracts the payload to a temp
//! staging dir and launches the wizard from there. With CLI arguments it
//! forwards to the installer runtime, injecting the extracted manifest and
//! payload for silent `install` runs (used by the in-app updater).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let entries = installer_runtime::embedded_payload_entries(payload::PAYLOAD_BLOB);

    if !args.is_empty() {
        if args.first().map(String::as_str) == Some("install")
            && !args.iter().any(|a| a == "--manifest")
        {
            match installer_runtime::extract_embedded_payload(&entries) {
                Some((dir, manifest_path, _)) => {
                    let mut forwarded = args.clone();
                    forwarded.push("--manifest".to_string());
                    forwarded.push(manifest_path.display().to_string());
                    forwarded.push("--payload".to_string());
                    forwarded.push(dir.display().to_string());
                    std::process::exit(installer_runtime::run_cli(&forwarded));
                }
                None => {
                    eprintln!("embedded payload could not be extracted");
                    std::process::exit(1);
                }
            }
        }
        std::process::exit(installer_runtime::run_cli(&args));
    }

    match installer_runtime::extract_embedded_payload(&entries) {
        Some((dir, _, _)) => {
            let ui = dir.join(if cfg!(windows) {
                "pdm-installer-ui.exe"
            } else {
                "pdm-installer-ui"
            });
            if !ui.exists() {
                eprintln!("installer UI not found in payload: {}", ui.display());
                std::process::exit(1);
            }
            match std::process::Command::new(&ui).spawn() {
                Ok(_) => std::process::exit(0),
                Err(err) => {
                    eprintln!("failed to launch installer UI: {err}");
                    std::process::exit(1);
                }
            }
        }
        None => {
            eprintln!("no embedded payload in this build (dev builds have none)");
            std::process::exit(1);
        }
    }
}
