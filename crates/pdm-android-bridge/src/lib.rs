//! Android bridge: UniFFI adapter over the shared `pdm-headless`
//! session core. Call off the main thread; events via EngineObserver.

use std::fmt;
use std::sync::{Arc, Mutex};

use pdm_headless::{
    HeadlessCore, HeadlessError, HeadlessEvent, HeadlessObserver, ProbeInfo as CoreProbeInfo,
    SnapshotInfo as CoreSnapshotInfo,
};

uniffi::setup_scaffolding!();

/// Bump when record/method shape changes; Kotlin refuses mismatched
/// native library at startup.
pub const BRIDGE_API_VERSION: u32 = 2;

/// Structured errors: Kotlin gets one exception per variant, UI shows
/// specific message not text matching.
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

impl From<HeadlessError> for BridgeError {
    fn from(error: HeadlessError) -> Self {
        match error {
            HeadlessError::InvalidUrl(value) => BridgeError::InvalidUrl(value),
            HeadlessError::UnsupportedScheme(value) => BridgeError::UnsupportedScheme(value),
            HeadlessError::DestinationExists(value) => BridgeError::DestinationExists(value),
            HeadlessError::NotFound => BridgeError::NotFound,
            HeadlessError::Busy(value) => BridgeError::Busy(value),
            HeadlessError::Engine(value) => BridgeError::Engine(value),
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

/// Engine events arrive on Tokio worker; implementations must return
/// quickly (Kotlin posts to main thread).
#[uniffi::export(callback_interface)]
pub trait EngineObserver: Send + Sync {
    fn on_event(&self, event: BridgeEvent);
}

fn to_bridge_snapshot(snapshot: CoreSnapshotInfo) -> SnapshotInfo {
    SnapshotInfo {
        id: snapshot.id,
        url: snapshot.url,
        final_url: snapshot.final_url,
        file_name: snapshot.file_name,
        destination: snapshot.destination,
        protocol: snapshot.protocol,
        status: snapshot.status,
        total_bytes: snapshot.total_bytes,
        downloaded_bytes: snapshot.downloaded_bytes,
        progress: snapshot.progress,
        speed_bytes_per_sec: snapshot.speed_bytes_per_sec,
        eta_secs: snapshot.eta_secs,
        connections: snapshot.connections,
        active_connections: snapshot.active_connections,
        supports_ranges: snapshot.supports_ranges,
        segments: snapshot
            .segments
            .into_iter()
            .map(|segment| SegmentInfo {
                index: segment.index,
                start: segment.start,
                end: segment.end,
                downloaded: segment.downloaded,
            })
            .collect(),
        error: snapshot.error,
    }
}

fn to_bridge_probe(probe: CoreProbeInfo) -> ProbeInfo {
    ProbeInfo {
        file_name: probe.file_name,
        final_url: probe.final_url,
        total_bytes: probe.total_bytes,
        supports_ranges: probe.supports_ranges,
        content_type: probe.content_type,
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
        // Clone Arc, release lock before Kotlin callback: it may take
        // arbitrary time and must not block other downloads.
        let listener = {
            let slot = self.listener.lock().expect("event listener poisoned");
            slot.clone()
        };
        if let Some(listener) = listener {
            listener.on_event(event);
        }
    }
}

impl HeadlessObserver for EventBridge {
    fn on_event(&self, event: HeadlessEvent) {
        self.deliver(BridgeEvent {
            phase: event.phase,
            checkpoint: event.checkpoint,
            snapshot: to_bridge_snapshot(event.snapshot),
        });
    }
}

#[derive(uniffi::Object)]
pub struct PdmEngine {
    core: HeadlessCore,
    events: Arc<EventBridge>,
}

#[uniffi::export]
impl PdmEngine {
    #[uniffi::constructor]
    pub fn new() -> Result<Self, BridgeError> {
        let events = Arc::new(EventBridge::default());
        let core = HeadlessCore::new().map_err(BridgeError::from)?;
        core.set_event_listener(events.clone());
        Ok(Self { core, events })
    }

    pub fn engine_info(&self) -> EngineInfo {
        let info = self.core.engine_info();
        EngineInfo {
            version: info.version,
            api_version: BRIDGE_API_VERSION,
            protocols: info.protocols,
            default_connections: info.default_connections,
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

    /// Probe URL with real engine (filename, size, ranges); magnet/torrent
    /// files return source-derived name.
    pub fn probe_url(&self, url: String) -> Result<ProbeInfo, BridgeError> {
        self.core
            .probe_url(&url)
            .map(to_bridge_probe)
            .map_err(BridgeError::from)
    }

    /// Start download into Kotlin-chosen destination; engine refuses
    /// overwriting existing files. Speed 0 = unlimited.
    pub fn start_download(
        &self,
        id: String,
        url: String,
        destination: String,
        connections: u32,
        speed_limit_kbps: u64,
    ) -> Result<SnapshotInfo, BridgeError> {
        self.core
            .start_download(&id, &url, &destination, connections, speed_limit_kbps)
            .map(to_bridge_snapshot)
            .map_err(BridgeError::from)
    }

    /// Continue paused/failed/canceled download from saved segment map;
    /// part file keeps downloaded bytes.
    pub fn resume_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        self.core
            .resume_download(&id)
            .map(to_bridge_snapshot)
            .map_err(BridgeError::from)
    }

    pub fn snapshot(&self, id: String) -> Option<SnapshotInfo> {
        self.core.snapshot(&id).map(to_bridge_snapshot)
    }

    pub fn snapshots(&self) -> Vec<SnapshotInfo> {
        self.core
            .snapshots()
            .into_iter()
            .map(to_bridge_snapshot)
            .collect()
    }

    pub fn pause_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        self.core
            .pause_download(&id)
            .map(to_bridge_snapshot)
            .map_err(BridgeError::from)
    }

    pub fn cancel_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        self.core
            .cancel_download(&id)
            .map(to_bridge_snapshot)
            .map_err(BridgeError::from)
    }

    /// Stop tracking a download. Returns false while it is still active.
    pub fn remove_download(&self, id: String) -> bool {
        self.core.remove_download(&id)
    }

    /// Global speed limit in KiB/s. 0 removes the limit.
    pub fn set_global_speed_limit(&self, speed_limit_kbps: u64) {
        self.core.set_global_speed_limit(speed_limit_kbps);
    }

    pub fn active_count(&self) -> u32 {
        self.core.active_count()
    }

    pub fn active_connections(&self) -> u32 {
        self.core.active_connections()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_errors_map_to_bridge_errors() {
        assert!(matches!(
            BridgeError::from(HeadlessError::NotFound),
            BridgeError::NotFound
        ));
        assert!(matches!(
            BridgeError::from(HeadlessError::Busy("busy".to_string())),
            BridgeError::Busy(_)
        ));
    }
}
