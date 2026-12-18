//! Service bridge: view sends Commands over mpsc to Tokio-owned
//! AppSession; UiEvents return on second channel, drained on timer.

pub mod browsers;
pub mod logging;
pub mod native_host;
pub mod paths;
pub mod queue_service;
pub mod reliability;
pub mod session;
pub mod system;
pub mod tray;
pub mod ytdlp;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex as StdMutex};

use download_engine::EngineEvent;
use tracing::warn;

use crate::database::{self, downloads as repo};
use crate::error::AppError;
use crate::models::{
    AppInfo, AppSettings, CategoryDto, DownloadDto, HistoryDto, ProbeDto, QueueInfo,
};
use crate::update::checker::{CheckOutcome, Checker};
use crate::update::manifest::ReleaseManifest;
use crate::update::{StagedUpdate, UpdateInfo, downloader, installer, verifier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    AddDirectory,
    SettingsDirectory,
    BatchDirectory,
}

#[derive(Debug, Clone)]
pub struct AddRequest {
    pub url: String,
    pub file_name: Option<String>,
    pub directory: Option<String>,
    pub category_id: Option<i64>,
    pub connections: Option<u32>,
    pub scheduled_at: Option<String>,
    pub start_immediately: Option<bool>,
    pub mirrors: Option<Vec<String>>,
    pub headers: Option<Vec<(String, String)>>,
    pub speed_limit: Option<u64>,
    /// Profile name picked in the add dialog; `None` = match by host.
    pub profile: Option<String>,
}

pub enum Command {
    Load,
    Probe(String, u64),
    Add(AddRequest),
    Start(Vec<String>),
    Pause(Vec<String>),
    Cancel(Vec<String>),
    PauseAll,
    ResumeAll,
    ShowStatus,
    Exit,
    Remove {
        ids: Vec<String>,
        delete_files: bool,
    },
    SaveSettings(Box<AppSettings>),
    SaveOverlayPosition {
        x: i64,
        y: i64,
    },
    LoadHistory,
    PickDirectory {
        target: PickTarget,
        default: Option<String>,
    },
    PickTorrentFile,
    PickBatchFile,
    AddBatch {
        urls: Vec<String>,
        directory: Option<String>,
    },
    OpenFile(String),
    Reveal(String),
    RevealDirectory(String),
    CheckUpdate,
    DownloadUpdate,
    InstallNativeHost,
    CancelUpdate,
    InstallUpdate,
    ProbeVideo(String, u64),
    DownloadVideo {
        url: String,
        format: String,
        title: String,
    },
    ExportBackup,
    ImportBackup,
    MoveToTop(Vec<String>),
}

/// Updater state machine reported to the view.
#[derive(Debug, Clone)]
pub enum UpdateUiEvent {
    Checking,
    UpToDate {
        latest: String,
    },
    Available {
        version: String,
        notes: String,
        asset_name: String,
        size: u64,
    },
    Progress {
        downloaded: u64,
        total: u64,
    },
    Verifying,
    ReadyToInstall {
        version: String,
        asset_name: String,
    },
    DownloadCancelled,
    RestartRequired,
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone)]
struct PendingUpdate {
    manifest: ReleaseManifest,
    info: UpdateInfo,
    staged: Option<StagedUpdate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Error,
}

