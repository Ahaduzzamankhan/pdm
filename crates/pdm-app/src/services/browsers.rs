//! Zero-configuration browser integration.
//!
//! PDM ships a Manifest V3 extension and a native-messaging host. This module
//! is the part that makes that work without the user editing JSON or registry
//! keys:
//!
//! * it detects which supported browsers are installed (program files only,
//!   never browser profiles);
//! * it reports, per browser, whether PDM's host is registered and whether
//!   the registration still points at the running build;
//! * it repairs missing or stale registrations by rewriting the host
//!   manifest through [`native_host::install_native_host`], which happens at
//!   startup after an update moved the binaries.
//!
//! What it never does: modify browser binaries, browser profiles, extension
//! state or security settings, and bypass a browser's own installation rules.
//! Everything PDM writes is per-user configuration that the browser reads on
//! its own terms (registry values under `HKCU`, or JSON manifests inside the
//! browser's native-messaging directory).

use std::path::{Path, PathBuf};

use crate::services::native_host;

/// Manual-install page on the PDM website. Used when the extension cannot be
/// loaded into a browser automatically (a running browser, an unsupported
/// browser, or Chrome 137+, which blocks the launch flag).
pub const EXTENSION_FALLBACK_URL: &str = "https://ahaduzzamankhan.github.io/pdm/#extension";

/// Supported browser families. Brave and Chromium use the Chromium
/// native-messaging layout; Firefox has its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Firefox,
    Brave,
    Chromium,
}

