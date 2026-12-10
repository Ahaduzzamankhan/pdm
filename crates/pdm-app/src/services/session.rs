//! Application session: the single owner of shared runtime state.
//!
//! The background command loop and the engine-event dispatcher both hold a
//! reference to this object, so persistence, live progress and settings all
//! flow through one place. Engine events are forwarded to the UI over a
//! std mpsc channel (`UiEvent::Engine`); the view coalesces repaints.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use sqlx::SqlitePool;
use tokio::sync::{RwLock, mpsc};
use tracing::warn;

use download_engine::{
    DownloadSnapshot, DownloadStatus, Engine, EngineConfig, EngineEvent, EnginePhase, EventSink,
    Scheduler, SchedulerConfig,
};

use crate::database::downloads::{DownloadRow, SegmentRow};
use crate::database::{self, downloads as repo, queue as queue_repo};
use crate::error::AppError;
use crate::models::{AppInfo, AppSettings, DownloadDto, QueueInfo};
use crate::services::UiEvent;

/// Rate limit for non-checkpoint progress writes. Checkpoints (every couple of
/// seconds, plus every state change) are always flushed.
const PROGRESS_WRITE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct LiveInfo {
    pub speed: i64,
    pub eta_secs: Option<i64>,
    pub downloaded: i64,
    pub total: Option<i64>,
    pub status: String,
    pub active_connections: i64,
}

pub struct AppSession {
    pub db: SqlitePool,
    pub engine: Arc<Engine>,
    pub settings: RwLock<AppSettings>,
    pub paths: crate::services::paths::AppPaths,
    pub scheduler: StdMutex<Scheduler>,
    ui: std::sync::mpsc::Sender<UiEvent>,
    live: RwLock<HashMap<String, LiveInfo>>,
    receiver: StdMutex<Option<mpsc::UnboundedReceiver<EngineEvent>>>,
    last_progress_write: StdMutex<HashMap<String, Instant>>,
}

struct ChannelSink {
    tx: mpsc::UnboundedSender<EngineEvent>,
}

impl EventSink for ChannelSink {
    fn emit(&self, event: EngineEvent) {
        // A closed channel only happens during shutdown; dropping is correct.
        let _ = self.tx.send(event);
    }
}

impl AppSession {
    pub async fn new(ui: std::sync::mpsc::Sender<UiEvent>) -> Result<Arc<Self>, AppError> {
        let paths = crate::services::paths::AppPaths::resolve()?;
        let db = database::connect(&paths.database).await?;

        let mut settings = database::settings::load(&db).await?.unwrap_or_default();
        if settings.download_directory.trim().is_empty() {
            settings.download_directory = paths.download_dir.display().to_string();
        }
        // One-time defaults migration: installs saved under the old defaults
        // (8 per file / 24 total) move to the faster 32/64 defaults unless
        // the user has already seen this migration. A marker key prevents
        // re-bumping values the user deliberately sets back.
        let migrated: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = 'speed_defaults_v2'")
                .fetch_optional(&db)
                .await
                .unwrap_or_default();
        if migrated.is_none() {
            if settings.max_connections == 8 {
                settings.max_connections = 32;
            }
            if settings.max_total_connections == 24 {
                settings.max_total_connections = 64;
            }
            let _ = sqlx::query(
                "INSERT INTO settings (key, value) VALUES ('speed_defaults_v2', '1') \
                 ON CONFLICT(key) DO NOTHING",
            )
            .execute(&db)
            .await;
        }
        settings.normalize();
        database::settings::save(&db, &settings).await?;

        let (tx, rx) = mpsc::unbounded_channel();
        let engine = Engine::new(
            EngineConfig {
                default_connections: settings.max_connections,
                min_connections: 8,
                max_connections: settings.max_connections.max(1),
                // Hill-climbing worker count: starts at the requested count,
                // bursts to the cap after the first throughput sample, then
                // probes while throughput keeps improving.
                adaptive_connections: true,
                global_speed_limit: settings.global_speed_limit,
                ..Default::default()
            },
            Arc::new(ChannelSink { tx }),
        )?;

        let recovered = repo::recover_interrupted(&db).await?;
        if recovered > 0 {
            tracing::info!(
                count = recovered,
                "recovered interrupted downloads as paused"
            );
        }

        let scheduler = Scheduler::new(SchedulerConfig {
            max_concurrent: settings.max_concurrent,
        });

        Ok(Arc::new(Self {
            db,
            engine,
            settings: RwLock::new(settings),
            paths,
            scheduler: StdMutex::new(scheduler),
            ui,
            live: RwLock::new(HashMap::new()),
            receiver: StdMutex::new(Some(rx)),
            last_progress_write: StdMutex::new(HashMap::new()),
        }))
    }

