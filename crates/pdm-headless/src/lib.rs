//! Shared headless core: a UI-free download session facade over
//! `download-engine`. Desktop, Android and future clients reuse it.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use download_engine::client::percent_decode;
use download_engine::{
    protocol_types::Protocol, DownloadSnapshot, DownloadSpec, Engine, EngineConfig, EngineError,
    EngineEvent, EnginePhase, EventSink, ResumeRecord,
};
use serde::{Deserialize, Serialize};

/// Bump when the client-facing session shape changes.
pub const HEADLESS_API_VERSION: u32 = 1;

/// Structured errors shared by every client wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadlessError {
    InvalidUrl(String),
    UnsupportedScheme(String),
    DestinationExists(String),
    NotFound,
    Busy(String),
    Engine(String),
}

impl fmt::Display for HeadlessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeadlessError::InvalidUrl(value) => write!(f, "invalid URL: {value}"),
            HeadlessError::UnsupportedScheme(value) => {
                write!(f, "unsupported URL scheme: {value}")
            }
            HeadlessError::DestinationExists(value) => {
                write!(f, "destination already exists: {value}")
            }
            HeadlessError::NotFound => f.write_str("download not found"),
            HeadlessError::Busy(value) => write!(f, "download is still active: {value}"),
            HeadlessError::Engine(value) => f.write_str(value),
        }
    }
}

impl std::error::Error for HeadlessError {}

