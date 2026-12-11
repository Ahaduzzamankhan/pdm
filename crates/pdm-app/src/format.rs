//! Display formatting, mirroring the former Svelte `format.ts` behavior.

use chrono::{DateTime, Datelike, Local};

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

pub fn format_bytes(bytes: Option<i64>) -> String {
    let Some(mut value) = bytes else {
        return "—".to_string();
    };
    if value <= 0 {
        return "0 B".to_string();
    }
    let mut unit = 0usize;
    while value >= 1024 && unit < UNITS.len() - 1 {
        value /= 1024;
        unit += 1;
    }
    let v = value as f64;
    // Recompute with the floating value for the sub-unit digits.
    let raw = bytes.unwrap() as f64;
    let scaled = raw / 1024f64.powi(unit as i32);
    let _ = v;
    let digits = if scaled >= 100.0 || unit == 0 {
        0
    } else if scaled >= 10.0 {
        1
    } else {
        2
    };
    format!("{scaled:.digits$} {}", UNITS[unit], digits = digits)
}

pub fn format_speed(bytes_per_second: i64) -> String {
    if bytes_per_second <= 0 {
        return "—".to_string();
    }
    format!("{}/s", format_bytes(Some(bytes_per_second)))
}

pub fn format_eta(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds.filter(|value| *value >= 0) else {
        return "—".to_string();
    };
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    let rest = seconds % 60;
    if minutes < 60 {
        return format!("{minutes}m {rest:02}s");
    }
    let hours = minutes / 60;
    let remaining_minutes = minutes % 60;
    format!("{hours}h {remaining_minutes}m")
}

pub fn format_date(iso: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_string();
    };
    let local: DateTime<Local> = DateTime::from(parsed);
    let now = Local::now();
    if local.year() == now.year() {
        local.format("%b %-d, %I:%M %p").to_string()
    } else {
        local.format("%b %-d, %Y, %I:%M %p").to_string()
    }
}

pub fn format_clock(iso: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_string();
    };
    let local: DateTime<Local> = DateTime::from(parsed);
    local.format("%I:%M %p").to_string()
}

/// Compact relative age for the Added column ("4m ago"); falls back to
/// the absolute date for old or unparsable timestamps.
pub fn format_relative(iso: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return format_date(iso);
    };
    let local: DateTime<Local> = DateTime::from(parsed);
    let secs = Local::now().signed_duration_since(local).num_seconds();
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 86400 * 30 {
        format!("{}d ago", secs / 86400)
    } else {
        format_date(iso)
    }
}

/// Average transfer rate since the download started. `—` when the start
/// time is unknown or no time has elapsed yet.
pub fn average_speed(
    downloaded: i64,
    started_at: Option<&str>,
    completed_at: Option<&str>,
) -> String {
    let Some(started) = started_at else {
        return "—".to_string();
    };
    let Ok(start) = DateTime::parse_from_rfc3339(started) else {
        return "—".to_string();
    };
    let end = completed_at
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .unwrap_or_else(|| chrono::Utc::now().fixed_offset());
    let elapsed = end.signed_duration_since(start).num_seconds();
    if elapsed < 1 || downloaded <= 0 {
        return "—".to_string();
    }
    format_speed(downloaded / elapsed)
}

/// Search predicate: case-insensitive substring over filename, URL, and
/// destination. `needle` must already be trimmed and lowercased.
pub fn matches_search(item: &crate::models::DownloadDto, needle: &str) -> bool {
    needle.is_empty()
        || item.file_name.to_lowercase().contains(needle)
        || item.url.to_lowercase().contains(needle)
        || item.destination.to_lowercase().contains(needle)
}

pub fn progress_of(downloaded: i64, total: Option<i64>) -> f64 {
    match total {
        Some(total) if total > 0 => (downloaded as f64 / total as f64).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

pub fn progress_label(status: &str, downloaded: i64, total: Option<i64>) -> String {
    if status == "completed" {
        return "100%".to_string();
    }
    match total {
        Some(total) if total > 0 => {
            format!(
                "{}%",
                (progress_of(downloaded, Some(total)) * 100.0).floor() as i64
            )
        }
        _ => {
            if downloaded > 0 {
                format_bytes(Some(downloaded))
            } else {
                "—".to_string()
            }
        }
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "queued" => "Queued",
        "connecting" => "Connecting",
        "downloading" => "Downloading",
        "paused" => "Paused",
        "completed" => "Completed",
        "failed" => "Failed",
        "canceled" => "Canceled",
        _ => "Unknown",
    }
}

pub fn is_active(status: &str) -> bool {
    matches!(status, "downloading" | "connecting")
}

pub fn can_resume(status: &str) -> bool {
    matches!(status, "paused" | "failed" | "canceled")
}

pub fn short_path(path: &str, max_length: usize) -> String {
    if path.chars().count() <= max_length {
        return path.to_string();
    }
    let chars: Vec<char> = path.chars().collect();
    let head_len = max_length / 2 - 2;
    let tail_len = max_length / 2 + 1;
    let head: String = chars.iter().take(head_len).collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_speed() {
        assert_eq!(format_bytes(None), "—");
        assert_eq!(format_bytes(Some(0)), "0 B");
        assert_eq!(format_bytes(Some(512)), "512 B");
        assert_eq!(format_bytes(Some(2048)), "2.00 KB");
        assert_eq!(format_speed(1024), "1.00 KB/s");
        assert_eq!(format_speed(0), "—");
    }

    #[test]
    fn formats_eta_and_progress() {
        assert_eq!(format_eta(Some(5)), "5s");
        assert_eq!(format_eta(Some(125)), "2m 05s");
        assert_eq!(format_eta(Some(3725)), "1h 2m");
        assert_eq!(average_speed(0, None, None), "—");
        assert_eq!(
            average_speed(
                20_971_520,
                Some("2026-01-01T00:00:00Z"),
                Some("2026-01-01T00:00:10Z")
            ),
            "2.00 MB/s"
        );
        assert_eq!(progress_label("completed", 0, None), "100%");
        assert_eq!(progress_label("downloading", 50, Some(100)), "50%");
        assert!(is_active("downloading"));
        assert!(can_resume("paused"));
        assert!(!can_resume("completed"));
    }

    #[test]
    fn search_matches_filename_url_and_destination() {
        let item = crate::models::DownloadDto {
            id: "1".to_string(),
            url: "https://example.com/releases/Ubuntu-24.04.iso".to_string(),
            final_url: None,
            file_name: "Ubuntu-24.04.iso".to_string(),
            destination: "/home/user/Downloads/PDM/Ubuntu-24.04.iso".to_string(),
            directory: "/home/user/Downloads/PDM".to_string(),
            category_id: None,
            category: None,
            total_bytes: Some(1024),
            downloaded_bytes: 10,
            status: "paused".to_string(),
            error: None,
            supports_ranges: true,
            connections: 8,
            active_connections: 0,
            speed: 0,
            eta_secs: None,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            started_at: None,
            completed_at: None,
            scheduled_at: None,
            queued: false,
            segments: Vec::new(),
            mirrors: Vec::new(),
            speed_limit: None,
        };
        assert!(matches_search(&item, ""));
        assert!(matches_search(&item, "ubuntu"));
        assert!(matches_search(&item, "24.04.iso"));
        assert!(matches_search(&item, "example.com"));
        assert!(matches_search(&item, "downloads/pdm"));
        assert!(!matches_search(&item, "windows"));
        assert!(!matches_search(&item, "fedora"));
    }
}
