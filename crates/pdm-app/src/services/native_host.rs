//! Browser native-messaging host.
//!
//! The browser extension talks to `pdm --native-host` over stdio using
//! Chrome's length-prefixed JSON framing. The host itself only writes a
//! capture request into `<data-dir>/inbox/` (atomically) and makes sure
//! the GUI is running; the background service watches the inbox and turns
//! each request into a real download. Nothing else about the download
//! path changes.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::services::paths::AppPaths;

/// Chrome extension ID derived from the public key pinned in
/// `extension/manifest.json` (`key` field). The native host allowlist and
/// the extension must agree or Chrome refuses the connection.
pub const EXTENSION_ID: &str = "gknaoeiegfefelnoiojnmmjejlafmiam";
/// Firefox add-on ID (`browser_specific_settings.gecko.id`).
pub const FIREFOX_EXTENSION_ID: &str = "download@pdm.app";
pub const HOST_NAME: &str = "app.pdm.desktop";
/// Internal marker header stored on downloads that came from the browser
/// extension. It is stripped before any request leaves the machine; its
/// presence in the stored row identifies captured downloads (used for the
/// browser-restart fallback when a captured download fails).
pub const CAPTURE_SOURCE_HEADER: &str = "X-PDM-Source";

/// The browser extension, embedded so the app can extract it without a
/// separate download. Keep in sync with `extension/` at the repo root.
const EMBEDDED_EXTENSION: &[(&str, &[u8])] = &[
    (
        "manifest.json",
        include_bytes!("../../../../extension/manifest.json"),
    ),
    (
        "background.js",
        include_bytes!("../../../../extension/background.js"),
    ),
    (
        "popup.html",
        include_bytes!("../../../../extension/popup.html"),
    ),
    ("popup.js", include_bytes!("../../../../extension/popup.js")),
    (
        "icons/icon.png",
        include_bytes!("../../../../extension/icons/icon.png"),
    ),
    (
        "README.md",
        include_bytes!("../../../../extension/README.md"),
    ),
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaptureRequest {
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub cookies: Option<String>,
    /// Browser partial download file to resume from (.crdownload/.part).
    #[serde(default)]
    pub partial_path: Option<String>,
    #[serde(default)]
    pub partial_bytes: Option<u64>,
}

fn data_dir() -> Option<PathBuf> {
    AppPaths::resolve()
        .ok()
        .and_then(|paths| paths.database.parent().map(|p| p.to_path_buf()))
}

pub fn inbox_dir() -> Option<PathBuf> {
    let dir = data_dir()?.join("inbox");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn write_pid_file() {
    if let Some(dir) = data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("pdm.pid"), std::process::id().to_string());
    }
}

/// Command builder that never flashes a console window: the app and host
/// are GUI-subsystem processes, so console children (reg, tasklist) would
/// otherwise pop a black cmd window on screen. Windows-only: every caller
/// is in a `#[cfg(windows)]` block.
#[cfg(windows)]
fn quiet_command(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(program);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        quiet_command("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|out| {
                let text = String::from_utf8_lossy(&out.stdout).to_string();
                text.contains(&pid.to_string()) && !text.contains("No tasks")
            })
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        false
    }
}

fn gui_running() -> bool {
    let Some(dir) = data_dir() else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(dir.join("pdm.pid")) else {
        return false;
    };
    match text.trim().parse::<u32>() {
        Ok(pid) => pid != std::process::id() && pid_alive(pid),
        Err(_) => false,
    }
}

/// Path of the dedicated native-host binary sitting next to this exe.
/// Browsers launch it directly with no arguments, so it cannot be the
/// GUI binary (which would need a `--native-host` flag Chrome never sends).
fn host_exe_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) {
        "pdm-native-host.exe"
    } else {
        "pdm-native-host"
    };
    Some(exe.with_file_name(name))
}

/// Path of the GUI binary sitting next to this exe.
fn gui_exe_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "pdm.exe" } else { "pdm" };
    Some(exe.with_file_name(name))
}

fn ensure_gui_running() {
    if gui_running() {
        return;
    }
    if let Some(exe) = gui_exe_path() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

/// Folder holding the extracted browser extension (loaded unpacked).
pub fn extension_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("browser-extension"))
}

/// Write the embedded extension files to the data directory, overwriting
/// any previous copy so upgraded builds ship upgraded extension code.
/// Returns the folder to load unpacked in the browser.
pub fn ensure_embedded_extension() -> Result<PathBuf, String> {
    let dir = extension_dir()
        .ok_or_else(|| "could not determine the application data directory".to_string())?;
    for (relative, bytes) in EMBEDDED_EXTENSION {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    }
    Ok(dir)
}

fn failures_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("capture-failures.jsonl"))
}

fn recorded_failure_keys() -> &'static Mutex<HashSet<String>> {
    static KEYS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    KEYS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Remember a captured download that PDM could not deliver, so the browser