impl BrowserKind {
    pub const ALL: [BrowserKind; 5] = [
        BrowserKind::Chrome,
        BrowserKind::Edge,
        BrowserKind::Firefox,
        BrowserKind::Brave,
        BrowserKind::Chromium,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Firefox => "Mozilla Firefox",
            Self::Brave => "Brave",
            Self::Chromium => "Chromium",
        }
    }

    /// Browser-specific loading instructions, shown in Settings next to the
    /// status so a failure is always explained with a concrete next step.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Firefox => {
                "Firefox: about:debugging → This Firefox → Load Temporary Add-on → pick manifest.json in the extension folder."
            }
            _ => {
                "Chrome, Edge, Brave and Chromium: open the extensions page, turn on Developer mode, choose Load unpacked, then select the extension folder."
            }
        }
    }

    /// Whether the browser looks installed. Uses program locations only.
    pub fn is_installed(self) -> bool {
        self.install_paths().iter().any(|path| path.exists())
    }

    /// The browser executable that PDM can launch, when one is found.
    fn executable(self) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            self.windows_install_paths()
                .into_iter()
                .find(|path| path.exists())
        }
        #[cfg(target_os = "linux")]
        {
            self.linux_install_paths().into_iter().next()
        }
        #[cfg(target_os = "macos")]
        {
            let (app, binary) = match self {
                Self::Chrome => ("Google Chrome.app", "Google Chrome"),
                Self::Edge => ("Microsoft Edge.app", "Microsoft Edge"),
                Self::Firefox => ("Firefox.app", "firefox"),
                Self::Brave => ("Brave Browser.app", "Brave Browser"),
                Self::Chromium => ("Chromium.app", "Chromium"),
            };
            let mut roots = vec![
                PathBuf::from("/Applications"),
                PathBuf::from("/Applications/Utilities"),
            ];
            if let Some(home) = std::env::var_os("HOME") {
                roots.push(PathBuf::from(home).join("Applications"));
            }
            roots
                .into_iter()
                .map(|root| root.join(app).join("Contents/MacOS").join(binary))
                .find(|path| path.exists())
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            None
        }
    }

    /// Whether a browser process is already running. A running browser keeps
    /// its original command line, so PDM cannot add the extension flag to it.
    fn is_running(self) -> bool {
        #[cfg(windows)]
        {
            let image = match self {
                Self::Chrome | Self::Chromium => "chrome.exe",
                Self::Edge => "msedge.exe",
                Self::Brave => "brave.exe",
                Self::Firefox => "firefox.exe",
            };
            native_host::quiet_command("tasklist")
                .args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"])
                .output()
                .map(|out| {
                    let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                    text.contains(&image.to_ascii_lowercase()) && !text.contains("no tasks")
                })
                .unwrap_or(false)
        }
        #[cfg(unix)]
        {
            let names: &[&str] = match self {
                Self::Chrome => &[
                    "Google Chrome",
                    "google-chrome",
                    "google-chrome-stable",
                    "chrome",
                ],
                Self::Edge => &["Microsoft Edge", "microsoft-edge", "msedge"],
                Self::Firefox => &["firefox", "Firefox"],
                Self::Brave => &["Brave Browser", "brave-browser", "brave"],
                Self::Chromium => &["Chromium", "chromium", "chromium-browser"],
            };
            names.iter().any(|name| {
                std::process::Command::new("pgrep")
                    .args(["-x", name])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map(|status| status.success())
                    .unwrap_or(false)
            })
        }
        #[cfg(not(any(windows, unix)))]
        {
            false
        }
    }

    /// Launch a Chromium-family browser with PDM's unpacked extension loaded.
    /// Returns a short note for the install summary, or an explanation when
    /// automatic loading is not possible.
    fn inject_extension(self, extension: &Path) -> Result<String, String> {
        if self == Self::Firefox {
            return Err(
                "Firefox does not allow automatic extension loading; use about:debugging → Load Temporary Add-on"
                    .to_string(),
            );
        }
        let exe = self
            .executable()
            .ok_or_else(|| format!("{} executable was not found", self.label()))?;
        if self.is_running() {
            return Err(format!(
                "{} is open; close it fully, then click Install again",
                self.label()
            ));
        }
        #[cfg(windows)]
        {
            if self == Self::Chrome && chrome_major_version(&exe).is_some_and(|major| major >= 137)
            {
                return Err(
                    "Chrome 137+ blocks the extension launch flag; load the extension manually"
                        .to_string(),
                );
            }
        }
        let page = match self {
            Self::Chrome | Self::Chromium => "chrome://extensions",
            Self::Edge => "edge://extensions",
            Self::Brave => "brave://extensions",
            Self::Firefox => "about:debugging",
        };
        let mut command = std::process::Command::new(&exe);
        command.arg(format!("--load-extension={}", extension.display()));
        command.arg(page);
        command
            .spawn()
            .map_err(|err| format!("could not launch {}: {err}", self.label()))?;
        Ok(format!("{}: extension loaded", self.label()))
    }

    fn install_paths(self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = Vec::new();
        #[cfg(windows)]
        {
            paths.extend(self.windows_install_paths());
        }
        #[cfg(target_os = "linux")]
        {
            paths.extend(self.linux_install_paths());
        }
        #[cfg(target_os = "macos")]
        {
            paths.extend(self.macos_install_paths());
        }
        paths
    }

    /// Where the registration for this browser lives, for the Settings row.
    pub fn location(self) -> String {
        #[cfg(windows)]
        let location = self.windows_registry_key();
        #[cfg(unix)]
        let location = self
            .manifest_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        #[cfg(not(any(windows, unix)))]
        let location = String::new();
        location
    }

    /// Registered *and* pointing at this build's host binary.
    fn registered(self, host: &Path) -> bool {
        #[cfg(windows)]
        {
            let Some(manifest_path) = native_host::manifest_path() else {
                return false;
            };
            let Some(value) = windows_registry_value(&self.windows_registry_key()) else {
                return false;
            };
            if !same_path(Path::new(value.trim()), &manifest_path) {
                return false;
            }
            std::fs::read_to_string(&manifest_path)
                .map(|text| manifest_matches(&text, host))
                .unwrap_or(false)
        }
        #[cfg(unix)]
        {
            let Some(dir) = self.manifest_dir() else {
                return false;
            };
            let path = dir.join(format!("{}.json", native_host::HOST_NAME));
            std::fs::read_to_string(path)
                .map(|text| manifest_matches(&text, host))
                .unwrap_or(false)
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = host;
            false
        }
    }

    #[cfg(windows)]
    fn windows_install_paths(self) -> Vec<PathBuf> {
        let entries: &[(&str, &str)] = match self {
            Self::Chrome => &[
                ("ProgramFiles", "Google\\Chrome\\Application\\chrome.exe"),
                (
                    "ProgramFiles(x86)",
                    "Google\\Chrome\\Application\\chrome.exe",
                ),
                ("LOCALAPPDATA", "Google\\Chrome\\Application\\chrome.exe"),
            ],
            Self::Edge => &[
                (
                    "ProgramFiles(x86)",
                    "Microsoft\\Edge\\Application\\msedge.exe",
                ),
                ("ProgramFiles", "Microsoft\\Edge\\Application\\msedge.exe"),
            ],
            Self::Firefox => &[
                ("ProgramFiles", "Mozilla Firefox\\firefox.exe"),
                ("ProgramFiles(x86)", "Mozilla Firefox\\firefox.exe"),
            ],
            Self::Brave => &[
                (
                    "ProgramFiles",
                    "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
                ),
                (
                    "ProgramFiles(x86)",
                    "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
                ),
                (
                    "LOCALAPPDATA",
                    "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
                ),
            ],
            Self::Chromium => &[
                ("LOCALAPPDATA", "Chromium\\Application\\chrome.exe"),
                ("ProgramFiles", "Chromium\\Application\\chrome.exe"),
            ],
        };
        entries
            .iter()
            .filter_map(|(variable, rest)| under_env(variable, rest))
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn linux_install_paths(self) -> Vec<PathBuf> {
        let binaries: &[&str] = match self {
            Self::Chrome => &["google-chrome", "google-chrome-stable", "chrome"],
            Self::Edge => &["microsoft-edge", "microsoft-edge-stable"],
            Self::Firefox => &["firefox"],
            Self::Brave => &["brave-browser", "brave"],
            Self::Chromium => &["chromium", "chromium-browser"],
        };
        let directories: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).collect())
            .unwrap_or_default();
        let mut found = Vec::new();
        for binary in binaries {
            for directory in &directories {
                let candidate = directory.join(binary);
                if candidate.exists() {
                    found.push(candidate);
                }
            }
        }
        found
    }

    #[cfg(target_os = "macos")]
    fn macos_install_paths(self) -> Vec<PathBuf> {
        let app = match self {
            Self::Chrome => "Google Chrome.app",
            Self::Edge => "Microsoft Edge.app",
            Self::Firefox => "Firefox.app",
            Self::Brave => "Brave Browser.app",
            Self::Chromium => "Chromium.app",
        };
        let mut paths: Vec<PathBuf> = vec![
            PathBuf::from("/Applications").join(app),
            PathBuf::from("/Applications/Utilities").join(app),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            paths.push(PathBuf::from(home).join("Applications").join(app));
        }
        paths
    }

    #[cfg(windows)]
    fn windows_registry_key(self) -> String {
        let browser = match self {
            Self::Chrome => r"Software\Google\Chrome\NativeMessagingHosts",
            Self::Edge => r"Software\Microsoft\Edge\NativeMessagingHosts",
            Self::Firefox => r"Software\Mozilla\NativeMessagingHosts",
            Self::Brave => r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts",
            Self::Chromium => r"Software\Chromium\NativeMessagingHosts",
        };
        format!(r"HKCU\{browser}\{}", native_host::HOST_NAME)
    }

    #[cfg(target_os = "linux")]
    fn manifest_dir(self) -> Option<PathBuf> {
        let relative = match self {
            Self::Chrome => ".config/google-chrome/NativeMessagingHosts",
            Self::Edge => ".config/microsoft-edge/NativeMessagingHosts",
            Self::Firefox => ".mozilla/native-messaging-hosts",
            Self::Brave => ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
            Self::Chromium => ".config/chromium/NativeMessagingHosts",
        };
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(relative))
    }

    #[cfg(target_os = "macos")]
    fn manifest_dir(self) -> Option<PathBuf> {
        let relative = match self {
            Self::Chrome => "Google/Chrome/NativeMessagingHosts",
            Self::Edge => "Microsoft Edge/NativeMessagingHosts",
            Self::Firefox => "Mozilla/NativeMessagingHosts",
            Self::Brave => "BraveSoftware/Brave-Browser/NativeMessagingHosts",
            Self::Chromium => "Chromium/NativeMessagingHosts",
        };
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library/Application Support")
                .join(relative)
        })
    }
}

