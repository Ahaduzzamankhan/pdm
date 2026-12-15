//! Download manager: task registry, transfer workers and lifecycle control.
//!
//! State transitions are serialized through a per-download mutex and a
//! completion signal, so a pause that races with a natural completion can
//! never leave the record half-updated.
//!
//! Transfer shape is decided once, at start time:
//!
//! * A server that honours `Range` gets a segmented plan and several workers
//!   that claim segments dynamically.
//! * A server that does not honour `Range` gets exactly one open-ended segment
//!   and one worker, because a `200` body can only be written linearly.
//!
//! Response validation is strict: a `206` must start at the requested offset,
//! end where the plan says, and agree with the recorded total. A `200` for a
//! finite range is an error, never a write, because writing it would corrupt
//! every other segment.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use pdm_core::{ByteRange, CancelToken, Protocol, ResourceInfo};
use pdm_protocol::{AdapterRegistry, Auth, ProtocolAdapter, ProtocolError, TransferTarget};
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, IF_RANGE, RANGE, RETRY_AFTER};
use reqwest::StatusCode;
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::{info, warn};

use crate::client::{
    parse_content_range, parse_retry_after, parse_unsatisfied_total, HttpClient, HttpClientConfig,
};
use crate::error::{EngineError, Result};
use crate::resume::{file_name_of, part_path, verify_resume_with, ResumeRecord, ResumeVerdict};
use crate::segments::{plan_for, HedgeClaim, SegmentTable, StealClaim, MAX_CONNECTIONS};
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
    /// Additional mirror URLs serving the same file. Each is probed at
    /// start and kept only if size/etag match the primary; segment
    /// requests then rotate across all mirrors.
    pub urls: Vec<String>,
    /// Extra request headers (e.g. Cookie/Referer from a browser capture).
    /// Applied to probes and segment requests; `Cookie` is only sent to
    /// the primary URL, never to mirrors.
    pub headers: Vec<(String, String)>,
    /// Final path. The engine refuses to start if it already exists.
    pub destination: std::path::PathBuf,
    /// Requested connections; the engine clamps and lowers this as needed.
    pub connections: u32,
    /// Per-download speed limit in bytes/sec; `None` inherits only the
    /// global limiter.
    pub speed_limit: Option<u64>,
    pub max_retries: u32,
    /// Persisted progress from a previous run, if any.
    pub resume: Option<ResumeRecord>,
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub http: HttpClientConfig,
    pub default_connections: u32,
    /// Lower bound for adaptive scheduling; never below 1.
    pub min_connections: u32,
    /// Upper bound for a single download; clamped to [`MAX_CONNECTIONS`].
    pub max_connections: u32,
    /// Allow the worker count to follow measured throughput.
    pub adaptive_connections: bool,
    pub max_retries: u32,
    pub retry_base_delay: Duration,
    pub retry_max_delay: Duration,
    pub global_speed_limit: Option<u64>,
    pub progress_interval: Duration,
    pub checkpoint_interval: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            http: HttpClientConfig::default(),
            default_connections: 8,
            min_connections: 2,
            max_connections: MAX_CONNECTIONS,
            adaptive_connections: true,
            max_retries: 8,
            retry_base_delay: Duration::from_millis(400),
            retry_max_delay: Duration::from_secs(15),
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
            let elapsed = last
                .map(|at| now.duration_since(at).as_secs_f64())
                .unwrap_or(0.0);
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

/// One HTTP range transfer: a full segment (owner), the stolen tail of a
/// segment (stolen), or a hedged duplicate of an owner's whole range
/// (hedged; races the owner and writes identical bytes at identical
/// offsets). `start`/`end` are inclusive file offsets.
#[derive(Debug, Clone, Copy)]
struct SegmentRequest {
    index: usize,
    start: u64,
    end: u64,
    stolen: bool,
    hedged: bool,
}

/// RAII slot on one mirror; dropping it releases the in-flight count.
struct MirrorPermit<'a> {
    runtime: &'a Runtime,
    index: usize,
}

impl MirrorPermit<'_> {
    fn url(&self) -> String {
        if self.index == usize::MAX {
            self.runtime.final_url.clone()
        } else {
            self.runtime.mirrors[self.index].clone()
        }
    }
}

impl Drop for MirrorPermit<'_> {
    fn drop(&mut self) {
        if self.index != usize::MAX {
            self.runtime.mirrors_active[self.index].fetch_sub(1, Ordering::Relaxed);
        }
    }
}

struct Runtime {
    id: DownloadId,
    url: String,
    final_url: String,
    /// Final URLs of every verified mirror (primary first).
    mirrors: Vec<String>,
    headers: Vec<(String, String)>,
    /// In-flight requests per mirror, for least-loaded selection.
    mirrors_active: Vec<AtomicUsize>,
    file_name: String,
    destination: std::path::PathBuf,
    total: Option<u64>,
    /// Size learned from a response when the probe could not see it.
    discovered_total: AtomicU64,
    supports_ranges: bool,
    /// The protocol can continue an interrupted stream at an offset.
    resume: bool,
    etag: Option<String>,
    last_modified: Option<String>,
    requested_connections: u32,
    max_retries: u32,
    min_connections: u32,
    max_connections: u32,
    adaptive: bool,
    /// Lowered when the server answers 429/503; never rises again mid-transfer.
    server_limit: AtomicU32,
    table: Arc<SegmentTable>,
    status: Mutex<DownloadStatus>,
    error: Mutex<Option<String>>,
    speed: AtomicU64,
    /// Per-download limiter (rate 0 = unlimited); the global limiter still
    /// applies on top in `transfer_request`.
    limiter: Arc<SpeedLimiter>,
    pause: AtomicBool,
    cancel: AtomicBool,
    task: Mutex<Option<JoinHandle<()>>>,
    /// Set for non-HTTP transfers: the adapter streams the whole resource.
    adapter: Option<Arc<dyn ProtocolAdapter>>,
    target: Option<TransferTarget>,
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

