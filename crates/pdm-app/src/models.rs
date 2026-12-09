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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            download_directory: String::new(),
            max_concurrent: 3,
            max_connections: 16,
            max_total_connections: 64,
            global_speed_limit: None,
            theme: "system".to_string(),
            start_queued_automatically: true,
            notifications_enabled: true,
            auto_check_updates: true,
            last_update_check: None,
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
                if self.notifications_enabled {
                    "1"
                } else {
                    "0"
                }
                .to_string(),
            ),
            (
                "auto_check_updates",
                if self.auto_check_updates {
                    "1"
                } else {
                    "0"
                }
                .to_string(),
            ),
            (
                "last_update_check",
                self.last_update_check.clone().unwrap_or_default(),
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
        self.global_speed_limit = self.global_speed_limit.filter(|value| *value > 0);
        if let Some(last) = &self.last_update_check
            && chrono::DateTime::parse_from_rfc3339(last).is_err()
        {
            self.last_update_check = None;
        }
    }
}