/// One row of the Settings → Browser panel.
#[derive(Debug, Clone)]
pub struct BrowserStatus {
    pub label: &'static str,
    pub installed: bool,
    pub registered: bool,
    /// True when no native-host binary sits beside this exe (single-file
    /// portable copy): registration can never succeed from this copy, so
    /// the row reports "Host missing" instead of a misleading repair loop.
    pub host_missing: bool,
    /// Registration location or, when the browser was not found, its hint.
    pub location: String,
    pub hint: &'static str,
}

impl BrowserStatus {
    /// Short state label for the UI.
    pub fn state_label(&self) -> &'static str {
        if !self.installed {
            "Not installed"
        } else if self.registered {
            "Connected"
        } else if self.host_missing {
            "Host missing"
        } else {
            "Needs repair"
        }
    }

    /// True when PDM can do something for this browser. A missing host
    /// binary cannot be repaired by re-registering — it needs the full
    /// build (installer/portable zip) instead.
    pub fn needs_repair(&self) -> bool {
        self.installed && !self.registered && !self.host_missing
    }
}

/// True when no `pdm-native-host` binary sits next to this exe (for
/// example when running the single-file `pdm.exe` portable asset alone).
pub fn host_binary_missing() -> bool {
    native_host::host_exe_path()
        .filter(|path| path.exists())
        .is_none()
}

