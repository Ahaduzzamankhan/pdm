//! PDM download engine.
//!
//! A transport-only, UI-agnostic download core: it knows how to probe a URL,
//! split a transfer across connections, resume from a persisted segment map,
//! and report progress through an [`EventSink`]. It never touches Tauri, never
//! opens a database and never decides what should run next — that belongs to
//! the application layer.
//!
//! ```no_run
//! use std::sync::Arc;
//! use download_engine::{Engine, EngineConfig, EngineEvent, EventSink};
//!
//! struct Console;
//! impl EventSink for Console {
//!     fn emit(&self, event: EngineEvent) {
//!         println!("{} {:?}", event.snapshot.id, event.phase);
//!     }
//! }
//!
//! # async fn demo() -> download_engine::Result<()> {
//! let engine = Engine::new(EngineConfig::default(), Arc::new(Console))?;
//! # Ok(())
//! # }
//! ```

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod adapter_tests;
pub mod client;
pub mod error;
pub mod manager;
pub mod resume;
pub mod scheduler;
pub mod segments;

pub use client::{HttpClient, HttpClientConfig, RemoteProbe};
pub use error::{EngineError, Result};
pub use manager::{DownloadSpec, Engine, EngineConfig, SpeedLimiter};
pub use pdm_core as protocol_types;
pub use pdm_protocol as protocol;
pub use pdm_transport_bittorrent::BitTorrentAdapter;
pub use pdm_transport_ftp::FtpAdapter;
pub use pdm_transport_ftps::FtpsAdapter;
pub use pdm_transport_http::HttpAdapter;
pub use pdm_transport_sftp::SftpAdapter;
pub use resume::{part_path, unique_destination, ResumeRecord, ResumeVerdict};
pub use scheduler::{QueueCandidate, Scheduler, SchedulerConfig};
pub use segments::{
    plan, plan_for, split, SegmentRange, SegmentState, SegmentTable, StealClaim, MAX_CONNECTIONS,
    MIN_CONNECTIONS, MIN_PARALLEL_BYTES, MIN_STEAL_BYTES,
};

/// Opaque download identifier. The application supplies it (a UUID).
pub type DownloadId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Queued,
    Connecting,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadStatus::Queued => "queued",
            DownloadStatus::Connecting => "connecting",
            DownloadStatus::Downloading => "downloading",
            DownloadStatus::Paused => "paused",
            DownloadStatus::Completed => "completed",
            DownloadStatus::Failed => "failed",
            DownloadStatus::Canceled => "canceled",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        Some(match value {
            "queued" => DownloadStatus::Queued,
            "connecting" => DownloadStatus::Connecting,
            "downloading" => DownloadStatus::Downloading,
            "paused" => DownloadStatus::Paused,
            "completed" => DownloadStatus::Completed,
            "failed" => DownloadStatus::Failed,
            "canceled" => DownloadStatus::Canceled,
            _ => return None,
        })
    }

    /// A status in which a worker owns the download.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            DownloadStatus::Connecting | DownloadStatus::Downloading
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            DownloadStatus::Completed | DownloadStatus::Failed | DownloadStatus::Canceled
        )
    }

    pub fn is_resumable(self) -> bool {
        matches!(
            self,
            DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Canceled
        )
    }
}

impl std::fmt::Display for DownloadStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Immutable result of a probe, enriched with what the server advertised.
#[derive(Debug, Clone)]
pub struct DownloadProbe {
    pub probe: RemoteProbe,
}

/// A point-in-time view of one download. This is the only shape that leaves
/// the engine, which keeps the IPC layer simple and serializable.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSnapshot {
    pub id: DownloadId,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub destination: String,
    pub status: DownloadStatus,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    pub active_connections: u32,
    pub supports_ranges: bool,
    pub segments: Vec<SegmentState>,
    pub error: Option<String>,
}

impl DownloadSnapshot {
    pub fn progress(&self) -> f64 {
        match self.total_bytes {
            Some(total) if total > 0 => {
                (self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnginePhase {
    Started,
    Progress,
    StateChanged,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineEvent {
    pub phase: EnginePhase,
    pub snapshot: DownloadSnapshot,
    /// True when the event also represents a durable save point: the
    /// application should flush progress and the segment map.
    pub checkpoint: bool,
}

/// Receives engine events. Implementations must not block.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: EngineEvent);
}

/// A sink that drops everything; handy for tests and headless runs.
#[derive(Debug, Default)]
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: EngineEvent) {}
}

/// Convenience for callers that only need the default probe settings.
pub fn default_spec(
    id: impl Into<String>,
    url: impl Into<String>,
    destination: PathBuf,
) -> DownloadSpec {
    DownloadSpec {
        id: id.into(),
        url: url.into(),
        urls: Vec::new(),
        headers: Vec::new(),
        destination,
        connections: 8,
        speed_limit: None,
        max_retries: 5,
        resume: None,
    }
}

/// Default progress cadence used by the application when it builds a config.
pub const DEFAULT_PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
pub const DEFAULT_CHECKPOINT_INTERVAL: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trips_through_strings() {
        for status in [
            DownloadStatus::Queued,
            DownloadStatus::Connecting,
            DownloadStatus::Downloading,
            DownloadStatus::Paused,
            DownloadStatus::Completed,
            DownloadStatus::Failed,
            DownloadStatus::Canceled,
        ] {
            assert_eq!(DownloadStatus::from_str(status.as_str()), Some(status));
        }
    }

    #[test]
    fn only_active_states_own_a_worker() {
        assert!(DownloadStatus::Connecting.is_active());
        assert!(DownloadStatus::Downloading.is_active());
        assert!(!DownloadStatus::Paused.is_active());
        assert!(DownloadStatus::Paused.is_resumable());
        assert!(!DownloadStatus::Completed.is_resumable());
    }
}