    pub fn ui_sender(&self) -> std::sync::mpsc::Sender<UiEvent> {
        self.ui.clone()
    }

    pub async fn settings_snapshot(&self) -> AppSettings {
        self.settings.read().await.clone()
    }

    pub async fn save_settings(&self, mut next: AppSettings) -> Result<AppSettings, AppError> {
        next.normalize();
        let directory = PathBuf::from(next.download_directory.trim());
        if next.download_directory.trim().is_empty() || !directory.is_absolute() {
            return Err(AppError::Invalid(
                "Choose an absolute folder for downloads".to_string(),
            ));
        }
        std::fs::create_dir_all(&directory)?;
        next.download_directory = directory.display().to_string();

        database::settings::save(&self.db, &next).await?;
        *self.settings.write().await = next.clone();
        self.engine.set_global_speed_limit(next.global_speed_limit);
        crate::services::queue_service::pump(self).await?;
        self.emit_queue().await;
        Ok(next)
    }

    /// Record a successful update check without touching other settings.
    pub async fn touch_update_check(&self) -> Result<(), AppError> {
        let mut settings = self.settings_snapshot().await;
        settings.last_update_check = Some(now_iso());
        database::settings::save(&self.db, &settings).await?;
        *self.settings.write().await = settings;
        Ok(())
    }

