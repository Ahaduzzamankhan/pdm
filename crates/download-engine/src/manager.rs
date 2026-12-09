//! Download manager: task registry, transfer workers and lifecycle control.
//!
//! State transitions are serialized through a per-download mutex and a
//! completion signal, so a pause that races with a natural completion can
//! never leave the record half-updated.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, IF_RANGE, RANGE};
use reqwest::StatusCode;
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::{info, warn};

use crate::client::{parse_content_range, HttpClient, HttpClientConfig};
use crate::error::{EngineError, Result};
use crate::resume::{file_name_of, part_path, verify_resume, ResumeRecord, ResumeVerdict};
use crate::segments::{plan, SegmentTable, MAX_CONNECTIONS};
use crate::{
    DownloadId, DownloadSnapshot, DownloadStatus, EngineEvent, EnginePhase, EventSink,
    DEFAULT_CHECKPOINT_INTERVAL, DEFAULT_PROGRESS_INTERVAL,
};

/// What the caller wants downloaded. Built by the application from a database
/// row, so a restart can hand back the exact same request plus saved progress.
#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub id: DownloadId,
    pub url: String,
    /// Final path. The engine refuses to start if it already exists.
    pub destination: std::path::PathBuf,
    /// Requested connections; the engine clamps and lowers this as needed.
    pub connections: u32,
    pub max_retries: u32,
    /// Persisted progress from a previous run, if any.
    pub resume: Option<ResumeRecord>,
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub http: HttpClientConfig,
    pub default_connections: u32,
    pub max_retries: u32,
    pub global_speed_limit: Option<u64>,
    pub progress_interval: Duration,
    pub checkpoint_interval: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            http: HttpClientConfig::default(),
            default_connections: 8,
            max_retries: 5,
            global_speed_limit: None,
            progress_interval: DEFAULT_PROGRESS_INTERVAL,
            checkpoint_interval: DEFAULT_CHECKPOINT_INTERVAL,
        }
    }
}

/// Token bucket shared by every connection. A rate of 0 means unlimited.
pub struct SpeedLimiter {
    rate: AtomicU64,
    tokens: Mutex<(f64, Option<Instant>)>,
}

impl SpeedLimiter {
    pub fn new(rate: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(rate.unwrap_or(0)),
            tokens: Mutex::new((0.0, None)),
        }
    }

    pub fn set_rate(&self, rate: Option<u64>) {
        self.rate.store(rate.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn rate(&self) -> Option<u64> {
        match self.rate.load(Ordering::Relaxed) {
            0 => None,
            rate => Some(rate),
        }
    }

    /// Wait until `bytes` may be transferred. Never holds a lock across await.
    pub async fn acquire(&self, bytes: u64) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 || bytes == 0 {
            return;
        }
        let wait = {
            let mut state = self.tokens.lock().expect("speed limiter poisoned");
            let (tokens, last) = &mut *state;
            let now = Instant::now();
            let elapsed = last.map(|at| now.duration_since(at).as_secs_f64()).unwrap_or(0.0);
            let capacity = (rate as f64) * 0.5;
            *tokens = (*tokens + elapsed * rate as f64).min(capacity);
            *last = Some(now);
            let needed = bytes as f64;
            if *tokens >= needed {
                *tokens -= needed;
                None
            } else {
                let deficit = needed - *tokens;
                *tokens = 0.0;
                Some(Duration::from_secs_f64(deficit / rate as f64))
            }
        };
        if let Some(wait) = wait {
            sleep(wait.min(Duration::from_secs(2))).await;
        }
    }
}

struct Runtime {
    id: DownloadId,
    url: String,
    final_url: String,
    file_name: String,
    destination: std::path::PathBuf,
    total: Option<u64>,
    supports_ranges: bool,
    etag: Option<String>,
    requested_connections: u32,
    max_retries: u32,
    table: Arc<SegmentTable>,
    status: Mutex<DownloadStatus>,
    error: Mutex<Option<String>>,
    speed: AtomicU64,
    pause: AtomicBool,
    cancel: AtomicBool,
    task: Mutex<Option<JoinHandle<()>>>,
    finished_tx: watch::Sender<bool>,
    finished_rx: watch::Receiver<bool>,
}

impl Runtime {
    fn status(&self) -> DownloadStatus {
        *self.status.lock().expect("status mutex poisoned")
    }