impl From<EngineError> for HeadlessError {
    fn from(error: EngineError) -> Self {
        match error {
            EngineError::Url(value) => HeadlessError::InvalidUrl(value),
            EngineError::UnsupportedScheme(value) => HeadlessError::UnsupportedScheme(value),
            EngineError::NotFound => HeadlessError::NotFound,
            EngineError::DestinationExists(value) => HeadlessError::DestinationExists(value),
            EngineError::InvalidTransition { from, to } => {
                HeadlessError::Busy(format!("{from} -> {to}"))
            }
            other => HeadlessError::Engine(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInfo {
    pub version: String,
    pub api_version: u32,
    pub protocols: Vec<String>,
    pub default_connections: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeInfo {
    pub file_name: String,
    pub final_url: String,
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentInfo {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub id: String,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub destination: String,
    pub protocol: String,
    pub status: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub progress: f64,
    pub speed_bytes_per_sec: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    pub active_connections: u32,
    pub supports_ranges: bool,
    pub segments: Vec<SegmentInfo>,
    pub error: Option<String>,
}

/// One engine event: `phase` is started, progress, state_changed or
/// finished.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadlessEvent {
    pub phase: String,
    pub checkpoint: bool,
    pub snapshot: SnapshotInfo,
}

/// Event receiver. Implementations must return quickly; long work
/// belongs on the client's own thread.
pub trait HeadlessObserver: Send + Sync {
    fn on_event(&self, event: HeadlessEvent);
}

fn phase_name(phase: EnginePhase) -> String {
    match phase {
        EnginePhase::Started => "started",
        EnginePhase::Progress => "progress",
        EnginePhase::StateChanged => "state_changed",
        EnginePhase::Finished => "finished",
    }
    .to_string()
}

fn protocol_name(protocol: Protocol) -> String {
    match protocol {
        Protocol::Http => "http",
        Protocol::Ftp => "ftp",
        Protocol::Ftps => "ftps",
        Protocol::Sftp => "sftp",
        Protocol::BitTorrent => "bittorrent",
    }
    .to_string()
}

fn protocol_of(url: &str) -> String {
    let scheme = url.split(':').next().unwrap_or("");
    Protocol::from_scheme(scheme)
        .map(protocol_name)
        .unwrap_or_else(|| "unknown".to_string())
}

fn map_snapshot(snapshot: &DownloadSnapshot) -> SnapshotInfo {
    SnapshotInfo {
        id: snapshot.id.clone(),
        url: snapshot.url.clone(),
        final_url: snapshot.final_url.clone(),
        file_name: snapshot.file_name.clone(),
        destination: snapshot.destination.clone(),
        protocol: protocol_of(&snapshot.url),
        status: snapshot.status.as_str().to_string(),
        total_bytes: snapshot.total_bytes,
        downloaded_bytes: snapshot.downloaded_bytes,
        progress: snapshot.progress(),
        speed_bytes_per_sec: snapshot.speed,
        eta_secs: snapshot.eta_secs,
        connections: snapshot.connections,
        active_connections: snapshot.active_connections,
        supports_ranges: snapshot.supports_ranges,
        segments: snapshot
            .segments
            .iter()
            .map(|segment| SegmentInfo {
                index: segment.index,
                start: segment.start,
                end: segment.end,
                downloaded: segment.downloaded,
            })
            .collect(),
        error: snapshot.error.clone(),
    }
}

#[derive(Default)]
struct EventBridge {
    listener: Mutex<Option<Arc<dyn HeadlessObserver>>>,
}

impl EventBridge {
    fn set_listener(&self, listener: Option<Arc<dyn HeadlessObserver>>) {
        let mut slot = self.listener.lock().expect("event listener poisoned");
        *slot = listener;
    }

    fn deliver(&self, event: HeadlessEvent) {
        // Clone Arc, release lock before callback: it may take time.
        let listener = {
            let slot = self.listener.lock().expect("event listener poisoned");
            slot.clone()
        };
        if let Some(listener) = listener {
            listener.on_event(event);
        }
    }
}

impl EventSink for EventBridge {
    fn emit(&self, event: EngineEvent) {
        self.deliver(HeadlessEvent {
            phase: phase_name(event.phase),
            checkpoint: event.checkpoint,
            snapshot: map_snapshot(&event.snapshot),
        });
    }
}

/// Shared download session: probe, start, pause, resume, cancel and
/// observe downloads without any UI toolkit.
pub struct HeadlessCore {
    engine: Arc<Engine>,
    runtime: tokio::runtime::Runtime,
    events: Arc<EventBridge>,
    /// Original spec per id so resume rebuilds the same request.
    specs: Mutex<HashMap<String, DownloadSpec>>,
}

impl HeadlessCore {
    pub fn new() -> Result<Self, HeadlessError> {
        Self::with_config(EngineConfig::default())
    }

    pub fn with_config(config: EngineConfig) -> Result<Self, HeadlessError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|error| HeadlessError::Engine(format!("runtime: {error}")))?;
        let events = Arc::new(EventBridge::default());
        let sink: Arc<dyn EventSink> = events.clone();
        let engine = Engine::new(config, sink)
            .map_err(|error| HeadlessError::Engine(format!("engine: {error}")))?;
        Ok(Self {
            engine,
            runtime,
            events,
            specs: Mutex::new(HashMap::new()),
        })
    }

    pub fn engine_info(&self) -> EngineInfo {
        EngineInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            api_version: HEADLESS_API_VERSION,
            protocols: self
                .engine
                .supported_protocols()
                .iter()
                .map(|protocol| protocol_name(*protocol))
                .collect(),
            default_connections: self.engine.default_connections(),
        }
    }

    /// Register the single event receiver; replaces any previous one.
    pub fn set_event_listener(&self, listener: Arc<dyn HeadlessObserver>) {
        self.events.set_listener(Some(listener));
    }

    pub fn clear_event_listener(&self) {
        self.events.set_listener(None);
    }

    /// Probe URL (filename, size, ranges); magnet/torrent/local files
    /// return a source-derived name without network.
    pub fn probe_url(&self, url: &str) -> Result<ProbeInfo, HeadlessError> {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            return Err(HeadlessError::InvalidUrl("empty URL".to_string()));
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("magnet:")
            || lower.starts_with("torrent:")
            || lower.starts_with("file:")
        {
            return Ok(ProbeInfo {
                file_name: torrent_display_name(&trimmed),
                final_url: trimmed,
                total_bytes: None,
                supports_ranges: false,
                content_type: None,
            });
        }
        let engine = Arc::clone(&self.engine);
        let result = self.runtime.block_on(async move {
            if lower.starts_with("http://") || lower.starts_with("https://") {
                engine.probe(&trimmed).await.map(|probe| ProbeInfo {
                    file_name: probe.file_name,
                    final_url: probe.final_url,
                    total_bytes: probe.total_bytes,
                    supports_ranges: probe.supports_ranges,
                    content_type: probe.content_type,
                })
            } else {
                engine
                    .inspect_with_adapter(&trimmed, &[])
                    .await
                    .map(|info| ProbeInfo {
                        file_name: info.file_name,
                        final_url: info.final_url,
                        total_bytes: info.total_bytes,
                        supports_ranges: info.capabilities.ranges,
                        content_type: info.content_type,
                    })
            }
        });
        result.map_err(HeadlessError::from)
    }

    /// Start a download into a client-chosen destination. The engine
    /// refuses to overwrite existing files. Speed 0 = unlimited.
    pub fn start_download(
        &self,
        id: &str,
        url: &str,
        destination: &str,
        connections: u32,
        speed_limit_kbps: u64,
    ) -> Result<SnapshotInfo, HeadlessError> {
        let spec = DownloadSpec {
            id: id.to_string(),
            url: url.to_string(),
            urls: Vec::new(),
            headers: Vec::new(),
            destination: PathBuf::from(destination),
            connections: connections.clamp(1, 32),
            speed_limit: speed_limit_kbps_to_bytes(speed_limit_kbps),
            max_retries: 5,
            resume: None,
        };
        {
            let mut specs = self.specs.lock().expect("spec map poisoned");
            specs.insert(id.to_string(), spec.clone());
        }
        let engine = Arc::clone(&self.engine);
        let started = self
            .runtime
            .block_on(async move { engine.start(spec).await });
        match started {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(HeadlessError::from(error)),
        }
    }

    /// Continue a paused/failed/canceled download from its saved
    /// segment map; the `.part` file keeps downloaded bytes.
    pub fn resume_download(&self, id: &str) -> Result<SnapshotInfo, HeadlessError> {
        let spec = {
            let specs = self.specs.lock().expect("spec map poisoned");
            specs.get(id).cloned()
        }
        .ok_or(HeadlessError::NotFound)?;
        let snapshot = self.engine.snapshot(id).ok_or(HeadlessError::NotFound)?;
        if snapshot.status.is_active() {
            return Err(HeadlessError::Busy(id.to_string()));
        }
        let record = ResumeRecord {
            total_bytes: snapshot.total_bytes,
            etag: None,
            segments: snapshot.segments.clone(),
        };
        // Release the finished runtime so the same id restarts.
        self.engine.release(id);
        let mut spec = spec;
        spec.resume = Some(record);
        let engine = Arc::clone(&self.engine);
        let started = self
            .runtime
            .block_on(async move { engine.start(spec).await });
        match started {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(HeadlessError::from(error)),
        }
    }

    pub fn snapshot(&self, id: &str) -> Option<SnapshotInfo> {
        self.engine.snapshot(id).map(|value| map_snapshot(&value))
    }

    pub fn snapshots(&self) -> Vec<SnapshotInfo> {
        self.engine.snapshots().iter().map(map_snapshot).collect()
    }

    pub fn pause_download(&self, id: &str) -> Result<SnapshotInfo, HeadlessError> {
        let engine = Arc::clone(&self.engine);
        let paused = self.runtime.block_on(async move { engine.pause(id).await });
        match paused {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(HeadlessError::from(error)),
        }
    }

    pub fn cancel_download(&self, id: &str) -> Result<SnapshotInfo, HeadlessError> {
        let engine = Arc::clone(&self.engine);
        let canceled = self
            .runtime
            .block_on(async move { engine.cancel(id).await });
        match canceled {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(HeadlessError::from(error)),
        }
    }

    /// Stop tracking a download. Returns false while it is still active.
    pub fn remove_download(&self, id: &str) -> bool {
        let removed = self.engine.release(id);
        if removed {
            let mut specs = self.specs.lock().expect("spec map poisoned");
            specs.remove(id);
        }
        removed
    }

    /// Global speed limit in KiB/s. 0 removes the limit.
    pub fn set_global_speed_limit(&self, speed_limit_kbps: u64) {
        self.engine
            .set_global_speed_limit(speed_limit_kbps_to_bytes(speed_limit_kbps));
    }

    pub fn active_count(&self) -> u32 {
        self.engine.active_count() as u32
    }

    pub fn active_connections(&self) -> u32 {
        self.engine.active_connections()
    }
}

fn speed_limit_kbps_to_bytes(speed_limit_kbps: u64) -> Option<u64> {
    if speed_limit_kbps == 0 {
        None
    } else {
        Some(speed_limit_kbps.saturating_mul(1024))
    }
}

/// Best-effort display name for magnet/torrent/local `.torrent` paths;
/// the real name arrives with metadata.
fn torrent_display_name(url: &str) -> String {
    if url.to_ascii_lowercase().starts_with("magnet:") {
        for pair in url.split('&') {
            if let Some(value) = pair.strip_prefix("dn=") {
                let decoded = percent_decode(&value.replace('+', " "));
                if !decoded.trim().is_empty() {
                    return decoded.trim().to_string();
                }
            }
        }
        return "torrent".to_string();
    }
    let inner = url
        .strip_prefix("torrent:")
        .or_else(|| url.strip_prefix("TORRENT:"))
        .unwrap_or(url);
    let path = inner.split(['?', '#']).next().unwrap_or(inner);
    let name = path
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .map(percent_decode)
        .unwrap_or_default();
    if name.trim().is_empty() {
        "torrent".to_string()
    } else {
        name.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_magnet_name_comes_from_the_display_name_parameter() {
        assert_eq!(
            torrent_display_name("magnet:?xt=urn:btih:00&dn=Ubuntu%2024.04.iso"),
            "Ubuntu 24.04.iso"
        );
        assert_eq!(torrent_display_name("magnet:?xt=urn:btih:00"), "torrent");
    }

    #[test]
    fn a_torrent_url_uses_its_last_path_segment() {
        assert_eq!(
            torrent_display_name("torrent:https://example.com/a/Big%20Buck.torrent"),
            "Big Buck.torrent"
        );
        assert_eq!(
            torrent_display_name("file:///data/user/0/app/files/a.torrent"),
            "a.torrent"
        );
    }

    #[test]
    fn zero_kbps_means_unlimited() {
        assert_eq!(speed_limit_kbps_to_bytes(0), None);
        assert_eq!(speed_limit_kbps_to_bytes(8), Some(8192));
    }

    #[test]
    fn engine_error_maps_to_structured_error() {
        assert_eq!(
            HeadlessError::from(EngineError::NotFound),
            HeadlessError::NotFound
        );
        assert_eq!(
            HeadlessError::from(EngineError::Url("bad".to_string())),
            HeadlessError::InvalidUrl("bad".to_string())
        );
    }

    #[test]
    fn blank_url_is_rejected_before_network() {
        let core = HeadlessCore::new().expect("headless core");
        let info = core.engine_info();
        assert!(info.protocols.iter().any(|name| name == "http"));
        assert!(matches!(
            core.probe_url("   "),
            Err(HeadlessError::InvalidUrl(_))
        ));
    }
}