    /// Pick the least-loaded mirror and take an in-flight slot on it.
    /// The permit releases the slot on drop, including error returns.
    fn acquire_mirror(&self) -> MirrorPermit<'_> {
        if self.mirrors.is_empty() {
            return MirrorPermit {
                runtime: self,
                index: usize::MAX,
            };
        }
        let mut best = 0usize;
        let mut best_active = usize::MAX;
        for (index, active) in self.mirrors_active.iter().enumerate() {
            let count = active.load(Ordering::Relaxed);
            if count < best_active {
                best_active = count;
                best = index;
            }
        }
        self.mirrors_active[best].fetch_add(1, Ordering::Relaxed);
        MirrorPermit {
            runtime: self,
            index: best,
        }
    }

    /// Record a size seen in a response. Zero never overwrites a known size.
    fn observe_total(&self, total: u64) {
        if total > 0 {
            self.discovered_total.store(total, Ordering::Relaxed);
        }
    }

    fn effective_total(&self) -> Option<u64> {
        self.total
            .or_else(|| match self.discovered_total.load(Ordering::Relaxed) {
                0 => None,
                value => Some(value),
            })
    }
}

type WorkerList = Vec<(Arc<AtomicBool>, JoinHandle<Result<()>>)>;

/// Buffered write size per connection. 1 MiB per connection meant 32 MiB of
/// write buffers for a 32-connection download; 128 KiB keeps the same few
/// large disk writes while cutting that to ~4 MiB and reusing OS cache.
const WRITE_BUFFER_BYTES: usize = 128 * 1024;

/// One download's live worker set. The controller spawns and retires workers;
/// each worker claims segments from the shared table and writes only to its
/// own claimed range.
struct WorkerPool {
    running: AtomicU32,
    next_id: AtomicU32,
    workers: Mutex<WorkerList>,
    failure: Mutex<Option<EngineError>>,
}

impl WorkerPool {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            running: AtomicU32::new(0),
            next_id: AtomicU32::new(0),
            workers: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
        })
    }

    fn running(&self) -> u32 {
        self.running.load(Ordering::SeqCst)
    }

    fn failure(&self) -> bool {
        self.failure.lock().expect("worker pool poisoned").is_some()
    }

    fn take_failure(&self) -> Option<EngineError> {
        self.failure.lock().expect("worker pool poisoned").take()
    }

    fn spawn(self: &Arc<Self>, engine: &Arc<Engine>, runtime: &Arc<Runtime>) {
        // Count the worker before spawning it: a worker that finishes
        // instantly must not decrement below zero (u32 wrap) before the
        // increment lands.
        self.running.fetch_add(1, Ordering::SeqCst);
        let id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let retire = Arc::new(AtomicBool::new(false));
        self.workers.lock().expect("worker pool poisoned").push((
            Arc::clone(&retire),
            tokio::spawn({
                let pool = Arc::clone(self);
                let engine = Arc::clone(engine);
                let runtime = Arc::clone(runtime);
                async move {
                    let result = engine.worker(&runtime, id, &retire).await;
                    pool.running.fetch_sub(1, Ordering::SeqCst);
                    if let Err(err) = &result {
                        let mut slot = pool.failure.lock().expect("worker pool poisoned");
                        if slot.is_none() {
                            *slot = Some(match err {
                                EngineError::Http { status, .. } => EngineError::Http {
                                    status: *status,
                                    url: runtime.url.clone(),
                                },
                                other => EngineError::Server(other.to_string()),
                            });
                        }
                        drop(slot);
                        pool.retire_all();
                    }
                    result
                }
            }),
        ));
    }

    /// Ask one worker to stop at the next chunk boundary. A retired worker
    /// releases its segment so another worker can continue it.
    fn retire_one(&self) {
        let mut list = self.workers.lock().expect("worker pool poisoned");
        // Finished workers keep their flag unset forever; pruning them keeps
        // retirement targeted at a live worker (and bounds the handle list).
        list.retain(|(_, handle)| !handle.is_finished());
        if let Some((flag, _)) = list.iter().find(|(flag, _)| !flag.load(Ordering::SeqCst)) {
            flag.store(true, Ordering::SeqCst);
        }
    }

    fn retire_all(&self) {
        let list = self.workers.lock().expect("worker pool poisoned");
        for (flag, _) in list.iter() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    async fn stop_all(&self) {
        let handles: Vec<JoinHandle<Result<()>>> = {
            let mut list = self.workers.lock().expect("worker pool poisoned");
            for (flag, _) in list.iter() {
                flag.store(true, Ordering::SeqCst);
            }
            list.drain(..).map(|(_, handle)| handle).collect()
        };
        for handle in handles {
            let _ = handle.await;
        }
    }
}

/// The engine facade. Cheap to clone via `Arc`; all mutable state is internal.
pub struct Engine {
    config: EngineConfig,
    http: HttpClient,
    /// Protocol adapters available to the facade. HTTP is registered today;
    /// FTP, SFTP and BitTorrent register here in later stages.
    adapters: AdapterRegistry,
    sink: Arc<dyn EventSink>,
    limiter: Arc<SpeedLimiter>,
    downloads: RwLock<HashMap<DownloadId, Arc<Runtime>>>,
}

