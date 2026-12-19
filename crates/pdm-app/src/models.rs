//! Data shapes exchanged between the background service and the GPUI view.

use serde::{Deserialize, Serialize};

/// Hard ceiling for sockets across all downloads, whatever the settings say.
pub const MAX_TOTAL_CONNECTIONS: u32 = 128;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentDto {
    pub index: i64,
    pub start: i64,
    pub end: i64,
    pub downloaded: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadDto {
    pub id: String,
    pub url: String,
    pub final_url: Option<String>,
    pub file_name: String,
    pub destination: String,
    pub directory: String,
    pub category_id: Option<i64>,
    pub category: Option<String>,
    pub total_bytes: Option<i64>,
    pub downloaded_bytes: i64,
    pub status: String,
    pub error: Option<String>,
    pub supports_ranges: bool,
    pub connections: i64,
    pub active_connections: i64,
    pub speed: i64,
    pub eta_secs: Option<i64>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub scheduled_at: Option<String>,
    pub queued: bool,
    pub segments: Vec<SegmentDto>,
    pub mirrors: Vec<String>,
    pub speed_limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeDto {
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub content_type: Option<String>,
    pub total_bytes: Option<i64>,
    pub supports_ranges: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: i64,
    pub name: String,
    pub extensions: String,
    pub directory: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueInfo {
    pub pending: i64,
    pub active: i64,
    pub max_concurrent: i64,
    pub global_speed_limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDto {
    pub id: i64,
    pub download_id: String,
    pub file_name: String,
    pub url: String,
    pub destination: String,
    pub total_bytes: Option<i64>,
    pub status: String,
    pub occurred_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub download_directory: String,
    pub database_path: String,
    pub log_directory: String,
    pub os: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub download_directory: String,
    pub max_concurrent: usize,
    pub max_connections: u32,
    /// Ceiling on live sockets across every running download. Keeps three
    /// parallel downloads from opening three times the per-file maximum.
    pub max_total_connections: u32,
    /// Bytes per second; `None` means unlimited.
    pub global_speed_limit: Option<u64>,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// UI language tag; system resolves from environment.
    pub locale: String,
    /// Reduced-motion preference: collapse every non-essential transition
    /// to a single frame. Engine progress is unaffected.
    pub reduce_motion: bool,
    /// Smooth (eased) mouse-wheel/trackpad scrolling. When off, wheel
    /// events scroll natively/instantly.
    pub scroll_smoothing: bool,
    pub start_queued_automatically: bool,
    /// Show in-app toast notifications (errors are always shown).
    pub notifications_enabled: bool,
    /// Check for updates shortly after startup.
    pub auto_check_updates: bool,
    /// Update channel: `release`, `prerelease`, `beta`, or `alpha`.
    pub update_channel: String,
    /// Show the frosted corner overlay with active download progress.
    pub download_overlay: bool,
    /// Overlay presentation: `docked`, `floating`, or `pill`.
    pub overlay_mode: String,
    /// Dock corner: `bottom_right`, `bottom_left`, `top_right`, or `top_left`.
    pub overlay_corner: String,
    /// Frost strength: `subtle`, `standard`, or `heavy`.
    pub overlay_frost: String,
    /// Saved floating overlay position; `None` = default placement.
    pub overlay_x: Option<i64>,
    pub overlay_y: Option<i64>,
    /// RFC 3339 timestamp of the last successful update check.
    pub last_update_check: Option<String>,
    /// Optional proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`);
    /// empty means direct connections.
    pub proxy: String,
    /// When enabled, copying a download link offers it in PDM.
    pub clipboard_capture: bool,
    /// Comma-separated hosts (or suffixes) PDM may offer. Empty = any host.
    pub clipboard_capture_hosts: String,
    /// Comma-separated file extensions PDM may offer. Empty = any extension.
    pub clipboard_capture_extensions: String,
    /// Ordered download rules as JSON (see `rules::RuleSet`). Empty = none.
    pub download_rules: String,
    /// Download profiles as JSON (see `profiles::ProfileBook`). Empty = default.
    pub download_profiles: String,
    /// What to do when a download completes: `none`, `open_folder`,
    /// `open_file`, or `shutdown`.
    pub completion_action: String,
    /// Automatically extract downloaded archives after completion.
    pub auto_extract: bool,
    /// Scan completed downloads with Windows Defender (best-effort).
    pub scan_after_download: bool,
    /// Retry failed downloads automatically, with exponential backoff.
    pub auto_retry: bool,
    /// Tries per download, first try included.
    pub retry_max_attempts: u32,
    /// Restart a transfer that moves no bytes for this many seconds.
    /// 0 disables stall recovery.
    pub stall_timeout_secs: u32,
    /// Daily auto-pause time `HH:MM` (empty = off).
    pub schedule_pause_time: String,
    /// Daily auto-resume time `HH:MM` (empty = off).
    pub schedule_resume_time: String,
    /// Bandwidth windows `HH:MM-HH:MM=KB/s`, comma separated (empty = off).
    pub bandwidth_schedule: String,
    /// Last window geometry, restored at startup. `None` = default placement.
    pub window_x: Option<i64>,
    pub window_y: Option<i64>,
    pub window_width: Option<i64>,
    pub window_height: Option<i64>,
    /// Hiding on close keeps process/engine running; off makes close exit PDM.
    pub minimize_to_tray: bool,
    /// Start with only the tray icon visible.
    pub start_minimized_to_tray: bool,
    /// Show native tray balloons for completed and failed downloads.
    pub tray_notifications: bool,
    /// Include progress in tray balloons.
    pub tray_progress: bool,
    /// Register PDM in the per-user Windows Run key.
    pub start_with_windows: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            download_directory: String::new(),
            max_concurrent: 3,
            max_connections: 32,
            max_total_connections: 64,
            global_speed_limit: None,
            theme: "system".to_string(),
            locale: "system".to_string(),
            reduce_motion: false,
            scroll_smoothing: true,
            start_queued_automatically: true,
            notifications_enabled: true,
            auto_check_updates: true,
            update_channel: "release".to_string(),
            download_overlay: true,
            overlay_mode: "docked".to_string(),
            overlay_corner: "bottom_right".to_string(),
            overlay_frost: "heavy".to_string(),
            overlay_x: None,
            overlay_y: None,
            last_update_check: None,
            proxy: String::new(),
            clipboard_capture: false,
            clipboard_capture_hosts: String::new(),
            clipboard_capture_extensions: String::new(),
            download_rules: String::new(),
            download_profiles: String::new(),
            completion_action: "none".to_string(),
            auto_extract: false,
            scan_after_download: false,
            auto_retry: true,
            retry_max_attempts: 3,
            stall_timeout_secs: 45,
            schedule_pause_time: String::new(),
            schedule_resume_time: String::new(),
            bandwidth_schedule: String::new(),
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            minimize_to_tray: true,
            start_minimized_to_tray: false,
            tray_notifications: true,
            tray_progress: false,
            start_with_windows: false,
        }
    }
}

impl AppSettings {
    /// Persisted key/value pairs. Scalars are stored as plain text so the
    /// settings table stays readable and migration-free.
    pub fn entries(&self) -> Vec<(&'static str, String)> {
        vec![
            ("download_directory", self.download_directory.clone()),
            ("max_concurrent", self.max_concurrent.to_string()),
            ("max_connections", self.max_connections.to_string()),
            (
                "max_total_connections",
                self.max_total_connections.to_string(),
            ),
            (
                "global_speed_limit",
                self.global_speed_limit
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            ("theme", self.theme.clone()),
            ("locale", self.locale.clone()),
            (
                "reduce_motion",
                if self.reduce_motion { "1" } else { "0" }.to_string(),
            ),
            (
                "scroll_smoothing",
                if self.scroll_smoothing { "1" } else { "0" }.to_string(),
            ),
            (
                "start_queued_automatically",
                if self.start_queued_automatically {
                    "1"
                } else {
                    "0"
                }
                .to_string(),
            ),
            (
                "notifications_enabled",
                if self.notifications_enabled { "1" } else { "0" }.to_string(),
            ),
            (
                "auto_check_updates",
                if self.auto_check_updates { "1" } else { "0" }.to_string(),
            ),
            ("update_channel", self.update_channel.clone()),
            (
                "download_overlay",
                if self.download_overlay { "1" } else { "0" }.to_string(),
            ),
            ("overlay_mode", self.overlay_mode.clone()),
            ("overlay_corner", self.overlay_corner.clone()),
            ("overlay_frost", self.overlay_frost.clone()),
            (
                "overlay_x",
                self.overlay_x
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "overlay_y",
                self.overlay_y
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "last_update_check",
                self.last_update_check.clone().unwrap_or_default(),
            ),
            ("proxy", self.proxy.clone()),
            (
                "clipboard_capture",
                if self.clipboard_capture { "1" } else { "0" }.to_string(),
            ),
            (
                "clipboard_capture_hosts",
                self.clipboard_capture_hosts.clone(),
            ),
            (
                "clipboard_capture_extensions",
                self.clipboard_capture_extensions.clone(),
            ),
            ("download_rules", self.download_rules.clone()),
            ("download_profiles", self.download_profiles.clone()),
            ("completion_action", self.completion_action.clone()),
            (
                "auto_extract",
                if self.auto_extract { "1" } else { "0" }.to_string(),
            ),
            (
                "scan_after_download",
                if self.scan_after_download { "1" } else { "0" }.to_string(),
            ),
            (
                "auto_retry",
                if self.auto_retry { "1" } else { "0" }.to_string(),
            ),
            ("retry_max_attempts", self.retry_max_attempts.to_string()),
            ("stall_timeout_secs", self.stall_timeout_secs.to_string()),
            ("schedule_pause_time", self.schedule_pause_time.clone()),
            ("schedule_resume_time", self.schedule_resume_time.clone()),
            ("bandwidth_schedule", self.bandwidth_schedule.clone()),
            (
                "window_x",
                self.window_x
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "window_y",
                self.window_y
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "window_width",
                self.window_width
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "window_height",
                self.window_height
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            (
                "minimize_to_tray",
                if self.minimize_to_tray { "1" } else { "0" }.to_string(),
            ),
            (
                "start_minimized_to_tray",
                if self.start_minimized_to_tray {
                    "1"
                } else {
                    "0"
                }
                .to_string(),
            ),
            (
                "tray_notifications",
                if self.tray_notifications { "1" } else { "0" }.to_string(),
            ),
            (
                "tray_progress",
                if self.tray_progress { "1" } else { "0" }.to_string(),
            ),
            (
                "start_with_windows",
                if self.start_with_windows { "1" } else { "0" }.to_string(),
            ),
        ]
    }

    pub fn apply(&mut self, key: &str, value: &str) {
        match key {
            "download_directory" => self.download_directory = value.to_string(),
            "max_concurrent" => {
                if let Ok(parsed) = value.parse::<usize>() {
                    self.max_concurrent = parsed.clamp(1, 16);
                }
            }
            "max_connections" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    self.max_connections = parsed.clamp(1, download_engine::MAX_CONNECTIONS);
                }
            }
            "max_total_connections" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    self.max_total_connections = parsed.clamp(2, MAX_TOTAL_CONNECTIONS);
                }
            }
            "global_speed_limit" => {
                self.global_speed_limit = value.parse::<u64>().ok().filter(|value| *value > 0);
            }
            "theme" => {
                if matches!(value, "system" | "light" | "dark") {
                    self.theme = value.to_string();
                }
            }
            "locale" => {
                self.locale = value.trim().to_string();
            }
            "reduce_motion" => {
                self.reduce_motion = value == "1" || value == "true";
            }
            "scroll_smoothing" => {
                self.scroll_smoothing = value == "1" || value == "true";
            }
            "start_queued_automatically" => {
                self.start_queued_automatically = value == "1" || value == "true";
            }
            "notifications_enabled" => {
                self.notifications_enabled = value == "1" || value == "true";
            }
            "auto_check_updates" => {
                self.auto_check_updates = value == "1" || value == "true";
            }
            "update_channel" => {
                let channel = value.trim().to_ascii_lowercase();
                if matches!(
                    channel.as_str(),
                    "release" | "stable" | "prerelease" | "beta" | "alpha"
                ) {
                    self.update_channel = if channel == "stable" {
                        "release".to_string()
                    } else {
                        channel
                    };
                }
            }
            "download_overlay" => {
                self.download_overlay = value == "1" || value == "true";
            }
            "overlay_mode" => {
                if matches!(value, "docked" | "floating" | "pill") {
                    self.overlay_mode = value.to_string();
                }
            }
            "overlay_corner" => {
                if matches!(
                    value,
                    "bottom_right" | "bottom_left" | "top_right" | "top_left"
                ) {
                    self.overlay_corner = value.to_string();
                }
            }
            "overlay_frost" => {
                if matches!(value, "subtle" | "standard" | "heavy") {
                    self.overlay_frost = value.to_string();
                }
            }
            "overlay_x" => self.overlay_x = value.parse::<i64>().ok(),
            "overlay_y" => self.overlay_y = value.parse::<i64>().ok(),
            "last_update_check" => {
                self.last_update_check = chrono::DateTime::parse_from_rfc3339(value)
                    .ok()
                    .filter(|_| !value.is_empty())
                    .map(|value| value.to_rfc3339());
            }
            "proxy" => self.proxy = value.to_string(),
            "clipboard_capture" => {
                self.clipboard_capture = value == "1" || value == "true";
            }
            "clipboard_capture_hosts" => {
                self.clipboard_capture_hosts = value.trim().to_ascii_lowercase();
            }
            "clipboard_capture_extensions" => {
                self.clipboard_capture_extensions = value.trim().to_ascii_lowercase();
            }
            "download_rules" => self.download_rules = value.to_string(),
            "download_profiles" => self.download_profiles = value.to_string(),
            "completion_action" => self.completion_action = value.to_string(),
            "auto_extract" => self.auto_extract = value == "1" || value == "true",
            "scan_after_download" => {
                self.scan_after_download = value == "1" || value == "true";
            }
            "auto_retry" => self.auto_retry = value == "1" || value == "true",
            "retry_max_attempts" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    self.retry_max_attempts = parsed.clamp(1, 10);
                }
            }
            "stall_timeout_secs" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    self.stall_timeout_secs = parsed.clamp(0, 3600);
                }
            }
            "schedule_pause_time" => self.schedule_pause_time = value.to_string(),
            "schedule_resume_time" => self.schedule_resume_time = value.to_string(),
            "bandwidth_schedule" => self.bandwidth_schedule = value.trim().to_string(),
            "window_x" => self.window_x = value.parse::<i64>().ok(),
            "window_y" => self.window_y = value.parse::<i64>().ok(),
            "window_width" => self.window_width = value.parse::<i64>().ok(),
            "window_height" => self.window_height = value.parse::<i64>().ok(),
            "minimize_to_tray" => self.minimize_to_tray = value == "1" || value == "true",
            "start_minimized_to_tray" => {
                self.start_minimized_to_tray = value == "1" || value == "true"
            }
            "tray_notifications" => self.tray_notifications = value == "1" || value == "true",
            "tray_progress" => self.tray_progress = value == "1" || value == "true",
            "start_with_windows" => self.start_with_windows = value == "1" || value == "true",
            _ => {}
        }
    }

    /// Clamp anything a user or a stale config could have produced.
    pub fn normalize(&mut self) {
        self.download_directory = self.download_directory.trim().to_string();
        if !self.download_directory.is_empty()
            && !std::path::Path::new(&self.download_directory).is_absolute()
        {
            self.download_directory = String::new();
        }
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.max_connections = self
            .max_connections
            .clamp(1, download_engine::MAX_CONNECTIONS);
        self.max_total_connections = self
            .max_total_connections
            .clamp(self.max_connections.max(2), MAX_TOTAL_CONNECTIONS);
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            self.theme = "system".to_string();
        }
        if !matches!(
            self.update_channel.as_str(),
            "release" | "prerelease" | "beta" | "alpha"
        ) {
            self.update_channel = "release".to_string();
        }
        if !matches!(self.overlay_mode.as_str(), "docked" | "floating" | "pill") {
            self.overlay_mode = "docked".to_string();
        }
        if !matches!(
            self.overlay_corner.as_str(),
            "bottom_right" | "bottom_left" | "top_right" | "top_left"
        ) {
            self.overlay_corner = "bottom_right".to_string();
        }
        if !matches!(self.overlay_frost.as_str(), "subtle" | "standard" | "heavy") {
            self.overlay_frost = "heavy".to_string();
        }
        if let Some(width) = self.window_width {
            self.window_width = Some(width.clamp(880, 7680));
        }
        if let Some(height) = self.window_height {
            self.window_height = Some(height.clamp(560, 4320));
        }
        self.overlay_x = self.overlay_x.map(|value| value.clamp(-100_000, 100_000));
        self.overlay_y = self.overlay_y.map(|value| value.clamp(-100_000, 100_000));
        self.global_speed_limit = self.global_speed_limit.filter(|value| *value > 0);
        self.retry_max_attempts = self.retry_max_attempts.clamp(1, 10);
        self.stall_timeout_secs = self.stall_timeout_secs.min(3600);
        if let Some(last) = &self.last_update_check
            && chrono::DateTime::parse_from_rfc3339(last).is_err()
        {
            self.last_update_check = None;
        }
        if !matches!(
            self.completion_action.as_str(),
            "none" | "open_folder" | "open_file" | "shutdown"
        ) {
            self.completion_action = "none".to_string();
        }
        let proxy = self.proxy.trim().to_string();
        let proxy_ok = proxy.is_empty()
            || url::Url::parse(&proxy).is_ok_and(|parsed| {
                matches!(parsed.scheme(), "http" | "https" | "socks5" | "socks5h")
                    && parsed.host_str().is_some_and(|host| !host.is_empty())
            });
        self.proxy = if proxy_ok { proxy } else { String::new() };
        self.schedule_pause_time = valid_hhmm(&self.schedule_pause_time).unwrap_or_default();
        self.schedule_resume_time = valid_hhmm(&self.schedule_resume_time).unwrap_or_default();
        self.clipboard_capture_hosts = self.clipboard_capture_hosts.trim().to_ascii_lowercase();
        self.clipboard_capture_extensions = self
            .clipboard_capture_extensions
            .trim()
            .to_ascii_lowercase();
        if self.locale.trim().is_empty() || self.locale.len() > 32 {
            self.locale = "system".to_string();
        }
    }
}