    fn set_status(&self, status: DownloadStatus, error: Option<String>) {
        let mut guard = self.status.lock().expect("status mutex poisoned");
        *guard = status;
        drop(guard);
        *self.error.lock().expect("error mutex poisoned") = error;
    }

    fn set_speed(&self, speed: u64) {
        self.speed.store(speed, Ordering::Relaxed);
    }

    fn is_stopped(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) || self.pause.load(Ordering::SeqCst)
    }
}

/// The engine facade. Cheap to clone via `Arc`; all mutable state is internal.
pub struct Engine {
    config: EngineConfig,
    http: HttpClient,
    sink: Arc<dyn EventSink>,
    limiter: Arc<SpeedLimiter>,
    downloads: RwLock<HashMap<DownloadId, Arc<Runtime>>>,
}

impl Engine {
    pub fn new(config: EngineConfig, sink: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        let http = HttpClient::new(&config.http)?;
        let limiter = Arc::new(SpeedLimiter::new(config.global_speed_limit));
        Ok(Arc::new(Self {
            config,
            http,
            sink,
            limiter,
            downloads: RwLock::new(HashMap::new()),
        }))
    }

    pub fn default_connections(&self) -> u32 {
        self.config.default_connections
    }

    pub fn set_global_speed_limit(&self, limit: Option<u64>) {
        self.limiter.set_rate(limit);
    }

    pub fn global_speed_limit(&self) -> Option<u64> {
        self.limiter.rate()
    }

    pub async fn probe(&self, url: &str) -> Result<crate::RemoteProbe> {
        self.http.probe(url).await
    }

    /// Start (or continue) a download. Returns once the worker owns the task.
    pub async fn start(self: &Arc<Self>, spec: DownloadSpec) -> Result<DownloadSnapshot> {
        {
            let guard = self.downloads.read().expect("engine registry poisoned");
            if guard.contains_key(&spec.id) {
                return Err(EngineError::Other(format!(
                    "download {} is already tracked",
                    spec.id
                )));
            }
        }
        if spec.destination.exists() {
            return Err(EngineError::DestinationExists(
                spec.destination.display().to_string(),
            ));
        }

        let probe = self.http.probe(&spec.url).await?;
        let mut resume_segments = Vec::new();
        if let Some(record) = &spec.resume {
            match verify_resume(probe.total_bytes, probe.etag.as_deref(), record) {
                ResumeVerdict::Continue => {
                    resume_segments = record.segments.clone();
                    info!(
                        download = %spec.id,
                        segments = resume_segments.len(),
                        "resuming download"
                    );
                }
                ResumeVerdict::Restart(reason) => {
                    warn!(download = %spec.id, reason, "discarding saved progress");
                }
            }
        }

        let connections = spec.connections.clamp(1, MAX_CONNECTIONS);
        let table = if resume_segments.is_empty() || !probe.supports_ranges {
            Arc::new(SegmentTable::new(
                &plan(probe.total_bytes, connections),
                probe.total_bytes,
            ))
        } else {
            Arc::new(SegmentTable::from_states(
                &resume_segments,
                probe.total_bytes,
            ))
        };

        let (finished_tx, finished_rx) = watch::channel(false);
        let runtime = Arc::new(Runtime {
            id: spec.id.clone(),
            url: spec.url.clone(),
            final_url: probe.final_url.clone(),
            file_name: file_name_of(&spec.destination),
            destination: spec.destination.clone(),
            total: probe.total_bytes,
            supports_ranges: probe.supports_ranges,
            etag: probe.etag.clone(),
            requested_connections: connections,
            max_retries: spec.max_retries.max(1),
            table,
            status: Mutex::new(DownloadStatus::Connecting),
            error: Mutex::new(None),
            speed: AtomicU64::new(0),
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            task: Mutex::new(None),
            finished_tx,
            finished_rx,
        });

        self.downloads
            .write()
            .expect("engine registry poisoned")
            .insert(spec.id, Arc::clone(&runtime));
        self.spawn_worker(&runtime);
        Ok(Self::snapshot_of(&runtime))
    }

    fn spawn_worker(self: &Arc<Self>, runtime: &Arc<Runtime>) {
        let engine = Arc::clone(self);
        let worker_runtime = Arc::clone(runtime);
        let handle = tokio::spawn(async move { engine.run(worker_runtime).await });
        *runtime.task.lock().expect("task mutex poisoned") = Some(handle);
    }

