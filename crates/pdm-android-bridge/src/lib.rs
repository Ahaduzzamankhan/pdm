//! Android bridge: exposes the shared PDM download engine to Kotlin via
//! UniFFI. The desktop engine (`download-engine`) is UI-independent, so the
//! Android app gets the exact same probe / segment / resume machinery as the
//! desktop build — Kotlin only draws the UI and owns storage choices
//! (destination directory) and lifecycle (foreground service).
//!
//! All exported calls are synchronous from Kotlin's point of view; async
//! engine work runs on an internal multi-thread Tokio runtime. Call these
//! from a background dispatcher, never the main thread.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use download_engine::{
    protocol_types::Protocol, DownloadSnapshot, DownloadSpec, Engine, EngineConfig, NullSink,
};

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum BridgeError {
    Message(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::Message(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for BridgeError {}

fn err<T>(msg: impl Into<String>) -> Result<T, BridgeError> {
    Err(BridgeError::Message(msg.into()))
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EngineInfo {
    pub version: String,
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
pub struct SnapshotInfo {
    pub id: String,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub destination: String,
    /// Engine status as a stable string: queued, connecting, downloading,
    /// paused, completed, failed, canceled.
    pub status: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    pub active_connections: u32,
    pub supports_ranges: bool,
    pub error: Option<String>,
}

fn protocol_name(protocol: Protocol) -> String {
    match protocol {
        Protocol::Http => "http".to_string(),
        Protocol::Ftp => "ftp".to_string(),
        Protocol::Ftps => "ftps".to_string(),
        Protocol::Sftp => "sftp".to_string(),
        Protocol::BitTorrent => "bittorrent".to_string(),
    }
}

fn map_snapshot(snapshot: &DownloadSnapshot) -> SnapshotInfo {
    SnapshotInfo {
        id: snapshot.id.clone(),
        url: snapshot.url.clone(),
        final_url: snapshot.final_url.clone(),
        file_name: snapshot.file_name.clone(),
        destination: snapshot.destination.clone(),
        status: snapshot.status.as_str().to_string(),
        total_bytes: snapshot.total_bytes,
        downloaded_bytes: snapshot.downloaded_bytes,
        speed_bytes_per_sec: snapshot.speed,
        eta_secs: snapshot.eta_secs,
        connections: snapshot.connections,
        active_connections: snapshot.active_connections,
        supports_ranges: snapshot.supports_ranges,
        error: snapshot.error.clone(),
    }
}

#[derive(uniffi::Object)]
pub struct PdmEngine {
    engine: Arc<Engine>,
    runtime: tokio::runtime::Runtime,
}

#[uniffi::export]
impl PdmEngine {
    #[uniffi::constructor]
    pub fn new() -> Result<Self, BridgeError> {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(e) => return err(format!("runtime: {e}")),
        };
        let engine = match Engine::new(EngineConfig::default(), Arc::new(NullSink)) {
            Ok(engine) => engine,
            Err(e) => return err(format!("engine: {e}")),
        };
        Ok(Self { engine, runtime })
    }

    pub fn engine_info(&self) -> EngineInfo {
        EngineInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            protocols: self
                .engine
                .supported_protocols()
                .iter()
                .map(|p| protocol_name(*p))
                .collect(),
            default_connections: self.engine.default_connections(),
        }
    }

    /// Probe a URL with the real engine: filename, size, range support.
    /// HTTP(S) uses the segmented client's probe; other schemes go through
    /// the protocol-adapter layer.
    pub fn probe_url(&self, url: String) -> Result<ProbeInfo, BridgeError> {
        let engine = Arc::clone(&self.engine);
        let trimmed = url.trim().to_string();
        let lower = trimmed.to_ascii_lowercase();
        let is_http = lower.starts_with("http://") || lower.starts_with("https://");
        let result = self.runtime.block_on(async move {
            if is_http {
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
        match result {
            Ok(info) => Ok(info),
            Err(e) => err(format!("probe failed: {e}")),
        }
    }

    /// Start (or continue) a real download into `destination` (a full file
    /// path chosen by Kotlin). The engine refuses to overwrite an existing
    /// file. `speed_limit_kbps` of 0 means unlimited.
    pub fn start_download(
        &self,
        id: String,
        url: String,
        destination: String,
        connections: u32,
        speed_limit_kbps: u64,
    ) -> Result<SnapshotInfo, BridgeError> {
        let spec = DownloadSpec {
            id,
            url,
            urls: Vec::new(),
            headers: Vec::new(),
            destination: PathBuf::from(destination),
            connections: connections.clamp(1, 32),
            speed_limit: if speed_limit_kbps == 0 {
                None
            } else {
                Some(speed_limit_kbps.saturating_mul(1024))
            },
            max_retries: 5,
            resume: None,
        };
        let engine = Arc::clone(&self.engine);
        let started = self
            .runtime
            .block_on(async move { engine.start(spec).await });
        match started {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(e) => err(format!("start failed: {e}")),
        }
    }

    pub fn snapshot(&self, id: String) -> Option<SnapshotInfo> {
        self.engine.snapshot(&id).map(|s| map_snapshot(&s))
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
            Err(e) => err(format!("pause failed: {e}")),
        }
    }

    pub fn cancel_download(&self, id: String) -> Result<SnapshotInfo, BridgeError> {
        let engine = Arc::clone(&self.engine);
        let canceled = self
            .runtime
            .block_on(async move { engine.cancel(&id).await });
        match canceled {
            Ok(snapshot) => Ok(map_snapshot(&snapshot)),
            Err(e) => err(format!("cancel failed: {e}")),
        }
    }
}
