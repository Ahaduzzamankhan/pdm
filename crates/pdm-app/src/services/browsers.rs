//! Zero-configuration browser integration: detects browsers, reports
//! registration, repairs stale hosts. Never touches browser
//! binaries/profiles/security; writes only per-user config.

use std::path::{Path, PathBuf};

use crate::services::native_host;

/// Manual-install website page, used when automatic extension loading
/// fails (running browser, unsupported, Chrome 137+).
pub const EXTENSION_FALLBACK_URL: &str = "https://pdmdesktop.vercel.app/#extension";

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

    /// Per-browser loading instructions shown in Settings with concrete
    /// next step on failure.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Firefox => {
                "Firefox: about:debugging → This Firefox → Load Temporary Add-on → pick manifest.json in the extension folder."
            }
            Self::Chrome => {
                "Google Chrome 137+: chrome://extensions → Developer mode → Load unpacked → select the PDM folder."
            }
            _ => {
                "Edge, Brave and Chromium: open the extensions page, turn on Developer mode, choose Load unpacked, then select the extension folder."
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

    /// Whether browser process already runs; running browsers keep
    /// original command line, so flag cannot be added.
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

    /// Extensions management page for unpacked loading.
    fn extensions_page(self) -> &'static str {
        match self {
            Self::Chrome | Self::Chromium => "chrome://extensions",
            Self::Edge => "edge://extensions",
            Self::Brave => "brave://extensions",
            Self::Firefox => "about:debugging",
        }
    }

    /// Open only the extensions page. Running browsers open a new tab.
    fn open_extensions_page(self) -> Result<(), String> {
        let exe = self
            .executable()
            .ok_or_else(|| format!("{} executable was not found", self.label()))?;
        std::process::Command::new(&exe)
            .arg(self.extensions_page())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("could not launch {}: {err}", self.label()))
    }

    /// Launch with the unpacked extension when the browser allows it.
    /// Chrome 137+ and running browsers get guided manual setup instead.
    fn inject_extension(self, extension: &Path) -> ExtensionAttempt {
        if self == Self::Firefox {
            return match self.open_extensions_page() {
                Ok(()) => ExtensionAttempt::manual(format!(
                    "Firefox: opened about:debugging — choose This Firefox → Load Temporary Add-on → manifest.json in {}",
                    extension.display()
                )),
                Err(err) => ExtensionAttempt::failed(err),
            };
        }
        let Some(exe) = self.executable() else {
            return ExtensionAttempt::failed(format!("{} executable was not found", self.label()));
        };
        let chrome_blocked =
            self == Self::Chrome && chrome_major_version(&exe).is_some_and(|major| major >= 137);
        if chrome_blocked || self.is_running() {
            return match self.open_extensions_page() {
                Ok(()) => ExtensionAttempt::manual(format!(
                    "{}: opened {} — turn on Developer mode, choose Load unpacked, and select {}",
                    self.label(),
                    self.extensions_page(),
                    extension.display()
                )),
                Err(err) => ExtensionAttempt::failed(err),
            };
        }
        let mut command = std::process::Command::new(&exe);
        command.arg(format!("--load-extension={}", extension.display()));
        command.arg(self.extensions_page());
        match command.spawn() {
            Ok(_) => ExtensionAttempt::loaded(format!("{}: extension loaded", self.label())),
            Err(err) => {
                ExtensionAttempt::failed(format!("could not launch {}: {err}", self.label()))
            }
        }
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

/// Outcome of one browser extension launch attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtensionOutcome {
    Loaded,
    Manual,
    Failed,
}

#[derive(Debug, Clone)]
struct ExtensionAttempt {
    outcome: ExtensionOutcome,
    note: String,
}

impl ExtensionAttempt {
    fn loaded(note: String) -> Self {
        Self {
            outcome: ExtensionOutcome::Loaded,
            note,
        }
    }

    fn manual(note: String) -> Self {
        Self {
            outcome: ExtensionOutcome::Manual,
            note,
        }
    }

    fn failed(note: String) -> Self {
        Self {
            outcome: ExtensionOutcome::Failed,
            note,
        }
    }
}

/// One row of the Settings → Browser panel.
#[derive(Debug, Clone)]
pub struct BrowserStatus {
    pub label: &'static str,
    pub installed: bool,
    pub registered: bool,
    /// No native-host beside exe (single-file copy): registration can
    /// never succeed; row says Host missing, not Needs repair.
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

