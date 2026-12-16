//! App session: single owner of runtime state; command loop and event
//! dispatcher share it, so persistence/progress/settings flow through one place.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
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

/// Rate limit for forwarding progress events to the UI.
const UI_FORWARD_INTERVAL: Duration = Duration::from_millis(250);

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
    /// Running yt-dlp video downloads (abort handles), keyed by row id.
    pub video_tasks: StdMutex<HashMap<String, tokio::task::AbortHandle>>,
    receiver: StdMutex<Option<mpsc::UnboundedReceiver<EngineEvent>>>,
    last_progress_write: StdMutex<HashMap<String, Instant>>,
    last_ui_forward: StdMutex<HashMap<String, Instant>>,
    weak_self: std::sync::OnceLock<std::sync::Weak<AppSession>>,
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
        // One-time migration 8/24 → 32/64 defaults unless already migrated;
        // marker key prevents re-bumping user values.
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
                // Hill-climbing workers: start at requested count, burst to
                // cap after first throughput sample, probe while improving.
                adaptive_connections: true,
                global_speed_limit: settings.global_speed_limit,
                http: download_engine::HttpClientConfig {
                    proxy: (!settings.proxy.trim().is_empty())
                        .then(|| settings.proxy.trim().to_string()),
                    ..Default::default()
                },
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

        let session = Arc::new(Self {
            db,
            engine,
            settings: RwLock::new(settings),
            paths,
            scheduler: StdMutex::new(scheduler),
            ui,
            live: RwLock::new(HashMap::new()),
            video_tasks: StdMutex::new(HashMap::new()),
            receiver: StdMutex::new(Some(rx)),
            last_progress_write: StdMutex::new(HashMap::new()),
            last_ui_forward: StdMutex::new(HashMap::new()),
            weak_self: std::sync::OnceLock::new(),
        });
        let _ = session.weak_self.set(Arc::downgrade(&session));
        Ok(session)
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
        crate::services::tray::set_close_hides(next.minimize_to_tray);
        // Best effort: a locked-down Run key must not fail a settings save.
        if let Err(err) =
            crate::services::tray::autostart::set_start_with_windows(next.start_with_windows)
        {
            warn!(error = %err, "could not update start-with-Windows setting");
        }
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

    /// Watchdog rows: active/queued/failed only, no segment map; watchdog
    /// runs every 10s even idle, must not scan history.
    pub async fn watchdog_dtos(&self) -> Result<Vec<DownloadDto>, AppError> {
        let rows = repo::list_watchdog(&self.db).await?;
        let live = self.live.read().await;
        Ok(rows
            .into_iter()
            .map(|row| {
                let queued = row.status == "queued";
                let live_entry = live.get(&row.id);
                Self::build_dto(row, &[], live_entry, None, queued)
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
            speed_limit: row.speed_limit,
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

    /// Strong self reference for spawning tasks that outlive a call.
    pub(crate) fn arc_self(&self) -> Option<Arc<AppSession>> {
        self.weak_self.get().and_then(std::sync::Weak::upgrade)
    }

    /// Drop cached live progress for a download that no longer exists.
    pub async fn live_forget(&self, id: &str) {
        self.live.write().await.remove(id);
        self.last_progress_write
            .lock()
            .expect("progress write mutex poisoned")
            .remove(id);
        self.last_ui_forward
            .lock()
            .expect("ui forward mutex poisoned")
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

    /// Single engine-event entry: update cache, persist, forward to UI,
    /// react to terminal states.
    pub async fn apply_engine_event(self: &Arc<Self>, event: &EngineEvent) {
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

        let forward = !matches!(event.phase, EnginePhase::Progress)
            || event.checkpoint
            || self.should_forward_ui(&snapshot.id);
        if forward {
            let _ = self.ui.send(UiEvent::Engine(event.clone()));
        }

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
        let active = snapshot.status.is_active();
        if let Some(entry) = live.get_mut(&snapshot.id) {
            entry.speed = if active { snapshot.speed as i64 } else { 0 };
            entry.eta_secs = if active {
                snapshot.eta_secs.map(|value| value as i64)
            } else {
                None
            };
            entry.downloaded = snapshot.downloaded_bytes as i64;
            entry.total = snapshot.total_bytes.map(|value| value as i64);
            if entry.status != snapshot.status.as_str() {
                entry.status = snapshot.status.as_str().to_string();
            }
            entry.active_connections = if active {
                snapshot.active_connections as i64
            } else {
                0
            };
        } else if active {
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

    fn should_forward_ui(&self, id: &str) -> bool {
        let mut guard = self
            .last_ui_forward
            .lock()
            .expect("ui forward mutex poisoned");
        let now = Instant::now();
        match guard.get(id) {
            Some(last) if now.duration_since(*last) < UI_FORWARD_INTERVAL => false,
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
        // One transaction: single UPDATE + bulk upsert, replacing up to
        // 256 per-segment inserts every two seconds.
        let started_at = snapshot.status.is_active().then(now_iso);
        repo::persist_checkpoint(
            &self.db,
            &snapshot.id,
            snapshot.downloaded_bytes as i64,
            snapshot.total_bytes.map(|value| value as i64),
            snapshot.status.as_str(),
            snapshot.error.as_deref(),
            started_at.as_deref(),
            &segments,
        )
        .await?;
        Ok(())
    }

    async fn finish_download(self: &Arc<Self>, snapshot: &DownloadSnapshot) {
        let Ok(Some(row)) = repo::get(&self.db, &snapshot.id).await else {
            return;
        };
        let now = now_iso();
        match snapshot.status {
            DownloadStatus::Completed => {
                // Integrity first: a `.sha256` sidecar next to the download
                // URL must match the finished file when one exists.
                if let SidecarVerdict::Mismatch(message) = self.verify_sidecar(&row).await {
                    let _ =
                        repo::set_status(&self.db, &snapshot.id, "failed", Some(&message)).await;
                    let _ = repo::push_history(&self.db, &row, "failed", &now).await;
                    if row.headers.contains("X-PDM-Source") {
                        crate::services::native_host::record_capture_failure(
                            &snapshot.id,
                            &row.url,
                            Some(&row.file_name),
                        );
                    }
                    return;
                }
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
                self.last_ui_forward
                    .lock()
                    .expect("ui forward mutex poisoned")
                    .remove(&snapshot.id);
                // The finished runtime no longer owns anything.
                self.engine.release(&snapshot.id);
                self.after_completed_side_effects(&row).await;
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

    /// Fetch `<url>.sha256` when present and compare with the finished file.
    async fn verify_sidecar(&self, row: &DownloadRow) -> SidecarVerdict {
        let base = row.final_url.clone().unwrap_or_else(|| row.url.clone());
        let sidecar_url = format!("{base}.sha256");
        let Ok(parsed) = url::Url::parse(&sidecar_url) else {
            return SidecarVerdict::Skipped;
        };
        if pdm_network::is_blocked_automatic_host(&parsed) {
            return SidecarVerdict::Skipped;
        }
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(pdm_network::redirect_policy(5))
            .build()
        {
            Ok(client) => client,
            Err(_) => return SidecarVerdict::Skipped,
        };
        let Ok(mut response) = client.get(&sidecar_url).send().await else {
            return SidecarVerdict::Skipped;
        };
        if !response.status().is_success() {
            return SidecarVerdict::Skipped;
        }
        if pdm_network::is_blocked_automatic_host(response.url()) {
            return SidecarVerdict::Skipped;
        }
        let mut text = String::new();
        let mut overflow = false;
        while let Ok(Some(chunk)) = response.chunk().await {
            if text.len() + chunk.len() > 64 * 1024 {
                overflow = true;
                break;
            }
            text.push_str(&String::from_utf8_lossy(&chunk));
        }
        if overflow {
            return SidecarVerdict::Skipped;
        }
        let Some(expected) = text
            .split_whitespace()
            .next()
            .filter(|token| token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()))
        else {
            return SidecarVerdict::Skipped;
        };
        let expected = expected.to_string();
        let dest = PathBuf::from(&row.destination);
        let actual = tokio::task::spawn_blocking(move || hash_file_sync(&dest))
            .await
            .ok()
            .flatten();
        match actual {
            Some(actual) if actual.eq_ignore_ascii_case(&expected) => SidecarVerdict::Verified,
            Some(actual) => SidecarVerdict::Mismatch(format!(
                "SHA-256 mismatch: expected {expected}, got {actual}"
            )),
            None => SidecarVerdict::Skipped,
        }
    }

    /// Post-completion hooks: auto-extract archives, optional Defender scan.
    async fn after_completed_side_effects(self: &Arc<Self>, row: &DownloadRow) {
        let settings = self.settings_snapshot().await;
        let dest = PathBuf::from(&row.destination);

        if settings.auto_extract
            && let Some(stem) = dest.file_stem()
        {
            let out_dir = dest
                .parent()
                .map(|parent| parent.join(stem))
                .unwrap_or_else(|| PathBuf::from(stem));
            let src = dest.clone();
            let result = tokio::task::spawn_blocking(move || extract_archive(&src, &out_dir)).await;
            if let Ok(Err(err)) = result {
                warn!(error = %err, path = %dest.display(), "auto-extract failed");
            }
        }

        if settings.scan_after_download {
            let db = self.db.clone();
            let ui = self.ui_sender();
            let id = row.id.clone();
            let flagged_row = row.clone();
            let scan_path = dest.clone();
            let session = self.clone();
            tokio::spawn(async move {
                let code =
                    tokio::task::spawn_blocking(move || scan_file_blocking(&scan_path)).await;
                if let Ok(Some(code)) = code
                    && code != 0
                {
                    let _ = repo::set_status(
                        &db,
                        &id,
                        "failed",
                        Some("Antivirus scan flagged this file"),
                    )
                    .await;
                    let _ = repo::push_history(&db, &flagged_row, "failed", &now_iso()).await;
                    let _ = ui.send(crate::services::NoticeKind::error(
                        "Antivirus flagged a completed download",
                    ));
                    session.emit_queue().await;
                }
            });
        }
    }

    /// Export settings + download metadata to a JSON backup file.
    pub async fn export_backup(&self, path: &Path) -> Result<usize, AppError> {
        let settings = self.settings_snapshot().await;
        let rows = repo::list(&self.db).await?;
        let downloads: Vec<BackupDownload> = rows
            .iter()
            .map(|row| BackupDownload {
                url: row.url.clone(),
                final_url: row.final_url.clone(),
                file_name: row.file_name.clone(),
                destination: row.destination.clone(),
                total_bytes: row.total_bytes,
                status: row.status.clone(),
                created_at: row.created_at.clone(),
            })
            .collect();
        let backup = BackupFile {
            version: 1,
            exported_at: now_iso(),
            settings,
            downloads: downloads.clone(),
        };
        let text = serde_json::to_string_pretty(&backup)
            .map_err(|err| AppError::Message(err.to_string()))?;
        tokio::fs::write(path, text).await?;
        Ok(downloads.len())
    }

    /// Import a backup: replace settings, re-add missing downloads paused.
    pub async fn import_backup(&self, path: &Path) -> Result<usize, AppError> {
        let text = tokio::fs::read_to_string(path).await?;
        let backup: BackupFile = serde_json::from_str(&text)
            .map_err(|err| AppError::Invalid(format!("Invalid backup file: {err}")))?;
        self.save_settings(backup.settings.clone()).await?;
        let existing = repo::list(&self.db).await?;
        let mut seen: HashSet<(String, String)> = existing
            .iter()
            .map(|row| (row.url.clone(), row.destination.clone()))
            .collect();
        let mut imported = 0usize;
        for entry in &backup.downloads {
            if !seen.insert((entry.url.clone(), entry.destination.clone())) {
                continue;
            }
            let category_id =
                crate::database::categories::match_extension(&self.db, &entry.file_name)
                    .await?
                    .map(|category| category.id);
            let id = uuid::Uuid::new_v4().to_string();
            crate::database::downloads::insert(
                &self.db,
                &crate::database::downloads::NewDownload {
                    id: &id,
                    url: &entry.url,
                    final_url: entry.final_url.as_deref(),
                    file_name: &entry.file_name,
                    destination: &entry.destination,
                    category_id,
                    total_bytes: entry.total_bytes,
                    etag: None,
                    last_modified: None,
                    supports_ranges: true,
                    connections: backup.settings.max_connections as i64,
                    status: "paused",
                    created_at: &entry.created_at,
                    mirrors: "[]",
                    headers: "[]",
                    speed_limit: None,
                },
            )
            .await?;
            imported += 1;
        }
        Ok(imported)
    }
}

enum SidecarVerdict {
    Verified,
    Skipped,
    Mismatch(String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct BackupFile {
    version: u32,
    exported_at: String,
    settings: AppSettings,
    downloads: Vec<BackupDownload>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct BackupDownload {
    url: String,
    final_url: Option<String>,
    file_name: String,
    destination: String,
    total_bytes: Option<i64>,
    status: String,
    created_at: String,
}

fn hash_file_sync(path: &Path) -> Option<String> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

#[cfg(windows)]
fn quiet_command(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(program);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// True when every listed member stays inside extraction root.
pub(crate) fn archive_listing_is_safe(listing: &str) -> bool {
    listing.lines().all(|raw| {
        let name = raw.trim();
        if name.is_empty() {
            return true;
        }
        if name.starts_with('/') || name.starts_with('\\') {
            return false;
        }
        let bytes = name.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            return false;
        }
        !name.split(['/', '\\']).any(|part| part == "..")
    })
}

/// True when a verbose listing shows symlink or hardlink members.
pub(crate) fn archive_listing_has_links(listing: &str) -> bool {
    listing.lines().any(|line| {
        let first = line.split_whitespace().next().unwrap_or("");
        matches!(first.chars().next(), Some('l' | 'h'))
    })
}

fn extract_archive(path: &Path, out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|err| err.to_string())?;
    #[cfg(windows)]
    {
        let listing = quiet_command("tar.exe")
            .args(["-tf", &path.display().to_string()])
            .output()
            .map_err(|err| err.to_string())?;
        if !listing.status.success()
            || !archive_listing_is_safe(&String::from_utf8_lossy(&listing.stdout))
        {
            return Err("unsafe archive members".to_string());
        }
        let verbose = quiet_command("tar.exe")
            .args(["-tvf", &path.display().to_string()])
            .output()
            .map_err(|err| err.to_string())?;
        if !verbose.status.success()
            || archive_listing_has_links(&String::from_utf8_lossy(&verbose.stdout))
        {
            return Err("unsafe archive members".to_string());
        }
        let status = quiet_command("tar.exe")
            .args([
                "-xf",
                &path.display().to_string(),
                "-C",
                &out_dir.display().to_string(),
            ])
            .status()
            .map_err(|err| err.to_string())?;
        if status.success() {
            return Ok(());
        }
        Err(format!("tar extraction failed ({status})"))
    }
    #[cfg(not(windows))]
    {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let (program, args): (&str, Vec<String>) = if ext == "zip" {
            (
                "unzip",
                vec![
                    "-o".to_string(),
                    path.display().to_string(),
                    "-d".to_string(),
                    out_dir.display().to_string(),
                ],
            )
        } else {
            (
                "tar",
                vec![
                    "-xf".to_string(),
                    path.display().to_string(),
                    "-C".to_string(),
                    out_dir.display().to_string(),
                ],
            )
        };
        let (list_program, list_args): (&str, Vec<String>) = if ext == "zip" {
            ("unzip", vec!["-Z1".to_string(), path.display().to_string()])
        } else {
            ("tar", vec!["-tf".to_string(), path.display().to_string()])
        };
        let listing = std::process::Command::new(list_program)
            .args(&list_args)
            .output()
            .map_err(|err| err.to_string())?;
        if !listing.status.success()
            || !archive_listing_is_safe(&String::from_utf8_lossy(&listing.stdout))
        {
            return Err("unsafe archive members".to_string());
        }
        let links_safe = if ext == "zip" {
            let bsdtar = std::process::Command::new("bsdtar")
                .args(["-tvf", &path.display().to_string()])
                .output();
            match bsdtar {
                Ok(out) if out.status.success() => {
                    !archive_listing_has_links(&String::from_utf8_lossy(&out.stdout))
                }
                _ => match std::process::Command::new("unzip")
                    .args(["-Z", "-l", &path.display().to_string()])
                    .output()
                {
                    Ok(out) if out.status.success() => {
                        !archive_listing_has_links(&String::from_utf8_lossy(&out.stdout))
                    }
                    _ => false,
                },
            }
        } else {
            match std::process::Command::new("tar")
                .args(["-tvf", &path.display().to_string()])
                .output()
            {
                Ok(out) if out.status.success() => {
                    !archive_listing_has_links(&String::from_utf8_lossy(&out.stdout))
                }
                _ => false,
            }
        };
        if !links_safe {
            return Err("unsafe archive members".to_string());
        }
        let status = std::process::Command::new(program)
            .args(&args)
            .status()
            .map_err(|err| err.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{program} extraction failed ({status})"))
        }
    }
}

fn scan_file_blocking(path: &Path) -> Option<i32> {
    #[cfg(windows)]
    {
        let program_files = std::env::var_os("ProgramFiles")?;
        let exe = PathBuf::from(program_files)
            .join("Windows Defender")
            .join("MpCmdRun.exe");
        if !exe.exists() {
            return None;
        }
        let target = path.display().to_string();
        let output = quiet_command(exe.to_str()?)
            .args(["-Scan", "-ScanType", "3", "-File", &target])
            .output()
            .ok()?;
        Some(output.status.code().unwrap_or(-1))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[cfg(test)]
mod archive_safety_tests {
    use super::{archive_listing_has_links, archive_listing_is_safe};

    #[test]
    fn safe_relative_members_pass() {
        assert!(archive_listing_is_safe("folder/file.txt\nfile2.bin\n"));
        assert!(archive_listing_is_safe(""));
        assert!(archive_listing_is_safe("a..b/c.txt\n"));
    }

    #[test]
    fn traversal_and_absolute_members_fail() {
        assert!(!archive_listing_is_safe("../evil.txt\n"));
        assert!(!archive_listing_is_safe("ok/../../evil.txt\n"));
        assert!(!archive_listing_is_safe("/etc/passwd\n"));
        assert!(!archive_listing_is_safe("C:\\evil.txt\n"));
        assert!(!archive_listing_is_safe("good.txt\n..\\evil.txt\n"));
    }

    #[test]
    fn verbose_listings_with_links_fail() {
        assert!(!archive_listing_has_links(
            "-rw-r--r-- 0 user group 12 Jan 01 00:00 file.txt\n"
        ));
        assert!(archive_listing_has_links(
            "lrwxrwxrwx 0 user group 7 Jan 01 00:00 link -> target\n"
        ));
        assert!(archive_listing_has_links(
            "hrw-r--r-- 0 user group 12 Jan 01 00:00 hard.bin\n"
        ));
        assert!(!archive_listing_has_links(
            "Archive:  test.zip\nZip file size: 123 bytes\n-rw-r--r-- 3.0 unx 12 b- storable file.txt\n"
        ));
    }
}