    pub async fn app_info(&self) -> AppInfo {
        let settings = self.settings_snapshot().await;
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            download_directory: settings.download_directory,
            database_path: self.paths.database.display().to_string(),
            log_directory: self.paths.log_dir.display().to_string(),
            os: std::env::consts::OS.to_string(),
        }
    }

    pub fn take_receiver(&self) -> Option<mpsc::UnboundedReceiver<EngineEvent>> {
        self.receiver
            .lock()
            .expect("receiver mutex poisoned")
            .take()
    }

    pub async fn list_dtos(&self) -> Result<Vec<DownloadDto>, AppError> {
        let rows = repo::list(&self.db).await?;
        let segments = repo::segments_by_download(&self.db).await?;
        let queued = queue_repo::list(&self.db).await?;
        let live = self.live.read().await;

        Ok(rows
            .into_iter()
            .map(|row| {
                let queue_entry = queued.iter().find(|entry| entry.download_id == row.id);
                let segment_rows: &[SegmentRow] = segments
                    .get(&row.id)
                    .map(|value| value.as_slice())
                    .unwrap_or(&[]);
                let live_entry = live.get(&row.id);
                let scheduled_at = queue_entry.and_then(|entry| entry.scheduled_at.clone());
                let is_queued = queue_entry.is_some() || row.status == "queued";
                Self::build_dto(row, segment_rows, live_entry, scheduled_at, is_queued)
            })
            .collect())
    }

    pub async fn dtos_for(&self, ids: &[String]) -> Result<Vec<DownloadDto>, AppError> {
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(dto) = self.dto(id).await? {
                out.push(dto);
            }
        }
        Ok(out)
    }

    pub async fn dto(&self, id: &str) -> Result<Option<DownloadDto>, AppError> {
        let Some(row) = repo::get(&self.db, id).await? else {
            return Ok(None);
        };
        let segments = repo::segments(&self.db, id).await?;
        let scheduled_at = queue_repo::scheduled_at(&self.db, id).await?;
        let queued = scheduled_at.is_some() || row.status == "queued";
        let live = self.live.read().await;
        Ok(Some(Self::build_dto(
            row,
            &segments,
            live.get(id),
            scheduled_at,
            queued,
        )))
    }

    fn build_dto(
        row: DownloadRow,
        segments: &[SegmentRow],
        live: Option<&LiveInfo>,
        scheduled_at: Option<String>,
        queued: bool,
    ) -> DownloadDto {
        let directory = PathBuf::from(&row.destination)
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();

        let mut downloaded = row.downloaded_bytes;
        let mut total = row.total_bytes;
        let mut status = row.status.clone();
        let mut speed = 0;
        let mut eta_secs = None;
        let mut active_connections = 0;

        if let Some(live) = live {
            downloaded = live.downloaded;
            if live.total.is_some() {
                total = live.total;
            }
            status = live.status.clone();
            speed = live.speed;
            eta_secs = live.eta_secs;
            active_connections = live.active_connections;
        }

        DownloadDto {
            id: row.id,
            url: row.url,
            final_url: row.final_url,
            file_name: row.file_name,
            destination: row.destination,
            directory,
            category_id: row.category_id,
            category: row.category,
            total_bytes: total,
            downloaded_bytes: downloaded,
            status,
            error: row.error,
            supports_ranges: row.supports_ranges,
            connections: row.connections,
            active_connections,
            speed,
            eta_secs,
            created_at: row.created_at,
            started_at: row.started_at,
            completed_at: row.completed_at,
            scheduled_at,
            queued,
            segments: segments.iter().map(|segment| segment.to_dto()).collect(),
            mirrors: serde_json::from_str(&row.mirrors).unwrap_or_default(),
        }
    }

    pub async fn queue_info(&self) -> Result<QueueInfo, AppError> {
        let pending = queue_repo::count(&self.db).await?;
        let settings = self.settings.read().await;
        Ok(QueueInfo {
            pending,
            active: self.engine.active_count() as i64,
            max_concurrent: settings.max_concurrent as i64,
            global_speed_limit: settings.global_speed_limit.map(|value| value as i64),
        })
    }

    /// Drop cached live progress for a download that no longer exists.
    pub async fn live_forget(&self, id: &str) {
        self.live.write().await.remove(id);
        self.last_progress_write
            .lock()
            .expect("progress write mutex poisoned")
            .remove(id);
    }

    pub async fn emit_queue(&self) {
        match self.queue_info().await {
            Ok(info) => {
                let _ = self.ui.send(UiEvent::Queue(info));
            }
            Err(err) => warn!(error = %err, "failed to compute queue info"),
        }
    }

    /// Single entry point for engine events: update the live cache, persist
    /// when appropriate, forward to the UI and react to terminal states.
    pub async fn apply_engine_event(&self, event: &EngineEvent) {
        let snapshot = &event.snapshot;
        self.update_live(snapshot).await;

        let persist_result = match event.phase {
            EnginePhase::Progress if !event.checkpoint => {
                if self.should_write_progress(&snapshot.id) {
                    self.persist_progress(snapshot).await
                } else {
                    Ok(())
                }
            }
            _ => self.persist_checkpoint(snapshot).await,
        };
        if let Err(err) = persist_result {
            warn!(download = %snapshot.id, error = %err, "failed to persist download state");
        }

        let _ = self.ui.send(UiEvent::Engine(event.clone()));

        if matches!(event.phase, EnginePhase::Finished) {
            self.finish_download(snapshot).await;
            if let Err(err) = crate::services::queue_service::pump(self).await {
                warn!(error = %err, "queue pump failed after completion");
            }
        }
        if !matches!(event.phase, EnginePhase::Progress) {
            self.emit_queue().await;
        }
    }

    async fn update_live(&self, snapshot: &DownloadSnapshot) {
        let mut live = self.live.write().await;
        if snapshot.status.is_active() {
            live.insert(
                snapshot.id.clone(),
                LiveInfo {
                    speed: snapshot.speed as i64,
                    eta_secs: snapshot.eta_secs.map(|value| value as i64),
                    downloaded: snapshot.downloaded_bytes as i64,
                    total: snapshot.total_bytes.map(|value| value as i64),
                    status: snapshot.status.as_str().to_string(),
                    active_connections: snapshot.active_connections as i64,
                },
            );
        } else if let Some(entry) = live.get_mut(&snapshot.id) {
            entry.speed = 0;
            entry.eta_secs = None;
            entry.active_connections = 0;
            entry.downloaded = snapshot.downloaded_bytes as i64;
            entry.status = snapshot.status.as_str().to_string();
        }
    }

    fn should_write_progress(&self, id: &str) -> bool {
        let mut guard = self
            .last_progress_write
            .lock()
            .expect("progress write mutex poisoned");
        let now = Instant::now();
        match guard.get(id) {
            Some(last) if now.duration_since(*last) < PROGRESS_WRITE_INTERVAL => false,
            _ => {
                guard.insert(id.to_string(), now);
                true
            }
        }
    }

    async fn persist_progress(&self, snapshot: &DownloadSnapshot) -> Result<(), AppError> {
        repo::set_progress(
            &self.db,
            &snapshot.id,
            snapshot.downloaded_bytes as i64,
            snapshot.total_bytes.map(|value| value as i64),
        )
        .await?;
        Ok(())
    }

    async fn persist_checkpoint(&self, snapshot: &DownloadSnapshot) -> Result<(), AppError> {
        let segments: Vec<SegmentRow> = snapshot
            .segments
            .iter()
            .map(|segment| SegmentRow {
                idx: segment.index as i64,
                start_byte: segment.start as i64,
                end_byte: segment.end as i64,
                downloaded: segment.downloaded as i64,
            })
            .collect();

        repo::set_progress(
            &self.db,
            &snapshot.id,
            snapshot.downloaded_bytes as i64,
            snapshot.total_bytes.map(|value| value as i64),
        )
        .await?;
        repo::set_status(
            &self.db,
            &snapshot.id,
            snapshot.status.as_str(),
            snapshot.error.as_deref(),
        )
        .await?;
        repo::replace_segments(&self.db, &snapshot.id, &segments).await?;
        if snapshot.status.is_active() {
            repo::mark_started(&self.db, &snapshot.id, &now_iso()).await?;
        }
        Ok(())
    }

    async fn finish_download(&self, snapshot: &DownloadSnapshot) {
        let Ok(Some(row)) = repo::get(&self.db, &snapshot.id).await else {
            return;
        };
        let now = now_iso();
        match snapshot.status {
            DownloadStatus::Completed => {
                if let Err(err) = repo::mark_completed(&self.db, &snapshot.id, &now).await {
                    warn!(error = %err, "failed to mark download complete");
                }
                let _ = repo::replace_segments(&self.db, &snapshot.id, &[]).await;
                let _ = repo::push_history(&self.db, &row, "completed", &now).await;
                self.live.write().await.remove(&snapshot.id);
                self.last_progress_write
                    .lock()
                    .expect("progress write mutex poisoned")
                    .remove(&snapshot.id);
                // The finished runtime no longer owns anything.
                self.engine.release(&snapshot.id);
            }
            DownloadStatus::Failed => {
                let _ = repo::push_history(&self.db, &row, "failed", &now).await;
                // Captured downloads that failed get handed back to the
                // browser (legacy fallback via the extension).
                if row.headers.contains("X-PDM-Source") {
                    crate::services::native_host::record_capture_failure(
                        &snapshot.id,
                        &row.url,
                        Some(&row.file_name),
                    );
                }
            }
            _ => {}
        }
    }
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