/// True when this exe runs from a temporary folder (e.g. an archive tool
/// extracted the portable zip into `%TEMP%`). Such folders change every
/// launch, so browser registration pointing into them breaks as soon as
/// the temp folder is cleaned — repair writes there are churn, not fixes.
pub fn running_from_temp() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if exe.starts_with(std::env::temp_dir()) {
        return true;
    }
    exe.components().any(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("temp")
    })
}

/// Major version of a Windows Chrome install, read from the version folder
/// next to `chrome.exe` (for example `Application\\151.0.7922.76`).
#[cfg(windows)]
fn chrome_major_version(exe: &Path) -> Option<u32> {
    let directory = exe.parent()?;
    let mut best: Option<u32> = None;
    for entry in std::fs::read_dir(directory).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() >= 2 && parts.iter().all(|part| part.parse::<u32>().is_ok()) {
            if let Ok(major) = parts[0].parse::<u32>() {
                best = Some(best.map_or(major, |current| current.max(major)));
            }
        }
    }
    best
}

/// Detection + registration state for every supported browser. Cheap enough
/// for the Settings dialog (a handful of path checks and, on Windows, one
/// `reg query` per installed browser).
pub fn statuses() -> Vec<BrowserStatus> {
    let host = native_host::host_exe_path().filter(|path| path.exists());
    let host_missing = host.is_none();
    BrowserKind::ALL
        .iter()
        .map(|browser| {
            let installed = browser.is_installed();
            // Only probe registration for browsers that exist, so opening
            // Settings does at most a few cheap per-user reads.
            let registered =
                installed && host.as_deref().is_some_and(|host| browser.registered(host));
            BrowserStatus {
                label: browser.label(),
                installed,
                registered,
                host_missing,
                location: browser.location(),
                hint: browser.hint(),
            }
        })
        .collect()
}

/// Full browser integration install: registers the native host, extracts
/// the bundled extension, and launches installed Chromium-family browsers
/// with the extension loaded. When the extension cannot be loaded (running
/// browser, unsupported Firefox, Chrome 137+ or no browser), the PDM website
/// extension page opens for a manual download.
pub fn install_browser_integration() -> Result<String, String> {
    let base = native_host::install_native_host()?;
    let extension = native_host::ensure_embedded_extension()?;
    let mut notes: Vec<String> = Vec::new();
    let mut installed = 0usize;
    let mut failed = 0usize;
    for browser in BrowserKind::ALL {
        if !browser.is_installed() {
            continue;
        }
        installed += 1;
        match browser.inject_extension(&extension) {
            Ok(note) => notes.push(note),
            Err(note) => {
                failed += 1;
                notes.push(note);
            }
        }
    }
    if installed == 0 {
        notes.push("No supported browser was found".to_string());
        failed += 1;
    }
    if failed > 0 {
        if crate::services::system::open_url(EXTENSION_FALLBACK_URL).is_ok() {
            notes.push(format!(
                "Opened the PDM website for the manual extension download: {EXTENSION_FALLBACK_URL}"
            ));
        } else {
            notes.push(format!(
                "Download the extension manually from {EXTENSION_FALLBACK_URL}"
            ));
        }
    }
    Ok(format!("{base} {}", notes.join("; ")))
}

/// Repair registrations for installed browsers that are missing or stale.
///
/// Returns the labels of the browsers that were repaired. Called from the
/// service thread at startup (after an app update can have moved the host
/// binary) and after a manual install. Registration rewrites every supported
/// browser, which is idempotent and needs no extra privileges.
pub fn ensure_registered() -> Vec<&'static str> {
    let Some(host) = native_host::host_exe_path().filter(|path| path.exists()) else {
        return Vec::new();
    };
    if running_from_temp() {
        // The temp folder changes every launch and is cleaned up behind
        // us; rewriting registration into it only creates a dangling host
        // path. The Settings panel explains instead.
        tracing::warn!(
            "skipping browser registration repair: PDM is running from a temporary folder"
        );
        return Vec::new();
    }
    let stale: Vec<&'static str> = BrowserKind::ALL
        .iter()
        .filter(|browser| browser.is_installed() && !browser.registered(&host))
        .map(|browser| browser.label())
        .collect();
    if stale.is_empty() {
        return Vec::new();
    }
    match native_host::install_native_host() {
        Ok(_) => {
            tracing::info!(browsers = ?stale, "repaired browser integration");
            stale
        }
        Err(err) => {
            tracing::warn!(browsers = ?stale, error = %err, "browser integration repair failed");
            Vec::new()
        }
    }
}