/// extension can restart it as a plain browser download (legacy fallback).
/// Deduplicated per key for the life of this process.
pub fn record_capture_failure(key: &str, url: &str, filename: Option<&str>) {
    if url.trim().is_empty() {
        return;
    }
    let inserted = recorded_failure_keys()
        .lock()
        .map(|mut guard| guard.insert(key.to_string()))
        .unwrap_or(false);
    if !inserted {
        return;
    }
    let Some(path) = failures_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let line = serde_json::json!({ "url": url, "filename": filename }).to_string();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Read and clear the recorded capture failures (extension poll response).
pub fn take_capture_failures() -> Vec<serde_json::Value> {
    let Some(path) = failures_path() else {
        return Vec::new();
    };
    // Take the file by renaming it aside first: truncating in place could
    // lose a failure appended between the read and the truncate.
    let taken = path.with_extension("taken.jsonl");
    let _ = std::fs::remove_file(&taken);
    if std::fs::rename(&path, &taken).is_err() {
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        let _ = std::fs::write(&path, "");
        return text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
    }
    let Ok(text) = std::fs::read_to_string(&taken) else {
        return Vec::new();
    };
    let _ = std::fs::remove_file(&taken);
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// Whether a manifest file allows our pinned extension ID. A stale
/// manifest with a wrong origin (written by an older buggy build) must
/// count as not registered so startup rewrites it.
fn manifest_allows_extension(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|text| text.contains(EXTENSION_ID))
        .unwrap_or(false)
}

/// Whether the native host looks registered already (primary manifest
/// location exists), so startup can skip redundant registration writes.
pub fn native_host_registered() -> bool {
    #[cfg(windows)]
    {
        let Some(manifest) =
            data_dir().map(|dir| dir.join("native-host").join("app.pdm.desktop.json"))
        else {
            return false;
        };
        if !manifest.exists() {
            return false;
        }
        // The manifest file alone is not enough: the registry key Chrome
        // actually reads must point at it (it can be deleted independently).
        let output = quiet_command("reg")
            .args([
                "query",
                r"HKCU\Software\Google\Chrome\NativeMessagingHosts\app.pdm.desktop",
                "/ve",
            ])
            .output();
        return match output {
            Ok(out) => {
                String::from_utf8_lossy(&out.stdout).contains(&manifest.display().to_string())
                    && manifest_allows_extension(&manifest)
            }
            Err(_) => false,
        };
    }
    #[cfg(target_os = "linux")]
    {
        return std::env::var_os("HOME").is_some_and(|home| {
            let manifest = PathBuf::from(home)
                .join(".config/google-chrome/NativeMessagingHosts/app.pdm.desktop.json");
            manifest.exists() && manifest_allows_extension(&manifest)
        });
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::var_os("HOME").is_some_and(|home| {
            let manifest = PathBuf::from(home)
                .join("Library/Application Support/Google/Chrome/NativeMessagingHosts/app.pdm.desktop.json");
            manifest.exists() && manifest_allows_extension(&manifest)
        });
    }
    #[allow(unreachable_code)]
    false
}

fn enqueue_capture(request: &CaptureRequest) {
    let Some(inbox) = inbox_dir() else {
        return;
    };
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let final_path = inbox.join(format!("{}-{}.json", millis, std::process::id()));
    let temp_path = inbox.join(format!("{}-{}.tmp", millis, std::process::id()));
    if let Ok(text) = serde_json::to_string(request)
        && std::fs::write(&temp_path, text).is_ok()
    {
        let _ = std::fs::rename(&temp_path, &final_path);
    }
}

/// Serve native-messaging requests on stdio until EOF. Returns a process
/// exit code. Stdout is reserved for the protocol — never print elsewhere.
pub fn run_native_host() -> i32 {
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    let mut header = [0u8; 4];
    loop {
        if stdin.read_exact(&mut header).is_err() {
            return 0;
        }
        let len = u32::from_le_bytes(header) as usize;
        if len == 0 || len > 16 * 1024 * 1024 {
            return 1;
        }
        let mut buffer = vec![0u8; len];
        if stdin.read_exact(&mut buffer).is_err() {
            return 1;
        }
        let request: CaptureRequest = serde_json::from_slice(&buffer).unwrap_or_default();
        let response: Vec<u8> = match request.kind.as_deref() {
            Some("failures") => serde_json::json!({
                "ok": true,
                "failures": take_capture_failures(),
            })
            .to_string()
            .into_bytes(),
            Some("ping") => br#"{"ok":true}"#.to_vec(),
            Some("open") => {
                ensure_gui_running();
                br#"{"ok":true}"#.to_vec()
            }
            _ => {
                if !request.url.is_empty() {
                    enqueue_capture(&request);
                    ensure_gui_running();
                }
                br#"{"ok":true}"#.to_vec()
            }
        };
        let mut out = Vec::with_capacity(4 + response.len());
        out.extend_from_slice(&(response.len() as u32).to_le_bytes());
        out.extend_from_slice(&response);
        if stdout.write_all(&out).is_err() || stdout.flush().is_err() {
            return 1;
        }
    }
}

/// Manifest for Chromium-family browsers. They reject a manifest that also
/// carries Firefox's `allowed_extensions` key, so each family gets its own
/// file.
fn chromium_manifest(exe: &std::path::Path) -> String {
    serde_json::json!({
        "name": HOST_NAME,
        "description": "PDM download capture host",
        "path": exe.display().to_string(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    })
    .to_string()
}

/// Manifest for Firefox (uses `allowed_extensions`, not `allowed_origins`).
fn firefox_manifest(exe: &std::path::Path) -> String {
    serde_json::json!({
        "name": HOST_NAME,
        "description": "PDM download capture host",
        "path": exe.display().to_string(),
        "type": "stdio",
        "allowed_extensions": [FIREFOX_EXTENSION_ID],
    })
    .to_string()
}

/// Write the native-messaging manifest(s) and register them with the
/// installed browsers. Returns a human-readable summary of what was
/// written (shown as a toast in Settings).
pub fn install_native_host() -> Result<String, String> {
    let exe = host_exe_path()
        .filter(|path| path.exists())
        .ok_or_else(|| {
            "pdm-native-host binary not found next to pdm; reinstall PDM so both binaries are present"
                .to_string()
        })?;
    let chromium = chromium_manifest(&exe);
    let firefox = firefox_manifest(&exe);
    let mut notes: Vec<String> = Vec::new();
    if let Ok(dir) = ensure_embedded_extension() {
        notes.push(format!("Extension files: {}", dir.display()));
    }

    #[cfg(windows)]
    {
        let Some(dir) = data_dir() else {
            return Err("could not determine the application data directory".to_string());
        };
        let host_dir = dir.join("native-host");
        std::fs::create_dir_all(&host_dir).map_err(|err| err.to_string())?;
        let manifest_path = host_dir.join("app.pdm.desktop.json");
        let firefox_path = host_dir.join("app.pdm.desktop.firefox.json");
        std::fs::write(&manifest_path, &chromium).map_err(|err| err.to_string())?;
        std::fs::write(&firefox_path, &firefox).map_err(|err| err.to_string())?;
        let keys = [
            (
                "Chrome",
                r"HKCU\Software\Google\Chrome\NativeMessagingHosts\app.pdm.desktop",
                &manifest_path,
            ),
            (
                "Edge",
                r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\app.pdm.desktop",
                &manifest_path,
            ),
            (
                "Brave",
                r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\app.pdm.desktop",
                &manifest_path,
            ),
            (
                "Firefox",
                r"HKCU\Software\Mozilla\NativeMessagingHosts\app.pdm.desktop",
                &firefox_path,
            ),
        ];
        for (browser, key, path) in keys {
            let status = quiet_command("reg")
                .args([
                    "add",
                    key,
                    "/ve",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &path.display().to_string(),
                    "/f",
                ])
                .status();
            match status {
                Ok(status) if status.success() => {
                    notes.push(format!("{browser}: registered"));
                }
                _ => notes.push(format!("{browser}: registry update failed")),
            }
        }
        notes.push(format!("Manifest: {}", manifest_path.display()));
    }

    #[cfg(target_os = "linux")]
    {
        let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
        let chromium_targets = [
            ".config/google-chrome/NativeMessagingHosts",
            ".config/chromium/NativeMessagingHosts",
            ".config/microsoft-edge/NativeMessagingHosts",
            ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
        ];
        for relative in chromium_targets {
            let dir = PathBuf::from(&home).join(relative);
            std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
            let path = dir.join("app.pdm.desktop.json");
            std::fs::write(&path, &chromium).map_err(|err| err.to_string())?;
            notes.push(format!("Wrote {}", path.display()));
        }
        let firefox_dir = PathBuf::from(&home).join(".mozilla/native-messaging-hosts");
        std::fs::create_dir_all(&firefox_dir).map_err(|err| err.to_string())?;
        let firefox_path = firefox_dir.join("app.pdm.desktop.json");
        std::fs::write(&firefox_path, &firefox).map_err(|err| err.to_string())?;
        notes.push(format!("Wrote {}", firefox_path.display()));
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
        let base = PathBuf::from(&home).join("Library/Application Support");
        let chromium_targets = [
            "Google/Chrome/NativeMessagingHosts",
            "Chromium/NativeMessagingHosts",
            "Microsoft Edge/NativeMessagingHosts",
            "BraveSoftware/Brave-Browser/NativeMessagingHosts",
        ];
        for relative in chromium_targets {
            let dir = base.join(relative);
            std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
            let path = dir.join("app.pdm.desktop.json");
            std::fs::write(&path, &chromium).map_err(|err| err.to_string())?;
            notes.push(format!("Wrote {}", path.display()));
        }
        let firefox_dir = base.join("Mozilla/NativeMessagingHosts");
        std::fs::create_dir_all(&firefox_dir).map_err(|err| err.to_string())?;
        let firefox_path = firefox_dir.join("app.pdm.desktop.json");
        std::fs::write(&firefox_path, &firefox).map_err(|err| err.to_string())?;
        notes.push(format!("Wrote {}", firefox_path.display()));
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        return Err("native messaging is not supported on this platform".to_string());
    }

    Ok(format!(
        "Browser extension host installed. {}",
        notes.join("; ")
    ))
}
