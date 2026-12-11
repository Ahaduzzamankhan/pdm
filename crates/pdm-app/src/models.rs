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
    pub start_queued_automatically: bool,
    /// Show in-app toast notifications (errors are always shown).
    pub notifications_enabled: bool,
    /// Check for updates shortly after startup.
    pub auto_check_updates: bool,
    /// RFC 3339 timestamp of the last successful update check.
    pub last_update_check: Option<String>,
    /// Optional proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`);
    /// empty means direct connections.
    pub proxy: String,
    /// When enabled, copying a download link opens the add dialog prefilled.
    pub clipboard_capture: bool,
    /// What to do when a download completes: `none`, `open_folder`,
    /// `open_file`, or `shutdown`.
    pub completion_action: String,
    /// Automatically extract downloaded archives after completion.
    pub auto_extract: bool,
    /// Scan completed downloads with Windows Defender (best-effort).
    pub scan_after_download: bool,
    /// Daily auto-pause time `HH:MM` (empty = off).
    pub schedule_pause_time: String,
    /// Daily auto-resume time `HH:MM` (empty = off).
    pub schedule_resume_time: String,
    /// Window close button behavior: `tray` (minimize to tray, default)
    /// or `exit` (quit the application).
    pub close_behavior: String,
    /// Last window geometry, restored at startup. `None` = default placement.
    pub window_x: Option<i64>,
    pub window_y: Option<i64>,
    pub window_width: Option<i64>,
    pub window_height: Option<i64>,
    pub window_maximized: bool,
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
            start_queued_automatically: true,
            notifications_enabled: true,
            auto_check_updates: true,
            last_update_check: None,
            proxy: String::new(),
            clipboard_capture: false,
            completion_action: "none".to_string(),
            auto_extract: false,
            scan_after_download: false,
            schedule_pause_time: String::new(),
            schedule_resume_time: String::new(),
            close_behavior: "tray".to_string(),
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            window_maximized: false,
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
            (
                "last_update_check",
                self.last_update_check.clone().unwrap_or_default(),
            ),
            ("proxy", self.proxy.clone()),
            (
                "clipboard_capture",
                if self.clipboard_capture { "1" } else { "0" }.to_string(),
            ),
            ("completion_action", self.completion_action.clone()),
            (
                "auto_extract",
                if self.auto_extract { "1" } else { "0" }.to_string(),
            ),
            (
                "scan_after_download",
                if self.scan_after_download { "1" } else { "0" }.to_string(),
            ),
            ("schedule_pause_time", self.schedule_pause_time.clone()),
            ("schedule_resume_time", self.schedule_resume_time.clone()),
            ("close_behavior", self.close_behavior.clone()),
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
                "window_maximized",
                if self.window_maximized { "1" } else { "0" }.to_string(),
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
            "start_queued_automatically" => {
                self.start_queued_automatically = value == "1" || value == "true";
            }
            "notifications_enabled" => {
                self.notifications_enabled = value == "1" || value == "true";
            }
            "auto_check_updates" => {
                self.auto_check_updates = value == "1" || value == "true";
            }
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
            "completion_action" => self.completion_action = value.to_string(),
            "auto_extract" => self.auto_extract = value == "1" || value == "true",
            "scan_after_download" => {
                self.scan_after_download = value == "1" || value == "true";
            }
            "schedule_pause_time" => self.schedule_pause_time = value.to_string(),
            "schedule_resume_time" => self.schedule_resume_time = value.to_string(),
            "close_behavior" => {
                if matches!(value, "tray" | "exit") {
                    self.close_behavior = value.to_string();
                }
            }
            "window_x" => self.window_x = value.parse::<i64>().ok(),
            "window_y" => self.window_y = value.parse::<i64>().ok(),
            "window_width" => self.window_width = value.parse::<i64>().ok(),
            "window_height" => self.window_height = value.parse::<i64>().ok(),
            "window_maximized" => {
                self.window_maximized = value == "1" || value == "true";
            }
            _ => {}
        }
    }

    /// Clamp anything a user or a stale config could have produced.
    pub fn normalize(&mut self) {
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
        if !matches!(self.close_behavior.as_str(), "tray" | "exit") {
            self.close_behavior = "tray".to_string();
        }
        if let Some(width) = self.window_width {
            self.window_width = Some(width.clamp(880, 7680));
        }
        if let Some(height) = self.window_height {
            self.window_height = Some(height.clamp(560, 4320));
        }
        self.global_speed_limit = self.global_speed_limit.filter(|value| *value > 0);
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
        self.proxy = if proxy.is_empty()
            || proxy.starts_with("http://")
            || proxy.starts_with("https://")
            || proxy.starts_with("socks5://")
            || proxy.starts_with("socks5h://")
        {
            proxy
        } else {
            String::new()
        };
        self.schedule_pause_time = valid_hhmm(&self.schedule_pause_time).unwrap_or_default();
        self.schedule_resume_time = valid_hhmm(&self.schedule_resume_time).unwrap_or_default();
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
}

#[cfg(test)]
mod tests {
    use super::AppSettings;

    #[test]
    fn close_behavior_and_window_roundtrip() {
        let mut settings = AppSettings::default();
        settings.close_behavior = "exit".to_string();
        settings.window_x = Some(120);
        settings.window_y = Some(-40);
        settings.window_width = Some(1440);
        settings.window_height = Some(900);
        settings.window_maximized = true;

        let mut restored = AppSettings::default();
        for (key, value) in settings.entries() {
            restored.apply(key, &value);
        }
        restored.normalize();
        assert_eq!(restored.close_behavior, "exit");
        assert_eq!(restored.window_x, Some(120));
        assert_eq!(restored.window_y, Some(-40));
        assert_eq!(restored.window_width, Some(1440));
        assert_eq!(restored.window_height, Some(900));
        assert!(restored.window_maximized);
    }

    #[test]
    fn invalid_close_behavior_and_tiny_window_are_normalized() {
        let mut settings = AppSettings::default();
        settings.apply("close_behavior", "bogus");
        settings.apply("window_width", "10");
        settings.apply("window_height", "10");
        settings.normalize();
        assert_eq!(settings.close_behavior, "tray");
        assert_eq!(settings.window_width, Some(880));
        assert_eq!(settings.window_height, Some(560));
    }
}
