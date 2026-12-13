//! Android bridge: exposes the shared PDM download engine to Kotlin via
//! UniFFI. The desktop engine (`download-engine`) is UI-independent, so the
//! Android app gets the exact same probe / segment / resume machinery as the
//! desktop build. React Native draws the UI; Kotlin owns only the platform
//! glue (foreground service, notifications, storage choices).
//!
//! All exported calls are synchronous from Kotlin's point of view; async
//! engine work runs on an internal multi-thread Tokio runtime. Call these
//! from a background dispatcher, never the main thread.
//!
//! Progress reaches Kotlin as engine events through [`EngineObserver`], so the
//! UI does not poll the engine. The API is versioned with
//! [`BRIDGE_API_VERSION`]; bump it when a record gains or loses a field.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use download_engine::client::percent_decode;
use download_engine::{
    protocol_types::Protocol, DownloadSnapshot, DownloadSpec, Engine, EngineConfig, EngineError,
    EngineEvent, EnginePhase, EventSink, ResumeRecord,
};

uniffi::setup_scaffolding!();

/// Bump when a record or method changes shape. Kotlin checks it at startup and
/// refuses to run against a mismatched native library.
pub const BRIDGE_API_VERSION: u32 = 2;

/// Structured error surface. Kotlin gets one exception type per variant, so
/// the UI can show a specific message instead of matching on text.
#[derive(Debug, uniffi::Error)]
pub enum BridgeError {
    InvalidUrl(String),
    UnsupportedScheme(String),
    DestinationExists(String),
    NotFound,
    Busy(String),
    Engine(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::InvalidUrl(value) => write!(f, "invalid URL: {value}"),
            BridgeError::UnsupportedScheme(value) => {
                write!(f, "unsupported URL scheme: {value}")
            }
            BridgeError::DestinationExists(value) => {
                write!(f, "destination already exists: {value}")
            }
            BridgeError::NotFound => f.write_str("download not found"),
            BridgeError::Busy(value) => write!(f, "download is still active: {value}"),
            BridgeError::Engine(value) => f.write_str(value),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<EngineError> for BridgeError {
    fn from(error: EngineError) -> Self {
        match error {
            EngineError::Url(value) => BridgeError::InvalidUrl(value),
            EngineError::UnsupportedScheme(value) => BridgeError::UnsupportedScheme(value),
            EngineError::NotFound => BridgeError::NotFound,
            EngineError::DestinationExists(value) => BridgeError::DestinationExists(value),
            EngineError::InvalidTransition { from, to } => {
                BridgeError::Busy(format!("{from} -> {to}"))
            }
            other => BridgeError::Engine(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EngineInfo {
    pub version: String,
    pub api_version: u32,
    pub protocols: Vec<String>,
    pub default_connections: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProbeInfo {
    pub file_name: String,
    pub final_url: String,
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SegmentInfo {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SnapshotInfo {
    pub id: String,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub destination: String,
    /// Stable protocol name: http, ftp, ftps, sftp, bittorrent.
    pub protocol: String,
    /// Engine status as a stable string: queued, connecting, downloading,
    /// paused, completed, failed, canceled.
    pub status: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    /// 0.0 to 1.0; 0.0 while the total is unknown.
    pub progress: f64,
    pub speed_bytes_per_sec: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    pub active_connections: u32,
    pub supports_ranges: bool,
    pub segments: Vec<SegmentInfo>,
    pub error: Option<String>,
}

/// One engine event. `phase` is started, progress, state_changed or finished.
#[derive(Debug, Clone, uniffi::Record)]
pub struct BridgeEvent {
    pub phase: String,
    pub checkpoint: bool,
    pub snapshot: SnapshotInfo,
}

/// Receives engine events on a Tokio worker thread. Implementations must
/// return quickly; Kotlin posts each event to the main thread.
#[uniffi::export(callback_interface)]
pub trait EngineObserver: Send + Sync {
    fn on_event(&self, event: BridgeEvent);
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
                index: segment.index as u32,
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
    listener: Mutex<Option<Arc<dyn EngineObserver>>>,
}

impl EventBridge {
    fn set_listener(&self, listener: Option<Arc<dyn EngineObserver>>) {
        let mut slot = self.listener.lock().expect("event listener poisoned");
        *slot = listener;
    }

    fn deliver(&self, event: BridgeEvent) {
        // Clone the Arc and release the lock before calling into Kotlin: the
        // callback may take arbitrary time and must never block event
        // delivery for other downloads.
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
        self.deliver(BridgeEvent {
            phase: phase_name(event.phase),
            checkpoint: event.checkpoint,
            snapshot: map_snapshot(&event.snapshot),
        });
    }
}

#[derive(uniffi::Object)]
pub struct PdmEngine {
    engine: Arc<Engine>,
    runtime: tokio::runtime::Runtime,
    events: Arc<EventBridge>,
    /// The spec of every started download, so `resume_download` can rebuild
    /// the same request with the saved segment map.
    specs: Mutex<HashMap<String, DownloadSpec>>,
}

#[uniffi::export]
impl PdmEngine {
    #[uniffi::constructor]
    pub fn new() -> Result<Self, BridgeError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|error| BridgeError::Engine(format!("runtime: {error}")))?;
        let events = Arc::new(EventBridge::default());
        let sink: Arc<dyn EventSink> = Arc::clone(&events);
        let engine = Engine::new(EngineConfig::default(), sink)
            .map_err(|error| BridgeError::Engine(format!("engine: {error}")))?;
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
            api_version: BRIDGE_API_VERSION,
            protocols: self
                .engine
                .supported_protocols()
                .iter()
                .map(|protocol| protocol_name(*protocol))
                .collect(),
            default_connections: self.engine.default_connections(),
        }
    }

    /// Register the single event receiver. A new listener replaces the old
    /// one; `clear_event_listener` removes it.
    pub fn set_event_listener(&self, listener: Box<dyn EngineObserver>) {
        self.events.set_listener(Some(Arc::from(listener)));
    }

    pub fn clear_event_listener(&self) {
        self.events.set_listener(None);
    }

    /// Probe a URL with the real engine: filename, size, range support.
    /// HTTP(S) uses the segmented client's probe; other schemes go through
    /// the protocol-adapter layer. Magnet, torrent and local torrent files
    /// have no cheap probe, so they return the name taken from the source.
    pub fn probe_url(&self, url: String) -> Result<ProbeInfo, BridgeError> {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            return Err(BridgeError::InvalidUrl("empty URL".to_string()));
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
        result.map_err(BridgeError::from)
    }

    /// Start a real download into `destination` (a full file path chosen by
    /// Kotlin). The engine refuses to overwrite an existing file.
    /// `speed_limit_kbps` of 0 means unlimited.
    pub fn start_download(
        &self,
        id: String,
        url: String,
        destination: String,
        connections: u32,
        speed_limit_kbps: u64,
    ) -> Result<SnapshotInfo, BridgeError> {
        let spec = DownloadSpec {
            id: id.clone(),
            url,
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
            specs.insert(id, spec.clone());
        }
        let engine = Arc::clone(&self.engine);
        let started = self
            .runtime
            .block_on(async move { engine.start(spec).await });
        match started {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(BridgeError::from(error)),
        }
    }

    /// Continue a paused, failed or canceled download from its saved segment
    /// map. The part file keeps every byte already on disk.
    pub fn resume_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        let spec = {
            let specs = self.specs.lock().expect("spec map poisoned");
            specs.get(&id).cloned()
        }
        .ok_or(BridgeError::NotFound)?;
        let snapshot = self.engine.snapshot(&id).ok_or(BridgeError::NotFound)?;
        if snapshot.status.is_active() {
            return Err(BridgeError::Busy(id));
        }
        let record = ResumeRecord {
            total_bytes: snapshot.total_bytes,
            etag: None,
            segments: snapshot.segments.clone(),
        };
        // The finished runtime keeps the id in the registry. Release it so the
        // same id can start again with the saved progress.
        self.engine.release(&id);
        let mut spec = spec;
        spec.resume = Some(record);
        let engine = Arc::clone(&self.engine);
        let started = self
            .runtime
            .block_on(async move { engine.start(spec).await });
        match started {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(BridgeError::from(error)),
        }
    }

    pub fn snapshot(&self, id: String) -> Option<SnapshotInfo> {
        self.engine.snapshot(&id).map(|value| map_snapshot(&value))
    }

    pub fn snapshots(&self) -> Vec<SnapshotInfo> {
        self.engine.snapshots().iter().map(map_snapshot).collect()
    }

    pub fn pause_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        let engine = Arc::clone(&self.engine);
        let paused = self
            .runtime
            .block_on(async move { engine.pause(&id).await });
        match paused {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(BridgeError::from(error)),
        }
    }

    pub fn cancel_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        let engine = Arc::clone(&self.engine);
        let canceled = self
            .runtime
            .block_on(async move { engine.cancel(&id).await });
        match canceled {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(error) => Err(BridgeError::from(error)),
        }
    }

    /// Stop tracking a download. Returns false while it is still active.
    pub fn remove_download(&self, id: String) -> bool {
        let removed = self.engine.release(&id);
        if removed {
            let mut specs = self.specs.lock().expect("spec map poisoned");
            specs.remove(&id);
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

/// Best-effort display name for a magnet link, a `torrent:` URL or a local
/// `.torrent` path. The real name arrives when the torrent metadata loads.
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
}