impl NoticeKind {
    pub fn info(message: impl Into<String>) -> UiEvent {
        UiEvent::Notice(crate::services::NoticeMsg {
            kind: NoticeKind::Info,
            message: message.into(),
        })
    }
    pub fn success(message: impl Into<String>) -> UiEvent {
        UiEvent::Notice(crate::services::NoticeMsg {
            kind: NoticeKind::Success,
            message: message.into(),
        })
    }
    pub fn error(message: impl Into<String>) -> UiEvent {
        UiEvent::Notice(crate::services::NoticeMsg {
            kind: NoticeKind::Error,
            message: message.into(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct NoticeMsg {
    pub kind: NoticeKind,
    pub message: String,
}

pub enum UiEvent {
    Loaded {
        downloads: Vec<DownloadDto>,
        settings: Box<AppSettings>,
        categories: Vec<CategoryDto>,
        queue: QueueInfo,
        info: AppInfo,
    },
    Engine(EngineEvent),
    Queue(QueueInfo),
    ProbeResult(u64, Result<ProbeDto, String>),
    VideoProbe(u64, Result<crate::models::VideoProbeDto, String>),
    AddResult(Result<DownloadDto, String>),
    SettingsSaved(Result<AppSettings, String>),
    History(Vec<HistoryDto>),
    DirectoryPicked {
        target: PickTarget,
        path: Option<String>,
    },
    TorrentFilePicked(Option<String>),
    BatchFileText(Result<String, String>),
    BatchProgress {
        done: usize,
        total: usize,
    },
    BatchFinished {
        added: usize,
        failed: usize,
        first_error: Option<String>,
    },
    Notice(NoticeMsg),
    Update(UpdateUiEvent),
    NativeHostResult(Result<String, String>),
    /// The engine has been flushed and the process may terminate.
    ExitRequested,
}

/// Spawn the background service thread. Returns immediately.
pub fn spawn_service(cmd_rx: Receiver<Command>, ui_tx: Sender<UiEvent>) {
    std::thread::Builder::new()
        .name("pdm-service".to_string())
        .spawn(move || {
            // First run: extract bundled extension, register native host.
            // Later starts repair stale-path registrations (e.g. after updates).
            let _ = native_host::ensure_embedded_extension();
            let repaired = browsers::ensure_registered();
            if !repaired.is_empty() {
                let _ = ui_tx.send(NoticeKind::success(format!(
                    "Browser integration repaired: {}",
                    repaired.join(", ")
                )));
            }
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                // Downloads are network-bound; 4 polling threads are plenty
                // and keep the idle footprint (thread stacks) small.
                .worker_threads(4)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    let _ = ui_tx.send(NoticeKind::error(format!(
                        "could not start background runtime: {err}"
                    )));
                    return;
                }
            };
            runtime.block_on(run(cmd_rx, ui_tx));
        })
        .expect("failed to spawn service thread");
}

async fn run(cmd_rx: Receiver<Command>, ui_tx: Sender<UiEvent>) {
    // Bridge the blocking std channel into the async runtime.
    let (async_tx, mut async_rx) = tokio::sync::mpsc::unbounded_channel::<Command>();
    let bridge = tokio::task::spawn_blocking(move || {
        while let Ok(cmd) = cmd_rx.recv() {
            if async_tx.send(cmd).is_err() {
                break;
            }
        }
    });

    let session = match session::AppSession::new(ui_tx.clone()).await {
        Ok(session) => session,
        Err(err) => {
            let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            return;
        }
    };

    // Engine-event dispatcher: applies persistence off the transfer path,
    // then forwards to the UI (inside `apply_engine_event`).
    if let Some(mut receiver) = session.take_receiver() {
        let dispatcher_session = session.clone();
        tokio::spawn(async move {
            while let Some(event) = receiver.recv().await {
                dispatcher_session.apply_engine_event(&event).await;
            }
        });
    }

    // Automatic recovery: retry failed rows and restart stalled transfers.
    // It only calls the same pause/resume paths the UI uses.
    {
        let watcher_session = session.clone();
        let watcher_tx = ui_tx.clone();
        tokio::spawn(async move {
            reliability::run(watcher_session, watcher_tx).await;
        });
    }

    if let Err(err) = queue_service::pump(&session).await {
        warn!(error = %err, "startup queue pump failed");
    }
    send_loaded(&session, &ui_tx).await;

    let pending_update: Arc<StdMutex<Option<PendingUpdate>>> = Arc::new(StdMutex::new(None));
    let update_cancel = Arc::new(AtomicBool::new(false));

    // Automatic update check: shortly after startup, at most daily,
    // unless disabled. Never auto-installs.
    {
        let settings = session.settings_snapshot().await;
        if settings.auto_check_updates && update_check_due(settings.last_update_check.as_deref()) {
            let session = session.clone();
            let ui_tx = ui_tx.clone();
            let pending = pending_update.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                perform_check(&session, &ui_tx, &pending).await;
            });
        }
    }

    // Browser-extension capture inbox: native-host requests land as JSON
    // files; import each exactly once as a download.
    if let Some(inbox) = native_host::inbox_dir() {
        let session = session.clone();
        let ui_tx = ui_tx.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let Ok(mut entries) = tokio::fs::read_dir(&inbox).await else {
                    continue;
                };
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let path = entry.path();
                    if path.extension().is_none_or(|ext| ext != "json") {
                        continue;
                    }
                    let Ok(text) = tokio::fs::read_to_string(&path).await else {
                        continue;
                    };
                    // Remove first so a failed import never loops.
                    let _ = tokio::fs::remove_file(&path).await;
                    let Ok(request) = serde_json::from_str::<native_host::CaptureRequest>(&text)
                    else {
                        warn!(file = %path.display(), "ignoring malformed capture request");
                        continue;
                    };
                    if request.url.is_empty() {
                        continue;
                    }
                    let capture_url = request.url.clone();
                    let capture_name = request.filename.clone();
                    let capture_partial_path = request.partial_path.clone();
                    let capture_partial_bytes = request.partial_bytes;
                    // Marker identifying browser-captured downloads (stripped
                    // before requests are sent by the queue service).
                    let mut headers: Vec<(String, String)> = vec![(
                        native_host::CAPTURE_SOURCE_HEADER.to_string(),
                        "browser".to_string(),
                    )];
                    if let Some(cookies) = request
                        .cookies
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                    {
                        headers.push(("Cookie".to_string(), cookies.to_string()));
                    }
                    if let Some(referer) = request
                        .referer
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                    {
                        headers.push(("Referer".to_string(), referer.to_string()));
                    }
                    let result = queue_service::create_or_video(
                        &session,
                        queue_service::AddDownloadRequest {
                            url: request.url,
                            file_name: request.filename,
                            directory: None,
                            category_id: None,
                            connections: None,
                            scheduled_at: None,
                            start_immediately: Some(true),
                            mirrors: None,
                            headers: (!headers.is_empty()).then_some(headers),
                            speed_limit: None,
                            profile: None,
                            partial_path: capture_partial_path,
                            partial_bytes: capture_partial_bytes,
                        },
                    )
                    .await;
                    match result {
                        Ok(dto) => {
                            let _ = ui_tx
                                .send(NoticeKind::success(format!("Captured: {}", dto.file_name)));
                            send_loaded(&session, &ui_tx).await;
                        }
                        Err(err) => {
                            // Legacy fallback: record the failure so the
                            // extension restarts this as a browser download.
                            native_host::record_capture_failure(
                                &capture_url,
                                &capture_url,
                                capture_name.as_deref(),
                            );
                            let _ = ui_tx
                                .send(NoticeKind::error(format!("Browser capture failed: {err}")));
                        }
                    }
                }
            }
        });
    }

    // CLI queue: commands/<uuid>.json in, results/ out; same per-user
    // trust boundary as inbox; reuses normal Command handlers.
    {
        let data_dir = crate::services::paths::AppPaths::resolve()
            .ok()
            .and_then(|p| p.database.parent().map(|d| d.to_path_buf()));
        if let Some(data_dir) = data_dir {
            let commands_dir = data_dir.join("commands");
            let results_dir = data_dir.join("results");
            let session = session.clone();
            let ui_tx = ui_tx.clone();
            let pending = pending_update.clone();
            let cancel = update_cancel.clone();
            tokio::spawn(async move {
                let _ = tokio::fs::create_dir_all(&commands_dir).await;
                let _ = tokio::fs::create_dir_all(&results_dir).await;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    let Ok(mut entries) = tokio::fs::read_dir(&commands_dir).await else {
                        continue;
                    };
                    while let Ok(Some(entry)) = entries.next_entry().await {
                        let path = entry.path();
                        if path.extension().is_none_or(|ext| ext != "json") {
                            continue;
                        }
                        let Ok(text) = tokio::fs::read_to_string(&path).await else {
                            continue;
                        };
                        let _ = tokio::fs::remove_file(&path).await;
                        let stem = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("cmd")
                            .to_string();
                        let result =
                            execute_cli_command(&session, &ui_tx, &pending, &cancel, &text).await;
                        let payload = match result {
                            Ok(()) => serde_json::json!({ "ok": true }),
                            Err(err) => serde_json::json!({ "ok": false, "error": err }),
                        };
                        let tmp_path = results_dir.join(format!(".{stem}.tmp"));
                        let result_path = results_dir.join(format!("{stem}.result.json"));
                        if tokio::fs::write(&tmp_path, payload.to_string())
                            .await
                            .is_ok()
                        {
                            let _ = tokio::fs::rename(&tmp_path, &result_path).await;
                        }
                    }
                }
            });
        }
    }

    // Scheduled pause/resume profiles: at the configured HH:MM times,
    // pause everything (morning) or resume paused downloads (night).
    {
        let session = session.clone();
        let ui_tx = ui_tx.clone();
        tokio::spawn(async move {
            use chrono::Timelike as _;
            let mut last_pause_day = String::new();
            let mut last_resume_day = String::new();
            // `None` = never applied, so the first tick always sets a value.
            let mut applied_limit: Option<Option<u64>> = None;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                let settings = session.settings_snapshot().await;
                let now = chrono::Local::now();
                let today = now.format("%Y-%m-%d").to_string();
                let hhmm = now.format("%H:%M").to_string();

                // Bandwidth windows (Settings → Downloads). An active window
                // replaces the plain global limit; outside one, the user's
                // limit is restored.
                let minutes = now.hour() * 60 + now.minute();
                let desired =
                    crate::schedule::BandwidthSchedule::parse(&settings.bandwidth_schedule)
                        .ok()
                        .and_then(|schedule| schedule.limit_at(minutes))
                        .unwrap_or(settings.global_speed_limit);
                if applied_limit != Some(desired) {
                    session.engine.set_global_speed_limit(desired);
                    applied_limit = Some(desired);
                }
                if !settings.schedule_pause_time.is_empty()
                    && settings.schedule_pause_time == hhmm
                    && last_pause_day != today
                {
                    last_pause_day = today.clone();
                    if let Ok(dtos) = session.list_dtos().await {
                        for dto in dtos
                            .iter()
                            .filter(|d| matches!(d.status.as_str(), "downloading" | "connecting"))
                        {
                            let _ = queue_service::pause(&session, &dto.id).await;
                        }
                        let _ = ui_tx
                            .send(NoticeKind::info("Scheduled pause: active downloads paused"));
                    }
                }
                if !settings.schedule_resume_time.is_empty()
                    && settings.schedule_resume_time == hhmm
                    && last_resume_day != today
                {
                    last_resume_day = today.clone();
                    if let Ok(dtos) = session.list_dtos().await {
                        for dto in dtos.iter().filter(|d| d.status == "paused") {
                            let _ = queue_service::resume(&session, &dto.id).await;
                        }
                        let _ = ui_tx.send(NoticeKind::success(
                            "Scheduled resume: paused downloads resumed",
                        ));
                    }
                }
            }
        });
    }

    while let Some(cmd) = async_rx.recv().await {
        handle(&session, cmd, &ui_tx, &pending_update, &update_cancel).await;
    }

    let _ = bridge.await;
}