    /// True when repairable here. Missing host binary needs full build,
    /// not re-registration.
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

/// True when exe runs from temp folder: paths change every launch,
/// registration breaks on cleanup; repair writes are churn.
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

/// First dotted number in version text, as a major version.
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
fn major_version_from_text(text: &str) -> Option<u32> {
    for token in text.split(|character: char| !(character.is_ascii_digit() || character == '.')) {
        if token.contains('.') {
            if let Ok(major) = token.split('.').next().unwrap_or_default().parse::<u32>() {
                return Some(major);
            }
        }
    }
    None
}

/// Major version of a Windows Chrome install, read from the version folder
/// next to `chrome.exe` (for example `Application\\151.0.7922.76`).
#[cfg(windows)]
fn chrome_major_version(exe: &Path) -> Option<u32> {
    let directory = exe.parent()?;
    let mut best: Option<u32> = None;
    for entry in std::fs::read_dir(directory).ok()?.flatten() {
        if let Some(major) = major_version_from_text(&entry.file_name().to_string_lossy()) {
            best = Some(best.map_or(major, |current| current.max(major)));
        }
    }
    best
}

/// Major version from the macOS bundle's `Info.plist`.
#[cfg(target_os = "macos")]
fn chrome_major_version(exe: &Path) -> Option<u32> {
    let plist = exe.parent()?.parent()?.join("Info.plist");
    let text = std::fs::read_to_string(plist).ok()?;
    let rest = text.split("CFBundleShortVersionString").nth(1)?;
    major_version_from_text(rest)
}

/// Major version from `chrome --version` on Linux.
#[cfg(target_os = "linux")]
fn chrome_major_version(exe: &Path) -> Option<u32> {
    let output = std::process::Command::new(exe)
        .arg("--version")
        .output()
        .ok()?;
    major_version_from_text(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn chrome_major_version(_exe: &Path) -> Option<u32> {
    None
}

/// Detection + registration state per browser; cheap enough for Settings
/// (path checks, one reg query per browser).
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

/// Guided manual setup: open the first installed browser's extensions
/// page and reveal the extracted extension folder beside it.
pub fn open_manual_extension_setup() -> Result<String, String> {
    let extension = native_host::ensure_embedded_extension()?;
    for browser in BrowserKind::ALL {
        if !browser.is_installed() {
            continue;
        }
        browser.open_extensions_page()?;
        let _ = crate::services::system::open_path(&extension);
        let instruction = if browser == BrowserKind::Firefox {
            "choose This Firefox → Load Temporary Add-on → manifest.json in the opened folder"
        } else {
            "turn on Developer mode, choose Load unpacked, and select the opened folder"
        };
        return Ok(format!(
            "{}: opened {}. {}",
            browser.label(),
            browser.extensions_page(),
            instruction
        ));
    }
    Err("No supported browser was found".to_string())
}

/// Full install: register host, extract extension, launch Chromium with
/// it loaded where supported; guide manual loading where required.
pub fn install_browser_integration() -> Result<String, String> {
    let base = native_host::install_native_host()?;
    let extension = native_host::ensure_embedded_extension()?;
    let mut notes: Vec<String> = Vec::new();
    let mut installed = 0usize;
    let mut failed = 0usize;
    let mut manual = false;
    for browser in BrowserKind::ALL {
        if !browser.is_installed() {
            continue;
        }
        installed += 1;
        let attempt = browser.inject_extension(&extension);
        match attempt.outcome {
            ExtensionOutcome::Loaded => notes.push(attempt.note),
            ExtensionOutcome::Manual => {
                manual = true;
                notes.push(attempt.note);
            }
            ExtensionOutcome::Failed => {
                failed += 1;
                notes.push(attempt.note);
            }
        }
    }
    if installed == 0 {
        notes.push("No supported browser was found".to_string());
        failed += 1;
    }
    if manual {
        let _ = crate::services::system::open_path(&extension);
        notes.push(format!("Extension folder opened: {}", extension.display()));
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

/// Repair missing/stale registrations at startup/after install; returns
/// repaired labels. Registration rewrite is idempotent, no extra privileges.
pub fn ensure_registered() -> Vec<&'static str> {
    let Some(host) = native_host::host_exe_path().filter(|path| path.exists()) else {
        return Vec::new();
    };
    if running_from_temp() {
        // Temp folder changes every launch; rewriting registration there
        // only creates dangling host path. Settings explains instead.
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

/// Extract `REG_SZ` value from `reg query /ve` output; value may contain
/// spaces, so take everything after type marker.
#[cfg(any(windows, test))]
fn reg_sz_from_output(text: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let (_, value) = line.split_once("REG_SZ")?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// True when manifest names this host and allows both extension IDs;
/// older-build manifests fail, enabling repair-after-update.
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
    fn extensions_pages_are_browser_specific() {
        assert_eq!(BrowserKind::Chrome.extensions_page(), "chrome://extensions");
        assert_eq!(BrowserKind::Edge.extensions_page(), "edge://extensions");
        assert_eq!(BrowserKind::Brave.extensions_page(), "brave://extensions");
        assert_eq!(
            BrowserKind::Chromium.extensions_page(),
            "chrome://extensions"
        );
        assert_eq!(BrowserKind::Firefox.extensions_page(), "about:debugging");
    }

    #[test]
    fn major_version_is_parsed_from_browser_text() {
        assert_eq!(
            major_version_from_text("Google Chrome 151.0.7922.76"),
            Some(151)
        );
        assert_eq!(major_version_from_text("151.0.7922.76"), Some(151));
        assert_eq!(major_version_from_text("no version here"), None);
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