#[cfg(windows)]
fn under_env(variable: &str, rest: &str) -> Option<PathBuf> {
    std::env::var_os(variable).map(|root| PathBuf::from(root).join(rest))
}

/// Read the default value of a per-user registry key.
#[cfg(windows)]
fn windows_registry_value(key: &str) -> Option<String> {
    let output = native_host::quiet_command("reg")
        .args(["query", key, "/ve"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    reg_sz_from_output(&String::from_utf8_lossy(&output.stdout))
}

/// Pull the `REG_SZ` value out of `reg query <key> /ve` output. The value may
/// contain spaces, so it is everything after the type marker.
#[cfg(any(windows, test))]
fn reg_sz_from_output(text: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let (_, value) = line.split_once("REG_SZ")?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// True when a manifest names this host binary and allows both extension
/// IDs. A manifest written by an older build (different install path) fails
/// this test, which is what makes repair-after-update work.
fn manifest_matches(text: &str, host: &Path) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    let path_ok = value
        .get("path")
        .and_then(|value| value.as_str())
        .map(|path| same_path(Path::new(path), host))
        .unwrap_or(false);
    let origin_ok = value
        .get("allowed_origins")
        .and_then(|value| value.as_array())
        .map(|origins| {
            origins.iter().any(|origin| {
                origin
                    .as_str()
                    .is_some_and(|origin| origin.contains(native_host::EXTENSION_ID))
            })
        })
        .unwrap_or(false);
    let firefox_ok = value
        .get("allowed_extensions")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .any(|item| item.as_str() == Some(native_host::FIREFOX_EXTENSION_ID))
        })
        .unwrap_or(false);
    path_ok && origin_ok && firefox_ok
}

fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> String {
        serde_json::json!({
            "name": native_host::HOST_NAME,
            "path": "/opt/pdm/pdm-native-host",
            "type": "stdio",
            "allowed_origins": [format!("chrome-extension://{}/", native_host::EXTENSION_ID)],
            "allowed_extensions": [native_host::FIREFOX_EXTENSION_ID],
        })
        .to_string()
    }

    #[test]
    fn all_supported_browsers_are_listed() {
        assert_eq!(BrowserKind::ALL.len(), 5);
        for browser in BrowserKind::ALL {
            assert!(!browser.label().is_empty());
            assert!(!browser.hint().is_empty());
        }
    }

    #[test]
    fn manifest_matches_current_host() {
        let path = Path::new("/opt/pdm/pdm-native-host");
        assert!(manifest_matches(&sample_manifest(), path));
    }

    #[test]
    fn manifest_from_an_older_install_is_stale() {
        let path = Path::new("/opt/pdm-0.2.5/pdm-native-host");
        assert!(!manifest_matches(&sample_manifest(), path));
    }

    #[test]
    fn manifest_without_the_firefox_id_is_stale() {
        let broken = sample_manifest().replace(native_host::FIREFOX_EXTENSION_ID, "other@example");
        let path = Path::new("/opt/pdm/pdm-native-host");
        assert!(!manifest_matches(&broken, path));
    }

    #[test]
    fn reg_query_output_is_parsed_with_spaces() {
        let output = "\r\nHKEY_CURRENT_USER\\Software\\Google\\Chrome\\NativeMessagingHosts\\app.pdm.desktop\r\n    (Default)    REG_SZ    C:\\Users\\Some User\\AppData\\pdm native-host.json\r\n\r\n";
        assert_eq!(
            reg_sz_from_output(output).as_deref(),
            Some(r"C:\Users\Some User\AppData\pdm native-host.json")
        );
    }

    #[test]
    fn empty_reg_output_yields_nothing() {
        assert_eq!(reg_sz_from_output(""), None);
        assert_eq!(reg_sz_from_output("ERROR: not found"), None);
    }

    #[test]
    fn status_labels_cover_every_state() {
        let connected = BrowserStatus {
            label: "Chrome",
            installed: true,
            registered: true,
            host_missing: false,
            location: String::new(),
            hint: "",
        };
        assert_eq!(connected.state_label(), "Connected");
        assert!(!connected.needs_repair());

        let broken = BrowserStatus {
            installed: true,
            registered: false,
            ..connected.clone()
        };
        assert_eq!(broken.state_label(), "Needs repair");
        assert!(broken.needs_repair());

        let missing = BrowserStatus {
            installed: false,
            registered: false,
            ..connected
        };
        assert_eq!(missing.state_label(), "Not installed");
        assert!(!missing.needs_repair());

        let host_gone = BrowserStatus {
            host_missing: true,
            ..broken.clone()
        };
        assert_eq!(host_gone.state_label(), "Host missing");
        assert!(!host_gone.needs_repair());
    }
}