/// Read imported link list; size guard prevents huge/binary files
/// stalling service or exhausting memory.
fn read_link_list(path: &Path) -> Result<String, String> {
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    let metadata = std::fs::metadata(path).map_err(|err| err.to_string())?;
    if metadata.len() > MAX_BYTES {
        return Err(format!(
            "That file is larger than {} MB. Split it into smaller lists.",
            MAX_BYTES / (1024 * 1024)
        ));
    }
    std::fs::read_to_string(path).map_err(|err| format!("Could not read the file as text: {err}"))
}

async fn send_loaded(session: &session::AppSession, ui_tx: &Sender<UiEvent>) {
    let loaded = async {
        Ok::<_, AppError>((
            session.list_dtos().await?,
            session.settings_snapshot().await,
            database::categories::list(&session.db).await?,
            session.queue_info().await?,
            session.app_info().await,
        ))
    }
    .await;
    match loaded {
        Ok((downloads, settings, categories, queue, info)) => {
            let _ = ui_tx.send(UiEvent::Loaded {
                downloads,
                settings: Box::new(settings),
                categories,
                queue,
                info,
            });
        }
        Err(err) => {
            let _ = ui_tx.send(NoticeKind::error(err.to_string()));
        }
    }
}

fn update_check_due(last: Option<&str>) -> bool {
    let Some(last) = last else {
        return true;
    };
    match chrono::DateTime::parse_from_rfc3339(last) {
        Ok(parsed) => {
            chrono::Utc::now().signed_duration_since(parsed.with_timezone(&chrono::Utc))
                > chrono::Duration::hours(24)
        }
        Err(_) => true,
    }
}

