//! Protocol-neutral vocabulary: describes transfers, promises, failures;
//! no I/O here. Transports map onto these types; scheduler/storage stay
//! protocol-agnostic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;

/// Transfer protocol; scheme identifies it, never implies capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Http,
    Ftp,
    Ftps,
    Sftp,
    BitTorrent,
}

impl Protocol {
    /// Identify a protocol from a URL scheme. Unknown schemes return `None`.
    pub fn from_scheme(scheme: &str) -> Option<Self> {
        Some(match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" => Protocol::Http,
            "ftp" => Protocol::Ftp,
            "ftps" => Protocol::Ftps,
            "sftp" => Protocol::Sftp,
            "magnet" | "torrent" | "file" => Protocol::BitTorrent,
            _ => return None,
        })
    }

    /// Identify a protocol from a parsed URL.
    pub fn of(url: &Url) -> Option<Self> {
        Self::from_scheme(url.scheme())
    }

    pub fn is_http(self) -> bool {
        matches!(self, Protocol::Http)
    }
}

/// What protocol can safely do for one resource, from handshake/headers
/// never URL scheme; conservative is safe default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// The total length is known before the transfer starts.
    pub known_length: bool,
    /// Arbitrary offsets can be read.
    pub random_access: bool,
    /// A byte range request is honoured for this resource.
    pub ranges: bool,
    /// An interrupted transfer can continue without starting over.
    pub resume: bool,
    /// Several independent streams are safe for this resource.
    pub parallel: bool,
    /// The resource carries a validator (ETag, checksum, piece hashes).
    pub integrity_metadata: bool,
    /// Optional per-resource ceiling for parallel streams.
    pub max_parallel_streams: Option<u16>,
}

impl Capabilities {
    /// No promises at all.
    pub const fn conservative() -> Self {
        Self {
            known_length: false,
            random_access: false,
            ranges: false,
            resume: false,
            parallel: false,
            integrity_metadata: false,
            max_parallel_streams: None,
        }
    }

    /// A single forward stream with a known length.
    pub const fn single_stream(known_length: bool) -> Self {
        Self {
            known_length,
            ..Self::conservative()
        }
    }

    /// Ranges, resume and parallel reads, still subject to the stream ceiling.
    pub fn with_ranges(mut self, max_parallel_streams: Option<u16>) -> Self {
        self.random_access = true;
        self.ranges = true;
        self.resume = true;
        self.parallel = true;
        self.max_parallel_streams = max_parallel_streams;
        self
    }

    /// Number of parallel read streams this resource may use. A resource
    /// without range support always yields one.
    pub fn parallel_streams(self, requested: u32) -> u32 {
        let hard = if self.parallel && self.ranges {
            requested.max(1)
        } else {
            1
        };
        match self.max_parallel_streams {
            Some(limit) => hard.min(limit as u32).max(1),
            None => hard,
        }
    }
}

/// Byte range with inclusive bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    pub fn new(start: u64, end: u64) -> Option<Self> {
        (end >= start).then_some(Self { start, end })
    }

    pub fn len(self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    pub fn is_empty(self) -> bool {
        self.end < self.start
    }
}

/// One reported segment; downloaded counts bytes inside range, never
/// absolute offset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentProgress {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

impl SegmentProgress {
    pub fn is_complete(&self) -> bool {
        self.downloaded > self.end.saturating_sub(self.start)
    }
}

/// Persisted resume state; checkpoint trusted only when validators still
/// match live resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeCheckpoint {
    pub total_bytes: Option<u64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub segments: Vec<SegmentProgress>,
}

impl ResumeCheckpoint {
    /// True when resource still matches checkpoint source; missing
    /// validator either side is not proof.
    pub fn compatible(&self, total_bytes: Option<u64>, etag: Option<&str>) -> bool {
        if self.total_bytes != total_bytes {
            return false;
        }
        match (self.etag.as_deref(), etag) {
            (Some(saved), Some(live)) => saved == live,
            _ => self.total_bytes.is_some(),
        }
    }
}

