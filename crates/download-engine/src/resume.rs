//! Safe file placement and resume validation.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::segments::{SegmentState, SegmentTable};

/// In-flight suffix: partials never named like final artifact, so crashed
/// downloads can't masquerade complete.
pub const PART_SUFFIX: &str = ".pdm-part";

const RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Make a candidate string usable as a Windows file name on any filesystem.
pub fn sanitize_file_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        let mapped = match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20
                || c == '\u{7f}'
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') =>
            {
                '_'
            }
            c => c,
        };
        out.push(mapped);
    }
    // Windows trims trailing dots and spaces from names.
    let out = out.trim_end_matches(['.', ' ']).trim_start();
    if out.is_empty() {
        return "download".to_string();
    }
    let stem = out.split('.').next().unwrap_or(out).to_ascii_lowercase();
    let stem = stem.trim_end_matches(' ');
    if RESERVED_NAMES.contains(&stem) {
        return format!("_{out}");
    }
    // Keep well below the 260 character path limit.
    if out.chars().count() > 150 {
        let truncated: String = out.chars().take(150).collect();
        let truncated = truncated.trim_end_matches(['.', ' ']);
        if truncated.is_empty() {
            return "download".to_string();
        }
        return truncated.to_string();
    }
    out.to_string()
}

pub fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string())
}

pub fn directory_of(path: &Path) -> PathBuf {
    path.parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Path of the temporary file used while a download is in flight.
pub fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string());
    name.push_str(PART_SUFFIX);
    destination.with_file_name(name)
}

/// Never overwrite an existing file: pick `name (1).ext`, `name (2).ext`, ...
pub fn unique_destination(directory: &Path, file_name: &str) -> PathBuf {
    let candidate = directory.join(file_name);
    if !candidate.exists() && !part_path(&candidate).exists() {
        return candidate;
    }
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());
    let extension = path.extension().map(|s| s.to_string_lossy().into_owned());
    for index in 1..10_000 {
        let name = match &extension {
            Some(extension) => format!("{stem} ({index}).{extension}"),
            None => format!("{stem} ({index})"),
        };
        let candidate = directory.join(name);
        if !candidate.exists() && !part_path(&candidate).exists() {
            return candidate;
        }
    }
    directory.join(format!("{stem}-{}.dl", std::process::id()))
}