fn update_progress(ui: Sender<UiEvent>, last: Arc<StdMutex<u64>>) -> impl FnMut(u64, u64) {
    move |downloaded, total| {
        let mut guard = last.lock().expect("progress mutex poisoned");
        if downloaded.saturating_sub(*guard) >= 256 * 1024 || downloaded == total {
            *guard = downloaded;
            let _ = ui.send(UiEvent::Update(UpdateUiEvent::Progress {
                downloaded,
                total,
            }));
        }
    }
}

async fn perform_check(
    session: &session::AppSession,
    ui_tx: &Sender<UiEvent>,
    pending: &Arc<StdMutex<Option<PendingUpdate>>>,
) {
    let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Checking));
    let channel = crate::update::manifest::UpdateChannel::from_setting(
        &session.settings_snapshot().await.update_channel,
    );
    match Checker::new().check_for(channel).await {
        Ok(CheckOutcome::UpToDate { latest }) => {
            if let Err(err) = session.touch_update_check().await {
                warn!(error = %err, "failed to record update check time");
            }
            let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::UpToDate { latest }));
        }
        Ok(CheckOutcome::Available(available)) => {
            let manifest = available.manifest.clone();
            let info = available.info.clone();
            if let Err(err) = session.touch_update_check().await {
                warn!(error = %err, "failed to record update check time");
            }
            let event = UpdateUiEvent::Available {
                version: info.version.clone(),
                notes: info.notes.clone(),
                asset_name: info.asset.name.clone(),
                size: info.asset.size,
            };
            *pending.lock().expect("pending update mutex poisoned") = Some(PendingUpdate {
                manifest,
                info,
                staged: None,
            });
            let _ = ui_tx.send(UiEvent::Update(event));
        }
        Err(err) => {
            let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Failed {
                message: err.to_string(),
            }));
        }
    }
}

/// Execute one pdm-cli command file; errors become user-facing result
/// JSON via watcher.
async fn execute_cli_command(
    session: &Arc<session::AppSession>,
    ui_tx: &Sender<UiEvent>,
    pending: &Arc<StdMutex<Option<PendingUpdate>>>,
    update_cancel: &Arc<AtomicBool>,
    text: &str,
) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|err| format!("bad command json: {err}"))?;
    let action = value.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let ids_of = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let single_id = |what: &str| -> Result<String, String> {
        let list = ids_of("ids");
        if list.len() != 1 {
            return Err(format!("{what} requires exactly one id"));
        }
        Ok(list.into_iter().next().unwrap())
    };
    let cmd = match action {
        "pause" => Command::Pause(ids_of("ids")),
        "resume" => Command::Start(ids_of("ids")),
        "cancel" => Command::Cancel(ids_of("ids")),
        "remove" => Command::Remove {
            ids: ids_of("ids"),
            delete_files: value
                .get("delete_files")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        },
        "pause_all" => Command::PauseAll,
        "resume_all" => Command::ResumeAll,
        "open_file" => Command::OpenFile(single_id("open_file")?),
        "reveal" => Command::Reveal(single_id("reveal")?),
        "save_settings" => {
            let Some(map) = value.get("settings").and_then(|v| v.as_object()) else {
                return Err("save_settings requires a settings object".to_string());
            };
            let mut settings = session.settings_snapshot().await;
            for (key, val) in map {
                let text_val = match val {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                settings.apply(key, &text_val);
            }
            settings.normalize();
            Command::SaveSettings(Box::new(settings))
        }
        "exit" => Command::Exit,
        other => return Err(format!("unknown action: {other}")),
    };
    handle(session, cmd, ui_tx, pending, update_cancel).await;
    Ok(())
}