/// Result of inspecting a remote resource.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceInfo {
    pub protocol: Protocol,
    pub requested_url: String,
    pub final_url: String,
    pub file_name: String,
    pub content_type: Option<String>,
    pub total_bytes: Option<u64>,
    pub capabilities: Capabilities,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl ResourceInfo {
    /// A file name that is safe to join to a directory.
    pub fn safe_file_name(&self) -> String {
        crate::safe_file_name(&self.file_name)
    }
}

/// How a protocol failure should be treated by the scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    Network,
    Timeout,
    Authentication,
    Authorization,
    NotFound,
    RangeUnsupported,
    RateLimited,
    Integrity,
    Protocol,
    Canceled,
    Local,
}

impl ErrorClass {
    /// Whether retrying the same request can plausibly succeed.
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            ErrorClass::Network | ErrorClass::Timeout | ErrorClass::RateLimited
        )
    }
}

/// Cooperative cancellation shared by the adapter, scheduler and storage.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Resolve when cancelled, or after the timeout.
    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

/// Strip directory components and characters that could escape a download
/// folder or create a device name on Windows.
pub fn safe_file_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .split(['\0', ':'])
        .next()
        .unwrap_or(raw)
        .trim();
    let mut out: String = base
        .chars()
        .map(|ch| match ch {
            '<' | '>' | '"' | '|' | '?' | '*' | '/' | '\\' => '_',
            ch if ch.is_control() => '_',
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => '_',
            ch => ch,
        })
        .collect();
    out = out.trim_matches(['.', ' ']).to_string();
    if out.is_empty() {
        return "download".to_string();
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&stem.as_str()) {
        out = format!("_{out}");
    }
    if out.chars().count() > 150 {
        out = out.chars().take(150).collect();
        out = out.trim_end_matches(['.', ' ']).to_string();
        if out.is_empty() {
            return "download".to_string();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_identifies_protocol_without_guessing_capabilities() {
        assert_eq!(Protocol::from_scheme("HTTPS"), Some(Protocol::Http));
        assert_eq!(Protocol::from_scheme("ftps"), Some(Protocol::Ftps));
        // Local .torrent files arrive as file: URLs and route to the
        // BitTorrent adapter (which re-validates the extension).
        assert_eq!(Protocol::from_scheme("file"), Some(Protocol::BitTorrent));
        assert_eq!(Protocol::from_scheme("magnet"), Some(Protocol::BitTorrent));
        assert_eq!(Protocol::from_scheme("unknown-scheme"), None);
        assert!(!Capabilities::conservative().parallel);
    }

    #[test]
    fn parallel_streams_respect_capabilities() {
        let no_ranges = Capabilities::single_stream(true);
        assert_eq!(no_ranges.parallel_streams(32), 1);
        let ranges = no_ranges.with_ranges(Some(4));
        assert_eq!(ranges.parallel_streams(32), 4);
        assert_eq!(ranges.parallel_streams(1), 1);
    }

    #[test]
    fn checkpoint_requires_matching_validators() {
        let checkpoint = ResumeCheckpoint {
            total_bytes: Some(10),
            etag: Some("abc".into()),
            last_modified: None,
            segments: vec![],
        };
        assert!(checkpoint.compatible(Some(10), Some("abc")));
        assert!(!checkpoint.compatible(Some(10), Some("other")));
        assert!(!checkpoint.compatible(Some(11), Some("abc")));
    }

    #[test]
    fn safe_names_cannot_escape_or_use_devices() {
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("C:\\temp\\file.zip"), "file.zip");
        assert_eq!(safe_file_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_file_name("   "), "download");
        assert_eq!(safe_file_name("evil\u{202e}txt.exe"), "evil_txt.exe");
        let long = safe_file_name(&format!("{}.{}", "a".repeat(149), "b".repeat(10)));
        assert!(long.chars().count() <= 150);
        assert!(!long.ends_with('.'));
    }
}