/// Persisted state needed to continue a download after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeRecord {
    pub total_bytes: Option<u64>,
    pub etag: Option<String>,
    pub segments: Vec<SegmentState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeVerdict {
    /// Remote resource matches the recorded state; continue where we left off.
    Continue,
    /// Remote resource changed or cannot be verified; start from zero.
    Restart(&'static str),
}

/// Validate persisted progress against a fresh probe of the remote resource.
pub fn verify_resume(
    remote_total: Option<u64>,
    remote_etag: Option<&str>,
    record: &ResumeRecord,
) -> ResumeVerdict {
    verify_resume_with(remote_total, remote_etag, true, record)
}

/// Same check, plus refuses offset reuse when server dropped range
/// support; single stream can't continue segmented map.
pub fn verify_resume_with(
    remote_total: Option<u64>,
    remote_etag: Option<&str>,
    supports_ranges: bool,
    record: &ResumeRecord,
) -> ResumeVerdict {
    let Some(record_total) = record.total_bytes else {
        return ResumeVerdict::Restart("no recorded size");
    };
    if !supports_ranges && record.segments.len() > 1 {
        return ResumeVerdict::Restart("server stopped supporting ranges");
    }
    let Some(remote_total) = remote_total else {
        return ResumeVerdict::Restart("server no longer reports a size");
    };
    if record_total != remote_total {
        return ResumeVerdict::Restart("remote size changed");
    }
    if let (Some(recorded), Some(remote)) = (record.etag.as_deref(), remote_etag) {
        // Compare weak/strong, quote-insensitive: CDN W/"x" vs "x" flips
        // must not look like changed content discarding progress.
        let normalize = |value: &str| {
            value
                .trim()
                .trim_start_matches("W/")
                .trim_matches('"')
                .to_string()
        };
        if normalize(recorded) != normalize(remote) {
            return ResumeVerdict::Restart("remote content changed");
        }
    }
    if !SegmentTable::covers_total(&record.segments, Some(record_total)) {
        return ResumeVerdict::Restart("segment map does not cover the file");
    }
    ResumeVerdict::Continue
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(total: u64, etag: Option<&str>) -> ResumeRecord {
        ResumeRecord {
            total_bytes: Some(total),
            etag: etag.map(|v| v.to_string()),
            segments: vec![SegmentState {
                index: 0,
                start: 0,
                end: total - 1,
                downloaded: 10,
            }],
        }
    }

    #[test]
    fn matching_metadata_resumes() {
        assert_eq!(
            verify_resume(Some(1000), Some("\"abc\""), &record(1000, Some("\"abc\""))),
            ResumeVerdict::Continue
        );
    }

    #[test]
    fn changed_etag_restarts() {
        assert!(matches!(
            verify_resume(Some(1000), Some("\"def\""), &record(1000, Some("\"abc\""))),
            ResumeVerdict::Restart(_)
        ));
    }

    #[test]
    fn changed_size_restarts() {
        assert!(matches!(
            verify_resume(Some(2000), None, &record(1000, None)),
            ResumeVerdict::Restart(_)
        ));
    }

    #[test]
    fn lost_range_support_restarts_a_split_download() {
        let mut split = record(1000, None);
        split.segments = vec![
            SegmentState {
                index: 0,
                start: 0,
                end: 499,
                downloaded: 10,
            },
            SegmentState {
                index: 1,
                start: 500,
                end: 999,
                downloaded: 0,
            },
        ];
        assert!(matches!(
            verify_resume_with(Some(1000), None, false, &split),
            ResumeVerdict::Restart(_)
        ));
        assert_eq!(
            verify_resume_with(Some(1000), None, true, &split),
            ResumeVerdict::Continue
        );
    }

    #[test]
    fn missing_metadata_restarts() {
        assert!(matches!(
            verify_resume(None, None, &record(1000, None)),
            ResumeVerdict::Restart(_)
        ));
    }

    #[test]
    fn sanitizes_windows_hostile_names() {
        assert_eq!(
            sanitize_file_name("a<b>c:d\"e/f\\g|h?i*j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(sanitize_file_name("  trailing.  "), "trailing");
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("evil\u{202e}txt.exe"), "evil_txt.exe");
        assert_eq!(sanitize_file_name("a\u{7f}b"), "a_b");
    }

    #[test]
    fn part_files_are_never_named_like_the_target() {
        let destination = Path::new("C:/Downloads/report.pdf");
        assert_eq!(
            part_path(destination),
            PathBuf::from("C:/Downloads/report.pdf.pdm-part")
        );
    }

    #[test]
    fn unique_destination_avoids_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("file.zip"), b"x").unwrap();
        let picked = unique_destination(dir.path(), "file.zip");
        assert_eq!(picked.file_name().unwrap(), "file (1).zip");
    }

    #[test]
    fn unique_destination_avoids_inflight_part_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("file.zip.pdm-part"), b"x").unwrap();
        let picked = unique_destination(dir.path(), "file.zip");
        assert_eq!(picked.file_name().unwrap(), "file (1).zip");
    }

    #[test]
    fn long_names_are_retrimmed_after_truncation() {
        let raw = format!("{}.{}", "a".repeat(149), "b".repeat(10));
        let cleaned = sanitize_file_name(&raw);
        assert!(cleaned.chars().count() <= 150);
        assert!(!cleaned.ends_with('.'));
        assert!(!cleaned.ends_with(' '));
    }
}