/// Readable name for magnet/local torrent files, shown in Add dialog
/// before metadata arrives.
fn torrent_display_name(url: &str) -> String {
    if url.starts_with("magnet:") {
        if let Some(query) = url.split_once('?').map(|(_, query)| query)
            && let Some(name) = query.split('&').find_map(|pair| pair.strip_prefix("dn="))
        {
            let decoded = name.replace('+', " ");
            if !decoded.trim().is_empty() {
                return decoded;
            }
        }
        return "torrent download".to_string();
    }
    let path = url
        .strip_prefix("torrent:")
        .unwrap_or(url)
        .trim_start_matches("file:///");
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.strip_suffix(".torrent").unwrap_or(name);
    if name.trim().is_empty() {
        "torrent download".to_string()
    } else {
        format!("{name}.torrent")
    }
}

async fn handle(
    session: &Arc<session::AppSession>,
    cmd: Command,
    ui_tx: &Sender<UiEvent>,
    pending: &Arc<StdMutex<Option<PendingUpdate>>>,
    update_cancel: &Arc<AtomicBool>,
) {
    match cmd {
        Command::Load => send_loaded(session, ui_tx).await,
        Command::Probe(url, seq) => {
            // Spawned + time-boxed: a slow server must never stall the
            // service loop (and with it every other command) behind it.
            let session = session.clone();
            let ui_tx = ui_tx.clone();
            tokio::spawn(async move {
                let result = async {
                    let trimmed = url.trim().to_string();
                    let parsed = url::Url::parse(&trimmed)
                        .map_err(|_| AppError::Message("Enter a valid URL".to_string()))?;
                    match parsed.scheme() {
                        "http" | "https" => {
                            let probe = tokio::time::timeout(
                                std::time::Duration::from_secs(45),
                                session.engine.probe(&trimmed),
                            )
                            .await
                            .map_err(|_| AppError::Message("probe timed out".to_string()))?
                            .map_err(AppError::from)?;
                            Ok(ProbeDto {
                                url: probe.requested_url,
                                final_url: probe.final_url,
                                file_name: probe.file_name,
                                content_type: probe.content_type,
                                total_bytes: probe.total_bytes.map(|value| value as i64),
                                supports_ranges: probe.supports_ranges,
                            })
                        }
                        // FTP, FTPS and SFTP report size and ranges through
                        // their adapter instead of an HTTP request.
                        "ftp" | "ftps" | "sftp" => {
                            let info = tokio::time::timeout(
                                std::time::Duration::from_secs(60),
                                session.engine.inspect_with_adapter(&trimmed, &[]),
                            )
                            .await
                            .map_err(|_| AppError::Message("probe timed out".to_string()))?
                            .map_err(AppError::from)?;
                            Ok(ProbeDto {
                                url: info.requested_url,
                                final_url: info.final_url,
                                file_name: info.file_name,
                                content_type: info.content_type,
                                total_bytes: info.total_bytes.map(|value| value as i64),
                                supports_ranges: info.capabilities.ranges,
                            })
                        }
                        // A torrent link carries no HTTP headers to probe. The
                        // real name and size arrive when the download starts.
                        "magnet" | "torrent" | "file" => Ok(ProbeDto {
                            file_name: torrent_display_name(&trimmed),
                            url: trimmed.clone(),
                            final_url: trimmed,
                            content_type: None,
                            total_bytes: None,
                            supports_ranges: false,
                        }),
                        other => Err(AppError::Message(format!(
                            "The {other} scheme is not supported"
                        ))),
                    }
                }
                .await
                .map_err(|err: AppError| err.to_string());
                let _ = ui_tx.send(UiEvent::ProbeResult(seq, result));
            });
        }
        Command::ProbeVideo(url, seq) => {
            let ui_tx = ui_tx.clone();
            tokio::spawn(async move {
                if crate::services::ytdlp::binary_path().is_none() {
                    let _ = ui_tx.send(NoticeKind::info("Downloading video engine (one time)…"));
                }
                let result = crate::services::ytdlp::probe_video(url.trim())
                    .await
                    .map_err(|err| err.to_string());
                let _ = ui_tx.send(UiEvent::VideoProbe(seq, result));
            });
        }
        Command::DownloadVideo { url, format, title } => {
            match queue_service::download_video(session, &url, &format, &title).await {
                Ok(_) => send_loaded(session, ui_tx).await,
                Err(err) => {
                    let _ = ui_tx.send(NoticeKind::error(err.to_string()));
                }
            }
        }
        Command::MoveToTop(ids) => {
            for id in &ids {
                if let Err(err) =
                    queue_service::move_to_top(session, std::slice::from_ref(id)).await
                {
                    warn!(download = %id, error = %err, "move-to-top failed");
                }
            }
            send_loaded(session, ui_tx).await;
        }
        Command::ExportBackup => {
            let picked = tokio::task::spawn_blocking(move || {
                pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title("Export PDM backup")
                        .set_file_name("pdm-backup.json")
                        .save_file(),
                )
                .map(|handle| handle.path().to_path_buf())
            })
            .await
            .unwrap_or(None);
            if let Some(path) = picked {
                match session.export_backup(&path).await {
                    Ok(count) => {
                        let _ = ui_tx.send(NoticeKind::success(format!(
                            "Backup exported ({count} downloads)"
                        )));
                    }
                    Err(err) => {
                        let _ =
                            ui_tx.send(NoticeKind::error(format!("Backup export failed: {err}")));
                    }
                }
            }
        }
        Command::ImportBackup => {
            let picked = tokio::task::spawn_blocking(move || {
                pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title("Import PDM backup")
                        .add_filter("PDM backup (JSON)", &["json"])
                        .pick_file(),
                )
                .map(|handle| handle.path().to_path_buf())
            })
            .await
            .unwrap_or(None);
            if let Some(path) = picked {
                match session.import_backup(&path).await {
                    Ok(count) => {
                        let _ = ui_tx.send(NoticeKind::success(format!(
                            "Backup imported ({count} downloads added)"
                        )));
                        send_loaded(session, ui_tx).await;
                    }
                    Err(err) => {
                        let _ =
                            ui_tx.send(NoticeKind::error(format!("Backup import failed: {err}")));
                    }
                }
            }
        }
        Command::Add(request) => {
            let result = queue_service::create_or_video(
                session,
                queue_service::AddDownloadRequest {
                    url: request.url,
                    file_name: request.file_name,
                    directory: request.directory,
                    category_id: request.category_id,
                    connections: request.connections,
                    scheduled_at: request.scheduled_at,
                    start_immediately: request.start_immediately,
                    mirrors: request.mirrors,
                    headers: request.headers,
                    speed_limit: request.speed_limit,
                    profile: request.profile,
                    partial_path: None,
                    partial_bytes: None,
                },
            )
            .await
            .map_err(|err| err.to_string());
            let ok = result.is_ok();
            let _ = ui_tx.send(UiEvent::AddResult(result));
            if ok {
                send_loaded(session, ui_tx).await;
            }
        }
        Command::Start(ids) => {
            let mut first_error = None;
            for id in &ids {
                if let Err(err) = queue_service::resume(session, id).await
                    && first_error.is_none()
                {
                    first_error = Some(err);
                }
            }
            if let Some(err) = first_error {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
            send_loaded(session, ui_tx).await;
        }
        Command::Pause(ids) => {
            for id in &ids {
                if let Err(err) = queue_service::pause(session, id).await {
                    warn!(download = %id, error = %err, "pause failed");
                }
            }
            send_loaded(session, ui_tx).await;
        }
        Command::Cancel(ids) => {
            for id in &ids {
                if let Err(err) = queue_service::cancel(session, id).await {
                    warn!(download = %id, error = %err, "cancel failed");
                }
            }
            send_loaded(session, ui_tx).await;
        }
        Command::PauseAll => {
            if let Ok(dtos) = session.list_dtos().await {
                for dto in dtos
                    .iter()
                    .filter(|d| matches!(d.status.as_str(), "downloading" | "connecting"))
                {
                    if let Err(err) = queue_service::pause(session, &dto.id).await {
                        warn!(download = %dto.id, error = %err, "pause-all failed");
                    }
                }
            }
            let _ = ui_tx.send(NoticeKind::info("All active downloads paused"));
            send_loaded(session, ui_tx).await;
        }
        Command::ResumeAll => {
            if let Ok(dtos) = session.list_dtos().await {
                for dto in dtos.iter().filter(|d| d.status == "paused") {
                    if let Err(err) = queue_service::resume(session, &dto.id).await {
                        warn!(download = %dto.id, error = %err, "resume-all failed");
                    }
                }
            }
            let _ = ui_tx.send(NoticeKind::success("Paused downloads resumed"));
            send_loaded(session, ui_tx).await;
        }
        Command::ShowStatus => {
            let info = session.queue_info().await.ok();
            let message = match info {
                Some(info) => format!(
                    "{} active, {} queued, {} concurrent allowed",
                    info.active, info.pending, info.max_concurrent
                ),
                None => "Download status is unavailable".to_string(),
            };
            let _ = ui_tx.send(NoticeKind::info(message));
            send_loaded(session, ui_tx).await;
        }
        Command::Exit => {
            // Flush workers and persist segment maps before exit; view
            // quits on seeing event.
            session.engine.shutdown().await;
            crate::services::tray::shutdown();
            let _ = ui_tx.send(crate::services::UiEvent::ExitRequested);
        }
        Command::Remove { ids, delete_files } => {
            let count = ids.len();
            for id in &ids {
                if let Err(err) = queue_service::remove(session, id, delete_files).await {
                    warn!(download = %id, error = %err, "remove failed");
                }
            }
            if count > 0 {
                let _ = ui_tx.send(NoticeKind::success(format!(
                    "Removed {count} download{}",
                    if count == 1 { "" } else { "s" }
                )));
            }
            send_loaded(session, ui_tx).await;
        }
        Command::InstallNativeHost => {
            let result = tokio::task::spawn_blocking(browsers::install_browser_integration)
                .await
                .unwrap_or_else(|err| {
                    Err(format!("browser integration install task failed: {err}"))
                });
            let _ = ui_tx.send(UiEvent::NativeHostResult(result));
        }
        Command::CheckUpdate => {
            perform_check(session, ui_tx, pending).await;
        }
        Command::DownloadUpdate => {
            let pending_clone = pending
                .lock()
                .expect("pending update mutex poisoned")
                .clone();
            match pending_clone {
                Some(update) if update.staged.is_some() => {
                    let staged = update.staged.expect("checked above");
                    let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::ReadyToInstall {
                        version: staged.version,
                        asset_name: staged.asset_name,
                    }));
                }
                Some(update) => {
                    let dest_dir = crate::update::staging_dir().join(update.info.version.clone());
                    if let Err(err) = installer::check_disk_space(&dest_dir, update.info.asset.size)
                    {
                        let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Failed {
                            message: err.to_string(),
                        }));
                    } else {
                        update_cancel.store(false, Ordering::Relaxed);
                        let cancel = update_cancel.clone();
                        let pending_slot = pending.clone();
                        let ui = ui_tx.clone();
                        tokio::spawn(async move {
                            let last_sent = Arc::new(StdMutex::new(0u64));
                            // Delta first (changed files only); fall back to full setup.
                            let delta_try = crate::update::delta::try_download_delta(
                                &update.info,
                                &update.manifest,
                                &dest_dir,
                                &cancel,
                                update_progress(ui.clone(), last_sent.clone()),
                            )
                            .await;
                            match delta_try {
                                Err(crate::update::UpdateError::Cancelled) => {
                                    let _ =
                                        ui.send(UiEvent::Update(UpdateUiEvent::DownloadCancelled));
                                    return;
                                }
                                Ok(Some(delta_dir)) => {
                                    let staged = StagedUpdate {
                                        version: update.info.version.clone(),
                                        asset_name: format!(
                                            "{} (delta)",
                                            update
                                                .info
                                                .delta_asset
                                                .as_ref()
                                                .map(|asset| asset.name.as_str())
                                                .unwrap_or("delta")
                                        ),
                                        path: delta_dir,
                                    };
                                    if let Some(slot) = pending_slot
                                        .lock()
                                        .expect("pending update mutex poisoned")
                                        .as_mut()
                                    {
                                        slot.staged = Some(staged.clone());
                                    }
                                    let _ =
                                        ui.send(UiEvent::Update(UpdateUiEvent::ReadyToInstall {
                                            version: staged.version,
                                            asset_name: staged.asset_name,
                                        }));
                                    return;
                                }
                                Ok(None) | Err(_) => {}
                            }
                            let dest = dest_dir.join(&update.info.asset.name);
                            let result = downloader::download(
                                &update.info.asset.download_url,
                                &dest,
                                update.info.asset.size,
                                &cancel,
                                update_progress(ui.clone(), last_sent.clone()),
                            )
                            .await;
                            match result {
                                Ok(path) => {
                                    let _ = ui.send(UiEvent::Update(UpdateUiEvent::Verifying));
                                    let verify =
                                        verifier::verify_sha256(&path, &update.info.asset.sha256)
                                            .and_then(|()| {
                                                verifier::verify_signature(&update.manifest)
                                            });
                                    match verify {
                                        Ok(()) => {
                                            let staged = StagedUpdate {
                                                version: update.info.version.clone(),
                                                asset_name: update.info.asset.name.clone(),
                                                path,
                                            };
                                            if let Some(slot) = pending_slot
                                                .lock()
                                                .expect("pending update mutex poisoned")
                                                .as_mut()
                                            {
                                                slot.staged = Some(staged.clone());
                                            }
                                            let _ = ui.send(UiEvent::Update(
                                                UpdateUiEvent::ReadyToInstall {
                                                    version: staged.version,
                                                    asset_name: staged.asset_name,
                                                },
                                            ));
                                        }
                                        Err(err) => {
                                            let _ =
                                                ui.send(UiEvent::Update(UpdateUiEvent::Failed {
                                                    message: err.to_string(),
                                                }));
                                        }
                                    }
                                }
                                Err(crate::update::UpdateError::Cancelled) => {
                                    let _ =
                                        ui.send(UiEvent::Update(UpdateUiEvent::DownloadCancelled));
                                }
                                Err(err) => {
                                    let _ = ui.send(UiEvent::Update(UpdateUiEvent::Failed {
                                        message: err.to_string(),
                                    }));
                                }
                            }
                        });
                    }
                }
                None => {
                    let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Failed {
                        message: "Check for updates first".to_string(),
                    }));
                }
            }
        }
        Command::CancelUpdate => {
            update_cancel.store(true, Ordering::Relaxed);
        }
        Command::InstallUpdate => {
            let staged = pending
                .lock()
                .expect("pending update mutex poisoned")
                .as_ref()
                .and_then(|update| update.staged.clone());
            match staged {
                Some(staged) => match installer::install(&staged) {
                    Ok(()) => {
                        let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::RestartRequired));
                    }
                    Err(err) => {
                        let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Failed {
                            message: err.to_string(),
                        }));
                    }
                },
                None => {
                    let _ = ui_tx.send(UiEvent::Update(UpdateUiEvent::Failed {
                        message: "No verified update is staged".to_string(),
                    }));
                }
            }
        }
        Command::SaveSettings(settings) => {
            let result = session
                .save_settings(*settings)
                .await
                .map_err(|err| err.to_string());
            let ok = result.is_ok();
            let _ = ui_tx.send(UiEvent::SettingsSaved(result));
            if ok {
                send_loaded(session, ui_tx).await;
            }
        }
        Command::SaveOverlayPosition { x, y } => {
            let mut settings = session.settings_snapshot().await;
            if settings.overlay_x != Some(x) || settings.overlay_y != Some(y) {
                settings.overlay_x = Some(x);
                settings.overlay_y = Some(y);
                if let Err(err) = session.save_settings(settings).await {
                    warn!(error = %err, "could not save overlay position");
                }
            }
        }
        Command::LoadHistory => match repo::history(&session.db, 200).await {
            Ok(rows) => {
                let _ = ui_tx.send(UiEvent::History(rows));
            }
            Err(err) => {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
        },
        Command::PickDirectory { target, default } => {
            let picked = tokio::task::spawn_blocking(move || {
                let mut dialog = rfd::AsyncFileDialog::new().set_title("Choose a folder");
                if let Some(path) = default.filter(|value| !value.trim().is_empty()) {
                    dialog = dialog.set_directory(path);
                }
                pollster::block_on(dialog.pick_folder()).map(|handle| handle.path().to_path_buf())
            })
            .await
            .unwrap_or(None);
            let _ = ui_tx.send(UiEvent::DirectoryPicked {
                target,
                path: picked.map(|path: PathBuf| path.display().to_string()),
            });
        }
        Command::PickBatchFile => {
            let text = tokio::task::spawn_blocking(move || {
                let picked = pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose a link list")
                        .add_filter("Link list", &["txt", "csv"])
                        .pick_file(),
                )
                .map(|handle| handle.path().to_path_buf());
                picked.map(|path| read_link_list(&path))
            })
            .await
            .unwrap_or(None);
            if let Some(result) = text {
                let _ = ui_tx.send(UiEvent::BatchFileText(result));
            }
        }
        Command::AddBatch { urls, directory } => {
            let total = urls.len();
            if total == 0 {
                let _ = ui_tx.send(UiEvent::BatchFinished {
                    added: 0,
                    failed: 0,
                    first_error: None,
                });
                return;
            }
            let session = session.clone();
            let ui = ui_tx.clone();
            tokio::spawn(async move {
                // Bound in-flight probes: 500-link import must not open
                // 500 connections; queue still limits running downloads.
                let permits = Arc::new(tokio::sync::Semaphore::new(3));
                let done = Arc::new(AtomicUsize::new(0));
                let added = Arc::new(AtomicUsize::new(0));
                let failed = Arc::new(AtomicUsize::new(0));
                let first_errors = Arc::new(StdMutex::new(Vec::<String>::new()));
                let mut tasks = tokio::task::JoinSet::new();
                for url in urls {
                    let session = session.clone();
                    let ui = ui.clone();
                    let permits = permits.clone();
                    let done = done.clone();
                    let added = added.clone();
                    let failed = failed.clone();
                    let first_errors = first_errors.clone();
                    let directory = directory.clone();
                    tasks.spawn(async move {
                        let permit = permits.acquire_owned().await;
                        let result = queue_service::create_or_video(
                            &session,
                            queue_service::AddDownloadRequest {
                                url,
                                file_name: None,
                                directory,
                                category_id: None,
                                connections: None,
                                scheduled_at: None,
                                start_immediately: None,
                                mirrors: None,
                                headers: None,
                                speed_limit: None,
                                profile: None,
                                partial_path: None,
                                partial_bytes: None,
                            },
                        )
                        .await;
                        drop(permit);
                        match result {
                            Ok(_) => {
                                added.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(err) => {
                                failed.fetch_add(1, Ordering::Relaxed);
                                if let Ok(mut errors) = first_errors.lock()
                                    && errors.len() < 3
                                {
                                    errors.push(err.to_string());
                                }
                            }
                        }
                        let processed = done.fetch_add(1, Ordering::Relaxed) + 1;
                        let _ = ui.send(UiEvent::BatchProgress {
                            done: processed,
                            total,
                        });
                    });
                }
                while tasks.join_next().await.is_some() {}
                let added = added.load(Ordering::Relaxed);
                let failed = failed.load(Ordering::Relaxed);
                let first_error = first_errors
                    .lock()
                    .map(|errors| errors.first().cloned())
                    .unwrap_or(None);
                let _ = ui.send(UiEvent::BatchFinished {
                    added,
                    failed,
                    first_error,
                });
                send_loaded(&session, &ui).await;
            });
        }
        Command::PickTorrentFile => {
            let picked = tokio::task::spawn_blocking(move || {
                pollster::block_on(
                    rfd::AsyncFileDialog::new()
                        .set_title("Open a .torrent file")
                        .add_filter("Torrent file", &["torrent"])
                        .pick_file(),
                )
                .map(|handle| handle.path().to_path_buf())
            })
            .await
            .unwrap_or(None);
            let _ = ui_tx.send(UiEvent::TorrentFilePicked(
                picked.map(|path: PathBuf| path.display().to_string()),
            ));
        }
        Command::OpenFile(id) => {
            let result = async {
                let path = queue_service::resolve_file(session, &id).await?;
                system::open_download_file(&path)
            }
            .await;
            if let Err(err) = result {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
        }
        Command::Reveal(id) => {
            let result = async {
                let path = queue_service::resolve_file(session, &id).await?;
                system::reveal_download(&path)
            }
            .await;
            if let Err(err) = result {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
        }
        Command::RevealDirectory(path) => {
            if let Err(err) = system::reveal_directory(&path) {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
        }
    }
}