    /// Request a graceful stop. Resolves once the worker has released the
    /// transfer and the final progress has been reported.
    pub async fn pause(&self, id: &str) -> Result<DownloadSnapshot> {
        let runtime = self.runtime(id)?;
        let current = runtime.status();
        if !current.is_active() {
            return Err(EngineError::InvalidTransition {
                from: current.to_string(),
                to: DownloadStatus::Paused.to_string(),
            });
        }
        runtime.pause.store(true, Ordering::SeqCst);
        Self::wait_finished(&runtime).await;
        Ok(Self::snapshot_of(&runtime))
    }

    /// Abort the transfer, keeping partial data on disk so it can be resumed.
    pub async fn cancel(&self, id: &str) -> Result<DownloadSnapshot> {
        let runtime = self.runtime(id)?;
        let current = runtime.status();
        if !current.is_active() {
            return Err(EngineError::InvalidTransition {
                from: current.to_string(),
                to: DownloadStatus::Canceled.to_string(),
            });
        }
        runtime.cancel.store(true, Ordering::SeqCst);
        Self::wait_finished(&runtime).await;
        Ok(Self::snapshot_of(&runtime))
    }

    /// Drop a finished runtime from the registry so a new worker may start.
    /// Returns false while the download is still active.
    pub fn release(&self, id: &str) -> bool {
        let mut guard = self.downloads.write().expect("engine registry poisoned");
        if let Some(runtime) = guard.get(id) {
            if runtime.status().is_active() {
                return false;
            }
        }
        guard.remove(id).is_some()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .contains_key(id)
    }

    pub fn snapshot(&self, id: &str) -> Option<DownloadSnapshot> {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .get(id)
            .map(|runtime| Self::snapshot_of(runtime))
    }

    pub fn snapshots(&self) -> Vec<DownloadSnapshot> {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .values()
            .map(|runtime| Self::snapshot_of(runtime))
            .collect()
    }

    pub fn active_count(&self) -> usize {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .values()
            .filter(|runtime| runtime.status().is_active())
            .count()
    }

    /// Stop every worker and wait for them to flush. Used on application exit.
    pub async fn shutdown(&self) {
        let runtimes: Vec<Arc<Runtime>> = {
            let guard = self.downloads.read().expect("engine registry poisoned");
            guard.values().cloned().collect()
        };
        for runtime in &runtimes {
            runtime.cancel.store(true, Ordering::SeqCst);
        }
        for runtime in runtimes {
            Self::wait_finished(&runtime).await;
        }
    }

    fn runtime(&self, id: &str) -> Result<Arc<Runtime>> {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .get(id)
            .cloned()
            .ok_or(EngineError::NotFound)
    }

    async fn wait_finished(runtime: &Arc<Runtime>) {
        if *runtime.finished_rx.borrow() {
            return;
        }
        let mut receiver = runtime.finished_rx.clone();
        let _ = receiver.wait_for(|finished| *finished).await;
    }

    fn snapshot_of(runtime: &Runtime) -> DownloadSnapshot {
        let downloaded = runtime.table.downloaded();
        let status = runtime.status();
        let speed = runtime.speed.load(Ordering::Relaxed);
        let eta_secs = match (runtime.total, speed) {
            (Some(total), speed) if speed > 0 && total > downloaded => {
                Some((total - downloaded) / speed)
            }
            _ => None,
        };
        DownloadSnapshot {
            id: runtime.id.clone(),
            url: runtime.url.clone(),
            final_url: runtime.final_url.clone(),
            file_name: runtime.file_name.clone(),
            destination: runtime.destination.display().to_string(),
            status,
            total_bytes: runtime.total,
            downloaded_bytes: downloaded,
            speed,
            eta_secs,
            connections: runtime.requested_connections,
            active_connections: if status == DownloadStatus::Downloading {
                runtime.table.active_connections()
            } else {
                0
            },
            supports_ranges: runtime.supports_ranges,
            segments: runtime.table.states(),
            error: runtime.error.lock().expect("error mutex poisoned").clone(),
        }
    }

    fn emit(&self, runtime: &Runtime, phase: EnginePhase, checkpoint: bool) {
        self.sink.emit(EngineEvent {
            phase,
            snapshot: Self::snapshot_of(runtime),
            checkpoint,
        });
    }