/// Parse an `H:MM`/`HH:MM` time into normalized zero-padded `HH:MM`.
pub fn valid_hhmm(value: &str) -> Option<String> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(format!("{hour:02}:{minute:02}"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoProbeDto {
    pub title: String,
    pub duration: Option<i64>,
    /// Highest resolution yt-dlp found for this video (e.g. 1080).
    pub max_height: Option<u32>,
    /// Approximate size of the best video + audio streams, in bytes.
    pub size_bytes: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::AppSettings;

    #[test]
    fn window_roundtrip() {
        let settings = AppSettings {
            window_x: Some(120),
            window_y: Some(-40),
            window_width: Some(1440),
            window_height: Some(900),
            ..Default::default()
        };

        let mut restored = AppSettings::default();
        for (key, value) in settings.entries() {
            restored.apply(key, &value);
        }
        restored.normalize();
        assert_eq!(restored.window_x, Some(120));
        assert_eq!(restored.window_y, Some(-40));
        assert_eq!(restored.window_width, Some(1440));
        assert_eq!(restored.window_height, Some(900));
        assert!(restored.minimize_to_tray);
        assert!(restored.tray_notifications);
        assert!(!restored.start_minimized_to_tray);
    }

    #[test]
    fn tray_preferences_round_trip() {
        let settings = AppSettings {
            minimize_to_tray: false,
            start_minimized_to_tray: true,
            tray_notifications: false,
            tray_progress: true,
            start_with_windows: true,
            ..Default::default()
        };

        let mut restored = AppSettings::default();
        for (key, value) in settings.entries() {
            restored.apply(key, &value);
        }
        restored.normalize();
        assert!(!restored.minimize_to_tray);
        assert!(restored.start_minimized_to_tray);
        assert!(!restored.tray_notifications);
        assert!(restored.tray_progress);
        assert!(restored.start_with_windows);
    }

    #[test]
    fn update_channel_and_overlay_round_trip() {
        let settings = AppSettings {
            update_channel: "beta".to_string(),
            download_overlay: false,
            overlay_mode: "floating".to_string(),
            overlay_corner: "top_left".to_string(),
            overlay_frost: "subtle".to_string(),
            overlay_x: Some(640),
            overlay_y: Some(-12),
            ..Default::default()
        };
        let mut restored = AppSettings::default();
        for (key, value) in settings.entries() {
            restored.apply(key, &value);
        }
        restored.normalize();
        assert_eq!(restored.update_channel, "beta");
        assert!(!restored.download_overlay);
        assert_eq!(restored.overlay_mode, "floating");
        assert_eq!(restored.overlay_corner, "top_left");
        assert_eq!(restored.overlay_frost, "subtle");
        assert_eq!(restored.overlay_x, Some(640));
        assert_eq!(restored.overlay_y, Some(-12));

        let mut bogus = AppSettings::default();
        bogus.apply("update_channel", "nightly");
        bogus.apply("overlay_mode", "sideways");
        bogus.apply("overlay_corner", "middle");
        bogus.apply("overlay_frost", "solid");
        bogus.normalize();
        assert_eq!(bogus.update_channel, "release");
        assert_eq!(bogus.overlay_mode, "docked");
        assert_eq!(bogus.overlay_corner, "bottom_right");
        assert_eq!(bogus.overlay_frost, "heavy");
    }

    #[test]
    fn relative_download_directory_is_cleared() {
        let mut settings = AppSettings::default();
        settings.apply("download_directory", "relative/dir");
        settings.normalize();
        assert_eq!(settings.download_directory, "");
        let absolute = std::env::temp_dir().join("pdm-dir");
        settings.apply("download_directory", &absolute.to_string_lossy());
        settings.normalize();
        assert_eq!(settings.download_directory, absolute.to_string_lossy());
    }

    #[test]
    fn proxy_must_parse_with_a_host() {
        let mut settings = AppSettings::default();
        settings.apply("proxy", "http://");
        settings.normalize();
        assert_eq!(settings.proxy, "");
        settings.apply("proxy", "HTTP://127.0.0.1:8080");
        settings.normalize();
        assert_eq!(settings.proxy, "HTTP://127.0.0.1:8080");
        settings.apply("proxy", "socks5://user:pass@host:1080");
        settings.normalize();
        assert_eq!(settings.proxy, "socks5://user:pass@host:1080");
        settings.apply("proxy", "ftp://host:21");
        settings.normalize();
        assert_eq!(settings.proxy, "");
    }

    #[test]
    fn tiny_window_is_normalized() {
        let mut settings = AppSettings::default();
        settings.apply("window_width", "10");
        settings.apply("window_height", "10");
        settings.normalize();
        assert_eq!(settings.window_width, Some(880));
        assert_eq!(settings.window_height, Some(560));
    }
}