impl Engine {
    pub fn new(config: EngineConfig, sink: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        let http = HttpClient::new(&config.http)?;
        let mut adapters = AdapterRegistry::new();
        let http_adapter = crate::HttpAdapter::new(&config.http.network_config())
            .map_err(|err| EngineError::Other(format!("HTTP adapter: {err}")))?;
        adapters.register(Arc::new(http_adapter));
        adapters.register(Arc::new(crate::FtpAdapter::new()));
        adapters.register(Arc::new(crate::FtpsAdapter::new()));
        adapters.register(Arc::new(crate::SftpAdapter::new()));
        adapters.register(Arc::new(crate::BitTorrentAdapter::new()));
        let limiter = Arc::new(SpeedLimiter::new(config.global_speed_limit));
        Ok(Arc::new(Self {
            config,
            http,
            adapters,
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

    pub async fn probe_with_headers(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<crate::RemoteProbe> {
        self.http.probe_with_headers(url, headers).await
    }

    /// Protocols that have a registered adapter in this build.
    pub fn supported_protocols(&self) -> Vec<Protocol> {
        self.adapters.protocols()
    }

    /// Resolve the adapter for a URL scheme. This does not imply any
    /// capability; call [`Engine::inspect_with_adapter`] for that.
    pub fn adapter_for_url(&self, url: &str) -> Result<Arc<dyn ProtocolAdapter>> {
        let parsed = url::Url::parse(url).map_err(|_| EngineError::Url(url.to_string()))?;
        self.adapters
            .for_url(&parsed)
            .ok_or_else(|| EngineError::UnsupportedScheme(parsed.scheme().to_string()))
    }

    /// Inspect a resource through the protocol adapter layer. The result is
    /// protocol-neutral and reports only observed capabilities.
    pub async fn inspect_with_adapter(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<ResourceInfo> {
        let parsed = url::Url::parse(url).map_err(|_| EngineError::Url(url.to_string()))?;
        let adapter = self
            .adapters
            .for_url(&parsed)
            .ok_or_else(|| EngineError::UnsupportedScheme(parsed.scheme().to_string()))?;
        let target = TransferTarget::new(parsed).with_headers(headers.to_vec());
        adapter
            .inspect(&target)
            .await
            .map_err(|err| EngineError::Other(format!("adapter error: {err}")))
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

        let parsed_url =
            url::Url::parse(&spec.url).map_err(|_| EngineError::Url(spec.url.clone()))?;
        if Protocol::of(&parsed_url) != Some(Protocol::Http) {
            return self.start_adapter(spec, parsed_url).await;
        }

        let probe = self
            .http
            .probe_with_headers(&spec.url, &spec.headers)
            .await?;
        // Verify mirrors against the primary before trusting them: same
        // size and (when both sides advertise one) same etag, ranges on.
        let mut mirrors = vec![probe.final_url.clone()];
        if probe.supports_ranges {
            for extra in &spec.urls {
                let extra = extra.trim();
                if extra.is_empty() || extra == spec.url {
                    continue;
                }
                let mirror_headers: Vec<(String, String)> = spec
                    .headers
                    .iter()
                    .filter(|(name, _)| !name.eq_ignore_ascii_case("cookie"))
                    .cloned()
                    .collect();
                match self.http.probe_with_headers(extra, &mirror_headers).await {
                    Ok(mirror)
                        if mirror.supports_ranges
                            && mirror.total_bytes == probe.total_bytes
                            && (probe.etag.is_none()
                                || mirror.etag.is_none()
                                || mirror.etag == probe.etag) =>
                    {
                        if !mirrors.contains(&mirror.final_url) {
                            mirrors.push(mirror.final_url);
                        }
                    }
                    Ok(_) => {
                        warn!(download = %spec.id, url = %extra, "mirror size/etag mismatch; ignoring");
                    }
                    Err(err) => {
                        warn!(download = %spec.id, url = %extra, error = %err, "mirror probe failed; ignoring");
                    }
                }
            }
        }
        let mut resume_segments = Vec::new();
        if let Some(record) = &spec.resume {
            match verify_resume_with(
                probe.total_bytes,
                probe.etag.as_deref(),
                probe.supports_ranges,
                record,
            ) {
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

        let connections = spec
            .connections
            .clamp(1, self.config.max_connections.min(MAX_CONNECTIONS));
        // An adaptive download starts at the requested count but must have
        // spare segments to hand to workers it adds later. Without that
        // headroom the pool can shrink but never grow, which is not adaptive.
        let plan_parts = if self.config.adaptive_connections {
            self.config.max_connections.clamp(1, MAX_CONNECTIONS)
        } else {
            connections
        };
        // A non-range server can only be read as one stream. Planning finite
        // ranges there would make every worker reject its own `200` response.
        let ranges = plan_for(probe.total_bytes, plan_parts, probe.supports_ranges);
        let table = if resume_segments.is_empty() {
            Arc::new(SegmentTable::new(&ranges, probe.total_bytes))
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
            mirrors_active: mirrors.iter().map(|_| AtomicUsize::new(0)).collect(),
            mirrors,
            headers: spec.headers.clone(),
            final_url: probe.final_url.clone(),
            file_name: file_name_of(&spec.destination),
            destination: spec.destination.clone(),
            total: probe.total_bytes,
            discovered_total: AtomicU64::new(0),
            supports_ranges: probe.supports_ranges,
            resume: true,
            etag: probe.etag.clone(),
            last_modified: probe.last_modified.clone(),
            requested_connections: connections,
            max_retries: spec.max_retries.max(1),
            min_connections: self.config.min_connections.clamp(1, connections.max(1)),
            max_connections: self.config.max_connections.clamp(1, MAX_CONNECTIONS),
            adaptive: self.config.adaptive_connections,
            server_limit: AtomicU32::new(self.config.max_connections.clamp(1, MAX_CONNECTIONS)),
            table,
            status: Mutex::new(DownloadStatus::Connecting),
            error: Mutex::new(None),
            speed: AtomicU64::new(0),
            limiter: Arc::new(SpeedLimiter::new(spec.speed_limit)),
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            task: Mutex::new(None),
            adapter: None,
            target: None,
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

    /// Start a non-HTTP download through its protocol adapter. The transfer
    /// is one stream; `transfer_stream` resumes it with byte offsets when the
    /// protocol proved random access.
    async fn start_adapter(
        self: &Arc<Self>,
        spec: DownloadSpec,
        parsed: url::Url,
    ) -> Result<DownloadSnapshot> {
        let adapter = self
            .adapters
            .for_url(&parsed)
            .ok_or_else(|| EngineError::UnsupportedScheme(parsed.scheme().to_string()))?;
        let target = adapter_target(&parsed, spec.headers.clone());
        let info = adapter.inspect(&target).await.map_err(map_protocol_error)?;
        let total = info.total_bytes;

        let mut resume_segments = Vec::new();
        if let Some(record) = &spec.resume {
            let downloaded: u64 = record.segments.iter().map(|slot| slot.downloaded).sum();
            let part_len = tokio::fs::metadata(part_path(&spec.destination))
                .await
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            if record.total_bytes == total && downloaded > 0 && part_len >= downloaded {
                resume_segments = record.segments.clone();
            }
        }
        let table = if resume_segments.is_empty() {
            Arc::new(SegmentTable::new(&plan_for(total, 1, false), total))
        } else {
            Arc::new(SegmentTable::from_states(&resume_segments, total))
        };

        // A torrent can lose every peer (mobile handover, Wi-Fi cut, sleeping
        // laptop) and find them again a minute later. Give it many more
        // reconnect attempts than a plain HTTP transfer needs.
        let max_retries = match adapter.protocol() {
            Protocol::BitTorrent => spec.max_retries.max(20),
            _ => spec.max_retries.max(1),
        };

        let (finished_tx, finished_rx) = watch::channel(false);
        let runtime = Arc::new(Runtime {
            id: spec.id.clone(),
            url: spec.url.clone(),
            mirrors: Vec::new(),
            mirrors_active: Vec::new(),
            headers: spec.headers.clone(),
            final_url: info.final_url.clone(),
            file_name: file_name_of(&spec.destination),
            destination: spec.destination.clone(),
            total,
            discovered_total: AtomicU64::new(0),
            supports_ranges: info.capabilities.ranges,
            resume: info.capabilities.resume,
            etag: info.etag.clone(),
            last_modified: info.last_modified.clone(),
            requested_connections: 1,
            max_retries,
            min_connections: 1,
            max_connections: 1,
            adaptive: false,
            server_limit: AtomicU32::new(1),
            table,
            status: Mutex::new(DownloadStatus::Connecting),
            error: Mutex::new(None),
            speed: AtomicU64::new(0),
            limiter: Arc::new(SpeedLimiter::new(spec.speed_limit)),
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            task: Mutex::new(None),
            adapter: Some(adapter),
            target: Some(target),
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
        // Signal first, judge second: setting the flag before the status
        // check closes the race where the status flips between the check
        // and the signal, which could leave a worker running unstoppably
        // after its registry entry was dropped.
        runtime.cancel.store(true, Ordering::SeqCst);
        let current = runtime.status();
        if !current.is_active() {
            return Ok(Self::snapshot_of(&runtime));
        }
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

    /// Total live connections across every tracked download.
    pub fn active_connections(&self) -> u32 {
        self.downloads
            .read()
            .expect("engine registry poisoned")
            .values()
            .map(|runtime| Self::active_connections_of(runtime))
            .sum()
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

    fn active_connections_of(runtime: &Runtime) -> u32 {
        if runtime.adapter.is_some() {
            u32::from(runtime.status() == DownloadStatus::Downloading)
        } else {
            runtime.table.active_workers()
        }
    }

    fn snapshot_of(runtime: &Runtime) -> DownloadSnapshot {
        let downloaded = runtime.table.downloaded();
        let status = runtime.status();
        let speed = runtime.speed.load(Ordering::Relaxed);
        let total = runtime.effective_total();
        let eta_secs = match (total, speed) {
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
            total_bytes: total,
            downloaded_bytes: downloaded,
            speed,
            eta_secs,
            connections: runtime.requested_connections,
            active_connections: if status == DownloadStatus::Downloading {
                Self::active_connections_of(runtime)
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

        // Not truncated: an existing part file holds the bytes recorded in the
        // segment table, and its length is fixed by set_len below.
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&temp)
            .await?;
        if let Some(total) = runtime.effective_total() {
            if file.metadata().await?.len() != total {
                file.set_len(total).await?;
            }
        }
        drop(file);

        runtime.set_status(DownloadStatus::Downloading, None);
        self.emit(runtime, EnginePhase::StateChanged, true);

        let finished = Arc::new(AtomicBool::new(false));
        let reporter = self.spawn_reporter(runtime, Arc::clone(&finished));

        let result = if runtime.adapter.is_some() {
            self.transfer_stream(runtime).await
        } else {
            self.run_workers(runtime).await
        };

        finished.store(true, Ordering::SeqCst);
        let _ = reporter.await;
        result?;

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

    /// Run the worker pool for one download and adapt its size to measured
    /// throughput. A single-range transfer never grows past one worker.
    async fn run_workers(self: &Arc<Self>, runtime: &Arc<Runtime>) -> Result<()> {
        let segments = runtime.table.len();
        if segments == 0 {
            return Ok(());
        }
        let single = !runtime.supports_ranges || segments == 1 && runtime.total.is_none();
        let max_workers = if single {
            1
        } else {
            runtime.max_connections.min(segments as u32).max(1)
        };
        let min_workers = if single {
            1
        } else {
            runtime.min_connections.min(max_workers).max(1)
        };
        let initial = if single {
            1
        } else {
            runtime
                .requested_connections
                .clamp(min_workers, max_workers)
        };

        let pool = WorkerPool::new();
        for _ in 0..initial {
            pool.spawn(self, runtime);
        }

        let mut last_bytes = runtime.table.downloaded();
        let mut last_sample = Instant::now();
        // Hill climbing state. `best_rate` is the settled throughput at
        // `best_count`; every decision compares against that point, never
        // against the previous one-second window. Comparing window to window
        // makes one retirement cause the next and the pool collapse.
        let mut best_rate = 0.0f64;
        let mut best_count = initial;
        let mut cooldown = 0u32;
        // A count that already lost against the best rate. Growth never
        // probes above it again.
        let mut ceiling = u32::MAX;
        // TCP slow start makes the first seconds look slow. Do not judge a
        // worker count until the ramp-up has settled, otherwise the pool
        // retires connections it just opened and the download crawls.
        let mut grace = 3u32;

        loop {
            if runtime.is_stopped() || pool.failure() || !runtime.table.has_pending() {
                break;
            }
            sleep(Duration::from_secs(1)).await;
            if runtime.is_stopped() || pool.failure() {
                break;
            }

            let now = Instant::now();
            let bytes = runtime.table.downloaded();
            let elapsed = now.duration_since(last_sample).as_secs_f64().max(0.2);
            let rate = bytes.saturating_sub(last_bytes) as f64 / elapsed;

            // Every worker exited while work remains: keep one alive so the
            // transfer cannot stall with an unfinished file.
            if pool.running() == 0 && runtime.table.has_pending() {
                pool.spawn(self, runtime);
                best_rate = rate.max(best_rate);
                best_count = pool.running();
                last_bytes = bytes;
                last_sample = now;
                continue;
            }

            if runtime.adaptive && !single && rate > 0.0 {
                let cap = max_workers.min(runtime.server_limit.load(Ordering::Relaxed).max(1));
                let running = pool.running();
                grace = grace.saturating_sub(1);
                if cooldown > 0 {
                    // Let a new or retired worker settle before judging it.
                    cooldown -= 1;
                } else if best_rate == 0.0 {
                    best_rate = rate;
                    best_count = running;
                    // First measurement done: burst straight to the cap so
                    // the download reaches full speed within about a second
                    // instead of probing upward one worker at a time. The
                    // retirement path below still backs off if too many
                    // workers make throughput worse.
                    if running < cap && runtime.table.unclaimed() > 0 {
                        // Spawn a fixed deficit computed up front: rechecking
                        // the live counter here could churn spawns while
                        // workers that find no claimable segment exit at once.
                        let deficit = cap - running;
                        for _ in 0..deficit {
                            pool.spawn(self, runtime);
                        }
                        cooldown = 1;
                    }
                } else if rate > best_rate * 1.05 {
                    // The last change paid for itself: keep the new point and
                    // try one more if the plan has spare work and the server
                    // has not asked us to slow down.
                    best_rate = rate;
                    best_count = running;
                    let has_room =
                        running < cap && running < ceiling && runtime.table.unclaimed() > 0;
                    if has_room {
                        // Grow in bursts: +1 per window took over a minute to
                        // reach full speed from a low starting count.
                        let room = cap.min(ceiling).saturating_sub(running).min(4);
                        for _ in 0..room {
                            pool.spawn(self, runtime);
                        }
                        cooldown = 1;
                    }
                } else if grace == 0 && rate < best_rate * 0.90 {
                    // Slower than the best known point. If we grew past it,
                    // give the extra worker back once and stop probing that
                    // high. Never walk down one worker per window, and never
                    // below the count the user asked for.
                    if running > best_count && running > initial.max(min_workers) {
                        pool.retire_one();
                        ceiling = running - 1;
                        cooldown = 2;
                    } else if running < best_count && runtime.table.unclaimed() > 0 {
                        pool.spawn(self, runtime);
                        cooldown = 2;
                    }
                }
            }

            last_bytes = bytes;
            last_sample = now;
        }

        pool.stop_all().await;
        if let Some(err) = pool.take_failure() {
            return Err(err);
        }
        if runtime.is_stopped() {
            return Ok(());
        }
        if !runtime.table.has_pending() {
            return Ok(());
        }
        Err(EngineError::Server(
            "transfer stopped before the file was complete".into(),
        ))
    }

    /// Single-stream transfer through a protocol adapter. Each attempt resumes
    /// at the current offset when the protocol proved random access; a stream
    /// without that proof restarts from zero instead of appending blindly.
    async fn transfer_stream(self: &Arc<Self>, runtime: &Arc<Runtime>) -> Result<()> {
        let adapter = runtime
            .adapter
            .clone()
            .ok_or_else(|| EngineError::Other("no adapter for transfer".to_string()))?;
        let target = runtime
            .target
            .clone()
            .ok_or_else(|| EngineError::Other("no transfer target".to_string()))?;
        let total = runtime.effective_total();
        let temp = part_path(&runtime.destination);
        let mut file = OpenOptions::new().write(true).open(&temp).await?;
        let mut offset = runtime.table.downloaded();
        if total.is_some_and(|total| offset > total) {
            offset = 0;
        }
        file.seek(SeekFrom::Start(offset)).await?;
        runtime.table.set_downloaded(0, offset);
        let mut writer = tokio::io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);
        let mut attempt = 0u32;
        // A BitTorrent stream waits for peers, not for a socket read. A 30 s
        // idle cut would kill a healthy torrent during peer discovery, so the
        // watchdog is protocol-aware.
        let idle_timeout = match runtime.adapter.as_ref().map(|adapter| adapter.protocol()) {
            Some(Protocol::BitTorrent) => Duration::from_secs(180),
            _ => Duration::from_secs(60),
        };

        loop {
            if runtime.is_stopped() {
                writer.flush().await?;
                return Ok(());
            }
            let resumable = runtime.resume && total.is_some() && offset > 0;
            if offset > 0 && !resumable {
                offset = 0;
                runtime.table.set_downloaded(0, 0);
                writer.flush().await?;
                writer.seek(SeekFrom::Start(0)).await?;
            }
            let range = if resumable {
                if runtime.supports_ranges {
                    total.and_then(|total| ByteRange::new(offset, total.saturating_sub(1)))
                } else {
                    // FTP-style resume: start at an offset and read to the end.
                    ByteRange::new(offset, u64::MAX)
                }
            } else {
                None
            };
            let cancel = CancelToken::new();
            let mut stream = match adapter.open(&target, range, cancel).await {
                Ok(stream) => stream,
                Err(err) => {
                    if !runtime.supports_ranges
                        && offset > 0
                        && matches!(err, ProtocolError::RangeUnsupported)
                    {
                        // The server refused REST after all: restart cleanly.
                        offset = 0;
                        runtime.table.set_downloaded(0, 0);
                        writer.flush().await?;
                        writer.seek(SeekFrom::Start(0)).await?;
                        continue;
                    }
                    if !self
                        .retry_stream(runtime, &mut attempt, map_protocol_error(err))
                        .await?
                    {
                        writer.flush().await?;
                        return Ok(());
                    }
                    continue;
                }
            };

            let mut broken: Option<EngineError> = None;
            loop {
                if runtime.is_stopped() {
                    writer.flush().await?;
                    return Ok(());
                }
                let chunk = match tokio::time::timeout(idle_timeout, stream.next()).await {
                    Ok(Some(Ok(chunk))) => chunk,
                    Ok(Some(Err(err))) => {
                        broken = Some(map_protocol_error(err));
                        break;
                    }
                    Ok(None) => break,
                    Err(_) => {
                        broken = Some(EngineError::Stalled(format!(
                            "adapter stream made no progress for {}s",
                            idle_timeout.as_secs()
                        )));
                        break;
                    }
                };
                if chunk.is_empty() {
                    continue;
                }
                let take = match total {
                    Some(total) => (chunk.len() as u64).min(total.saturating_sub(offset)) as usize,
                    None => chunk.len(),
                };
                if take == 0 {
                    break;
                }
                writer.write_all(&chunk[..take]).await?;
                offset += take as u64;
                runtime.table.set_downloaded(0, offset);
                self.limiter.acquire(take as u64).await;
                runtime.limiter.acquire(take as u64).await;
            }
            writer.flush().await?;

            if let Some(err) = broken {
                if !self.retry_stream(runtime, &mut attempt, err).await? {
                    return Ok(());
                }
                continue;
            }
            let complete = match total {
                Some(total) => offset >= total,
                // Without a known length the end of the stream is the only
                // proof of completeness.
                None => true,
            };
            if complete {
                runtime.table.mark_stream_finished();
                return Ok(());
            }
            let err = EngineError::Stalled(format!(
                "stream ended at {offset} of {} bytes",
                total
                    .map(|total| total.to_string())
                    .unwrap_or_else(|| "an unknown total".to_string())
            ));
            if !self.retry_stream(runtime, &mut attempt, err).await? {
                return Ok(());
            }
        }
    }

    /// Decide whether a failed adapter attempt may run again.
    async fn retry_stream(
        &self,
        runtime: &Runtime,
        attempt: &mut u32,
        error: EngineError,
    ) -> Result<bool> {
        if runtime.is_stopped() {
            return Ok(false);
        }
        if !error.is_retryable() {
            return Err(error);
        }
        *attempt += 1;
        if *attempt > runtime.max_retries {
            return Err(error);
        }
        warn!(
            download = %runtime.id,
            attempt = *attempt,
            error = %error,
            "adapter stream failed; retrying"
        );
        let delay = self.retry_delay(*attempt);
        sleep(delay).await;
        Ok(true)
    }

    async fn finalize(&self, runtime: &Arc<Runtime>, temp: &Path) -> Result<()> {
        let downloaded = runtime.table.downloaded();
        match runtime.effective_total() {
            Some(total) => {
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
            None => {
                // No size was ever advertised: the only proof of completeness
                // is that the stream ended and the file matches the byte count.
                let metadata = tokio::fs::metadata(temp).await?;
                if metadata.len() != downloaded {
                    return Err(EngineError::Incomplete {
                        downloaded,
                        total: metadata.len(),
                    });
                }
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
            let mut last_emit_bytes = runtime.table.downloaded();
            let mut last_emit_speed = u64::MAX;
            let mut last_checkpoint = Instant::now();
            // Speed is sampled over one-second windows: a 250 ms window is too
            // short and reports bursts as real throughput.
            let mut speed_window_start = Instant::now();
            let mut speed_window_bytes = runtime.table.downloaded();
            let mut first_byte_at: Option<Instant> = None;
            let mut speed = 0u64;
            loop {
                sleep(interval).await;
                let done = finished.load(Ordering::SeqCst);
                let now = Instant::now();
                let bytes = runtime.table.downloaded();
                // Start the first speed window when data actually flows, so
                // connection setup time does not dilute the first reading.
                if first_byte_at.is_none() && bytes > speed_window_bytes {
                    first_byte_at = Some(now);
                    speed_window_start = now;
                    speed_window_bytes = bytes;
                }
                let window = now.duration_since(speed_window_start);
                if window >= Duration::from_secs(1) {
                    let instant = bytes.saturating_sub(speed_window_bytes) as f64
                        / window.as_secs_f64().max(0.001);
                    // Report the measured one-second rate directly; smoothing
                    // made the meter lag behind the real transfer rate.
                    speed = instant as u64;
                    runtime.set_speed(speed);
                    speed_window_start = now;
                    speed_window_bytes = bytes;
                }

                let checkpoint = now.duration_since(last_checkpoint) >= checkpoint_interval;
                if checkpoint {
                    last_checkpoint = now;
                }
                // Skip redundant IPC: nothing moved and no save point is due.
                let changed = bytes != last_emit_bytes || speed != last_emit_speed;
                if checkpoint || changed || done {
                    last_emit_bytes = bytes;
                    last_emit_speed = speed;
                    engine.emit(&runtime, EnginePhase::Progress, checkpoint);
                }

                if done {
                    break;
                }
            }
            runtime.set_speed(0);
        })
    }

    /// One worker: claim a segment, finish it, claim the next one.
    async fn worker(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        worker: u32,
        retire: &AtomicBool,
    ) -> Result<()> {
        loop {
            if runtime.is_stopped() || retire.load(Ordering::SeqCst) {
                return Ok(());
            }
            if let Some(index) = runtime.table.claim_next(worker) {
                let result = self.transfer_segment(runtime, index, retire).await;
                runtime.table.release(index);
                result?;
            } else if runtime.supports_ranges {
                // No unclaimed work left: steal the tail of the slowest
                // owned segment instead of idling until it crawls home.
                if let Some(claim) = runtime.table.try_steal() {
                    let result = self.transfer_stolen(runtime, claim, retire).await;
                    // Only abandon when the stolen tail itself is incomplete
                    // (stealer retired/stopped mid-tail). A completed tail must
                    // stay claimed until the owner finishes its half — resetting
                    // then would churn steal/abandon cycles forever.
                    let tail_len = claim.end - claim.start + 1;
                    if result.is_ok() && runtime.table.stolen_downloaded(claim.index) < tail_len {
                        runtime.table.abandon_steal(claim.index);
                    }
                    result?;
                } else if let Some(claim) = runtime.table.try_hedge() {
                    // Hedged duplicate: race a second request against the
                    // slowest in-flight segment's remaining range instead
                    // of idling. Both writers fetch identical bytes at
                    // identical offsets and progress merges monotonically,
                    // so whichever finishes first completes the slot and
                    // the other stops. A hedge failure is never fatal —
                    // the owner is unaffected — and each slot is hedged
                    // at most once, so this cannot loop.
                    if let Err(err) = self.transfer_hedged(runtime, claim, retire).await {
                        warn!(
                            download = %runtime.id,
                            segment = claim.index,
                            error = %err,
                            "hedged request failed; segment owner continues"
                        );
                    }
                } else {
                    return Ok(());
                }
            } else {
                return Ok(());
            }
        }
    }

    async fn transfer_segment(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        index: usize,
        retire: &AtomicBool,
    ) -> Result<()> {
        let slot = runtime.table.slot(index);
        self.transfer_request(
            runtime,
            SegmentRequest {
                index,
                start: slot.start,
                end: slot.end,
                stolen: false,
                hedged: false,
            },
            retire,
        )
        .await
    }

    async fn transfer_stolen(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        claim: StealClaim,
        retire: &AtomicBool,
    ) -> Result<()> {
        self.transfer_request(
            runtime,
            SegmentRequest {
                index: claim.index,
                start: claim.start,
                end: claim.end,
                stolen: true,
                hedged: false,
            },
            retire,
        )
        .await
    }

    async fn transfer_hedged(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        claim: HedgeClaim,
        retire: &AtomicBool,
    ) -> Result<()> {
        self.transfer_request(
            runtime,
            SegmentRequest {
                index: claim.index,
                start: claim.start,
                end: claim.end,
                stolen: false,
                hedged: true,
            },
            retire,
        )
        .await
    }

    async fn transfer_request(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        request: SegmentRequest,
        retire: &AtomicBool,
    ) -> Result<()> {
        let mut attempt = 0u32;
        loop {
            if runtime.is_stopped() || retire.load(Ordering::SeqCst) {
                return Ok(());
            }
            let before = if request.stolen {
                runtime.table.stolen_downloaded(request.index)
            } else {
                runtime
                    .table
                    .slot(request.index)
                    .downloaded
                    .load(Ordering::Relaxed)
            };
            let outcome = self.download_range(runtime, &request, retire).await;
            let after = if request.stolen {
                runtime.table.stolen_downloaded(request.index)
            } else {
                runtime
                    .table
                    .slot(request.index)
                    .downloaded
                    .load(Ordering::Relaxed)
            };
            match outcome {
                Ok(()) => return Ok(()),
                Err(err) => {
                    // Bytes arrived before the drop, so the endpoint is alive:
                    // this is a fresh transient cut, not a dead server. Reset
                    // the budget, or a flaky link fails a long download after
                    // a handful of unrelated hiccups.
                    if after > before {
                        attempt = 0;
                    }
                    if !err.is_retryable() {
                        return Err(err);
                    }
                    attempt += 1;
                    if attempt > runtime.max_retries {
                        return Err(err);
                    }
                    let mut delay = self.retry_delay(attempt);
                    if let EngineError::RateLimited {
                        retry_after: Some(seconds),
                        ..
                    } = &err
                    {
                        delay = Duration::from_secs(*seconds).min(Duration::from_secs(120));
                    }
                    if matches!(err, EngineError::RateLimited { .. }) {
                        // The server says we are too eager: lower the ceiling.
                        let mut limit = runtime.server_limit.load(Ordering::SeqCst);
                        while limit > 1 {
                            match runtime.server_limit.compare_exchange(
                                limit,
                                limit - 1,
                                Ordering::SeqCst,
                                Ordering::SeqCst,
                            ) {
                                Ok(_) => break,
                                Err(actual) => limit = actual,
                            }
                        }
                    }
                    warn!(
                        download = %runtime.id,
                        segment = request.index,
                        attempt,
                        error = %err,
                        "segment failed; retrying"
                    );
                    if !sleep_interruptible(runtime, retire, delay).await {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Exponential backoff with jitter, so many segments failing together do
    /// not retry in lockstep.
    fn retry_delay(&self, attempt: u32) -> Duration {
        let base = self.config.retry_base_delay.as_millis().max(1) as u64;
        let cap = self.config.retry_max_delay.as_millis().max(1) as u64;
        let factor = 1u64 << attempt.saturating_sub(1).min(6);
        let raw = base.saturating_mul(factor).min(cap);
        let spread = (raw / 4).max(1);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.subsec_nanos() as u64)
            .unwrap_or(0);
        let offset = seed.wrapping_add(attempt as u64 * 2_654_435_761) % (spread * 2);
        Duration::from_millis(raw.saturating_sub(spread).saturating_add(offset))
    }

    /// One HTTP request covering the remaining bytes of a range: a full
    /// segment for its owner, or the stolen tail for a stealing worker.
    async fn download_range(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        seg: &SegmentRequest,
        retire: &AtomicBool,
    ) -> Result<()> {
        let index = seg.index;
        let start = seg.start;
        let end = seg.end;
        let length = if end == u64::MAX {
            None
        } else {
            Some(end - start + 1)
        };
        let mut offset = if seg.stolen {
            runtime.table.stolen_downloaded(index)
        } else {
            runtime.table.slot(index).downloaded.load(Ordering::Relaxed)
        };
        if let Some(length) = length {
            if offset >= length {
                return Ok(());
            }
        }
        let position = start + offset;

        let temp = part_path(&runtime.destination);
        let mut file = OpenOptions::new().write(true).open(&temp).await?;
        file.seek(SeekFrom::Start(position)).await?;
        // One buffered writer per request turns thousands of small blocking
        // writes into a few large ones. Every seek happens before this point.
        let mut file = tokio::io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);

        // Finite ranges are only requested when the server proved support.
        let ranged = runtime.supports_ranges && length.is_some();
        let mirror = runtime.acquire_mirror();
        let request_url = mirror.url();
        let mut request = self
            .http
            .get(&request_url)
            .header(ACCEPT_ENCODING, "identity");
        for (name, value) in &runtime.headers {
            if name.eq_ignore_ascii_case("cookie") && mirror.index != 0 {
                continue;
            }
            request = request.header(name.as_str(), value.as_str());
        }
        if ranged {
            request = request.header(RANGE, format!("bytes={position}-{end}"));
        } else if position > 0 {
            // Best effort on a single stream; a `200` means "start again".
            request = request.header(RANGE, format!("bytes={position}-"));
        }
        // If-Range makes a `206` trustworthy: a changed validator turns it into
        // a full `200`, which the code below restarts instead of splicing.
        if let Some(validator) = runtime.etag.as_deref().or(runtime.last_modified.as_deref()) {
            request = request.header(IF_RANGE, validator);
        }

        // The watchdog covers header wait too: a server that accepts the
        // connection but never answers is stalled before the first chunk.
        let response = match tokio::time::timeout(Duration::from_secs(10), request.send()).await {
            Ok(response) => response?,
            Err(_) => {
                return Err(EngineError::Stalled(
                    "timed out waiting for response headers".to_string(),
                ));
            }
        };
        let status = response.status();

        match status {
            StatusCode::PARTIAL_CONTENT => {
                let range = response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(parse_content_range)
                    .ok_or_else(|| {
                        EngineError::Server("206 response without a valid Content-Range".into())
                    })?;
                if range.start != position {
                    return Err(EngineError::Server(format!(
                        "content-range starts at {} instead of {}",
                        range.start, position
                    )));
                }
                if let Some(length) = length {
                    let expected_end = start + length - 1;
                    if range.end != expected_end {
                        return Err(EngineError::Server(format!(
                            "content-range ends at {} instead of {}",
                            range.end, expected_end
                        )));
                    }
                }
                if let (Some(remote), Some(expected)) = (range.total, runtime.total) {
                    if remote != expected {
                        return Err(EngineError::Server(
                            "remote size changed during the transfer".into(),
                        ));
                    }
                }
                if let Some(total) = range.total {
                    runtime.observe_total(total);
                }
            }
            StatusCode::OK => {
                if ranged {
                    // Writing a full body into a finite range would corrupt
                    // every other segment. Fail loudly instead.
                    return Err(EngineError::Server(
                        "server ignored the byte range request".into(),
                    ));
                }
                if position > 0 {
                    // The server sent the whole body for a resume attempt.
                    // Restart the stream from zero; never append at an offset.
                    file.flush().await?;
                    file.get_mut().seek(SeekFrom::Start(0)).await?;
                    offset = 0;
                    if seg.stolen {
                        runtime.table.set_stolen_downloaded(index, 0);
                    } else if seg.hedged {
                        // Never regress the owner's accounted progress.
                        runtime.table.advance_downloaded(index, 0);
                    } else {
                        runtime.table.set_downloaded(index, 0);
                    }
                    info!(download = %runtime.id, "server sent a full body; restarting stream");
                }
                if let Some(total) = response.content_length() {
                    runtime.observe_total(total);
                }
            }
            StatusCode::RANGE_NOT_SATISFIABLE => {
                let total = response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(parse_unsatisfied_total);
                if let Some(total) = total {
                    runtime.observe_total(total);
                    if let Some(expected) = runtime.total {
                        if total != expected {
                            return Err(EngineError::Server(format!(
                                "server reports a {total} byte file, expected {expected}"
                            )));
                        }
                    }
                }
                // The remaining bytes do not exist: the segment is complete
                // only if we already hold every byte, which is checked above.
                return Err(EngineError::Server(
                    "server rejected the byte range; the file may have changed".into(),
                ));
            }
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                let retry_after = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(parse_retry_after);
                return Err(EngineError::RateLimited {
                    status: status.as_u16(),
                    retry_after,
                });
            }
            _ if !status.is_success() => {
                return Err(EngineError::Http {
                    status: status.as_u16(),
                    url: request_url.clone(),
                });
            }
            _ => {}
        }

        let mut remaining = match length {
            Some(length) => length - offset,
            None => u64::MAX,
        };
        let mut stream = response.bytes_stream();
        let mut stopped = false;
        let mut reached_eof = false;

        // Watchdog: a connection that produces no chunk for this long is
        // stalled; dropping it lets the retry loop resume the remainder
        // (possibly from a different mirror) instead of crawling.
        // One reusable timer is reset per chunk instead of allocating a new
        // timeout future for every network chunk (which happens thousands of
        // times per second at high throughput).
        const CHUNK_STALL_TIMEOUT: Duration = Duration::from_secs(10);
        let mut stall_timer = Box::pin(tokio::time::sleep(CHUNK_STALL_TIMEOUT));
        let mut limited = false;

        while remaining > 0 {
            // Owners stop at a steal seam: `slot_limit` shrinks when a
            // stealer took the tail, and the owner must not write past it.
            let effective_remaining = if seg.stolen || length.is_none() {
                remaining
            } else {
                runtime.table.slot_limit(index).saturating_sub(offset)
            };
            if effective_remaining == 0 {
                limited = true;
                break;
            }
            stall_timer
                .as_mut()
                .reset(tokio::time::Instant::now() + CHUNK_STALL_TIMEOUT);
            let chunk = {
                let next = stream.next();
                tokio::pin!(next);
                tokio::select! {
                    biased;
                    result = &mut next => match result {
                        Some(Ok(chunk)) => chunk,
                        Some(Err(err)) => return Err(err.into()),
                        None => {
                            reached_eof = true;
                            break;
                        }
                    },
                    _ = stall_timer.as_mut() => {
                        return Err(EngineError::Stalled(format!(
                            "segment {index} made no progress for {}s",
                            CHUNK_STALL_TIMEOUT.as_secs()
                        )));
                    }
                }
            };
            if chunk.is_empty() {
                continue;
            }
            let take = (chunk.len() as u64).min(remaining).min(effective_remaining) as usize;
            file.write_all(&chunk[..take]).await?;
            offset += take as u64;
            remaining -= take as u64;
            if seg.stolen {
                runtime.table.set_stolen_downloaded(index, offset);
            } else if seg.hedged {
                // Racing the owner: merge progress monotonically so the
                // slower writer can never move the slot backwards.
                runtime.table.advance_downloaded(index, offset);
            } else {
                runtime.table.set_downloaded(index, offset);
            }
            self.limiter.acquire(take as u64).await;
            runtime.limiter.acquire(take as u64).await;
            if runtime.is_stopped() || retire.load(Ordering::SeqCst) {
                stopped = true;
                break;
            }
        }
        file.flush().await?;

        if stopped || limited {
            return Ok(());
        }
        if length.is_none() {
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
}

/// Build the adapter target, taking credentials from the URL when present.
fn adapter_target(url: &url::Url, headers: Vec<(String, String)>) -> TransferTarget {
    let target = TransferTarget::new(url.clone()).with_headers(headers);
    let username = percent_encoding::percent_decode_str(url.username())
        .decode_utf8_lossy()
        .to_string();
    if username.is_empty() {
        return target;
    }
    let password = percent_encoding::percent_decode_str(url.password().unwrap_or(""))
        .decode_utf8_lossy()
        .to_string();
    target.with_auth(Auth::Basic { username, password })
}

fn map_protocol_error(error: ProtocolError) -> EngineError {
    match error {
        ProtocolError::Canceled => EngineError::Canceled,
        ProtocolError::RateLimited { retry_after } => EngineError::RateLimited {
            status: 429,
            retry_after: retry_after.map(|delay| delay.as_secs()),
        },
        ProtocolError::Network(message) => EngineError::Stalled(message),
        ProtocolError::Timeout => EngineError::Stalled("request timed out".to_string()),
        ProtocolError::Authentication(message) => {
            EngineError::Other(format!("authentication failed: {message}"))
        }
        ProtocolError::Authorization => EngineError::Other("access denied".to_string()),
        ProtocolError::NotFound => EngineError::Other("resource not found".to_string()),
        other => EngineError::Other(other.to_string()),
    }
}

/// Sleep that wakes up early when the download is paused, canceled, or when
/// this worker is retired by the adaptive controller.
async fn sleep_interruptible(runtime: &Runtime, retire: &AtomicBool, total: Duration) -> bool {
    let deadline = Instant::now() + total;
    loop {
        if runtime.is_stopped() || retire.load(Ordering::SeqCst) {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        sleep((deadline - now).min(Duration::from_millis(100))).await;
    }
}