    async fn run(self: Arc<Self>, runtime: Arc<Runtime>) {
        runtime.set_status(DownloadStatus::Connecting, None);
        self.emit(&runtime, EnginePhase::Started, true);

        let outcome = self.transfer(&runtime).await;
        let paused = runtime.pause.load(Ordering::SeqCst);
        let canceled = runtime.cancel.load(Ordering::SeqCst);

        let (status, error) = match outcome {
            Ok(()) => {
                if canceled {
                    (DownloadStatus::Canceled, None)
                } else if paused || !runtime.table.is_complete() {
                    (DownloadStatus::Paused, None)
                } else {
                    (DownloadStatus::Completed, None)
                }
            }
            Err(EngineError::Canceled) => (DownloadStatus::Canceled, None),
            Err(err) if paused => (DownloadStatus::Paused, Some(err.to_string())),
            Err(err) => (DownloadStatus::Failed, Some(err.to_string())),
        };

        runtime.set_speed(0);
        runtime.set_status(status, error);
        self.emit(&runtime, EnginePhase::Finished, true);
        let _ = runtime.finished_tx.send(true);
        info!(
            download = %runtime.id,
            status = status.as_str(),
            bytes = runtime.table.downloaded(),
            "download left the active set"
        );
    }

    async fn transfer(self: &Arc<Self>, runtime: &Arc<Runtime>) -> Result<()> {
        let temp = part_path(&runtime.destination);
        if let Some(parent) = runtime.destination.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        // A download with no progress yet must not inherit bytes from an
        // abandoned attempt of the same name.
        if runtime.table.is_untouched() {
            match tokio::fs::remove_file(&temp).await {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }

        let file = OpenOptions::new().create(true).write(true).open(&temp).await?;
        if let Some(total) = runtime.total {
            if file.metadata().await?.len() != total {
                file.set_len(total).await?;
            }
        }
        drop(file);

        runtime.set_status(DownloadStatus::Downloading, None);
        self.emit(runtime, EnginePhase::StateChanged, true);

        let finished = Arc::new(AtomicBool::new(false));
        let reporter = self.spawn_reporter(runtime, Arc::clone(&finished));

        let mut segments = Vec::with_capacity(runtime.table.len());
        for index in 0..runtime.table.len() {
            segments.push(transfer_segment(self, runtime, index));
        }
        let results = futures_util::future::join_all(segments).await;

        finished.store(true, Ordering::SeqCst);
        let _ = reporter.await;

        for result in results {
            if let Err(err) = result {
                return Err(err);
            }
        }

        if runtime.is_stopped() {
            return Ok(());
        }
        if !runtime.table.is_complete() {
            return Err(EngineError::Server(
                "transfer ended before the file was complete".into(),
            ));
        }
        self.finalize(runtime, &temp).await
    }

    async fn finalize(&self, runtime: &Arc<Runtime>, temp: &Path) -> Result<()> {
        if let Some(total) = runtime.total {
            let downloaded = runtime.table.downloaded();
            if downloaded != total {
                return Err(EngineError::Incomplete { downloaded, total });
            }
            let metadata = tokio::fs::metadata(temp).await?;
            if metadata.len() != total {
                return Err(EngineError::Incomplete {
                    downloaded: metadata.len(),
                    total,
                });
            }
        }
        // Never silently overwrite: a file that appeared while we were
        // downloading is a conflict, not a target.
        if runtime.destination.exists() {
            return Err(EngineError::DestinationExists(
                runtime.destination.display().to_string(),
            ));
        }
        tokio::fs::rename(temp, &runtime.destination).await?;
        info!(
            download = %runtime.id,
            path = %runtime.destination.display(),
            "download completed"
        );
        Ok(())
    }

    fn spawn_reporter(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        finished: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        let engine = Arc::clone(self);
        let runtime = Arc::clone(runtime);
        let interval = engine.config.progress_interval;
        let checkpoint_interval = engine.config.checkpoint_interval;
        tokio::spawn(async move {
            let mut last_tick = Instant::now();
            let mut last_bytes = runtime.table.downloaded();
            let mut last_checkpoint = Instant::now();
            loop {
                sleep(interval).await;
                let done = finished.load(Ordering::SeqCst);
                let now = Instant::now();
                let bytes = runtime.table.downloaded();
                let elapsed = now.duration_since(last_tick).as_secs_f64().max(0.001);
                let instant = (bytes.saturating_sub(last_bytes) as f64 / elapsed) as u64;
                let previous = runtime.speed.load(Ordering::Relaxed);
                let smoothed = if previous == 0 || instant == 0 {
                    instant
                } else {
                    (previous as f64 * 0.55 + instant as f64 * 0.45) as u64
                };
                runtime.set_speed(smoothed);
                let checkpoint = now.duration_since(last_checkpoint) >= checkpoint_interval;
                if checkpoint {
                    last_checkpoint = now;
                }
                engine.emit(&runtime, EnginePhase::Progress, checkpoint);
                last_tick = now;
                last_bytes = bytes;
                if done {
                    break;
                }
            }
            runtime.set_speed(0);
        })
    }
}

async fn transfer_segment(
    engine: &Arc<Engine>,
    runtime: &Arc<Runtime>,
    index: usize,
) -> Result<()> {
    let mut attempt = 0u32;
    loop {
        if runtime.is_stopped() {
            return Ok(());
        }
        match download_segment(engine, runtime, index).await {
            Ok(()) => return Ok(()),
            Err(err) => {
                if !err.is_retryable() {
                    return Err(err);
                }
                attempt += 1;
                if attempt > runtime.max_retries {
                    return Err(err);
                }
                let backoff = Duration::from_millis(400 * u64::pow(2, attempt.min(4)));
                warn!(
                    download = %runtime.id,
                    segment = index,
                    attempt,
                    error = %err,
                    "segment failed; retrying"
                );
                if !sleep_interruptible(runtime, backoff).await {
                    return Ok(());
                }
            }
        }
    }
}

/// One HTTP request covering the remaining bytes of a segment.
async fn download_segment(
    engine: &Arc<Engine>,
    runtime: &Arc<Runtime>,
    index: usize,
) -> Result<()> {
    let (start, end) = {
        let slot = runtime.table.slot(index);
        (slot.start, slot.end)
    };
    let mut offset = runtime.table.slot(index).downloaded.load(Ordering::Relaxed);
    if end != u64::MAX && offset >= end - start + 1 {
        return Ok(());
    }
    let position = start + offset;

    let temp = part_path(&runtime.destination);
    let mut file = OpenOptions::new().write(true).open(&temp).await?;
    file.seek(SeekFrom::Start(position)).await?;

    let mut request = engine
        .http
        .get(&runtime.final_url)
        .header(ACCEPT_ENCODING, "identity");
    if end != u64::MAX {
        request = request.header(RANGE, format!("bytes={position}-{end}"));
    } else if position > 0 {
        request = request.header(RANGE, format!("bytes={position}-"));
    }
    if let Some(etag) = runtime.etag.as_deref() {
        request = request.header(IF_RANGE, etag);
    }

    let response = request.send().await?;
    let status = response.status();
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        return Ok(());
    }
    if !status.is_success() {
        return Err(EngineError::Http {
            status: status.as_u16(),
            url: runtime.final_url.clone(),
        });
    }
    if status == StatusCode::OK && end != u64::MAX {
        // The server sent the whole body for a ranged request. Writing it here
        // would corrupt every other segment.
        return Err(EngineError::Server(
            "server ignored the range request".to_string(),
        ));
    }
    if status == StatusCode::PARTIAL_CONTENT {
        if let Some(range) = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range)
        {
            if range.start != position {
                return Err(EngineError::Server(format!(
                    "unexpected content-range start {}",
                    range.start
                )));
            }
        }
    }

    let mut remaining = if end == u64::MAX {
        u64::MAX
    } else {
        end - position + 1
    };
    let mut stream = response.bytes_stream();
    let mut stopped = false;
    let mut reached_eof = false;

    while remaining > 0 {
        let Some(chunk) = stream.next().await else {
            reached_eof = true;
            break;
        };
        let chunk = chunk?;
        if chunk.is_empty() {
            continue;
        }
        let take = chunk.len().min(remaining as usize);
        file.write_all(&chunk[..take]).await?;
        offset += take as u64;
        remaining -= take as u64;
        runtime.table.set_downloaded(index, offset);
        engine.limiter.acquire(take as u64).await;
        if runtime.is_stopped() {
            stopped = true;
            break;
        }
    }
    file.flush().await?;

    if stopped {
        return Ok(());
    }
    if end == u64::MAX {
        if reached_eof {
            runtime.table.mark_stream_finished();
        }
    } else if remaining > 0 {
        return Err(EngineError::Server(
            "connection closed before the segment completed".to_string(),
        ));
    }
    Ok(())
}

/// Sleep that wakes up early when the download is paused or canceled.
async fn sleep_interruptible(runtime: &Runtime, total: Duration) -> bool {
    let deadline = Instant::now() + total;
    loop {
        if runtime.is_stopped() {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        sleep((deadline - now).min(Duration::from_millis(100))).await;
    }
}
