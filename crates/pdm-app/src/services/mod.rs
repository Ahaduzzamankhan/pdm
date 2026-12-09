//! Background service bridge between the GPUI view and the download engine.
//!
//! The view sends [`Command`]s over a std mpsc channel; a dedicated thread
//! runs a Tokio runtime that owns the [`session::AppSession`]. Results and
//! engine events flow back as [`UiEvent`]s on a second std mpsc channel,
//! which the view drains on a timer so the UI thread never blocks.

pub mod logging;
pub mod paths;
pub mod queue_service;
pub mod session;
pub mod system;
pub mod tray;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use download_engine::EngineEvent;
use tracing::warn;

use crate::database::{self, downloads as repo};
use crate::error::AppError;
use crate::models::{
    AppInfo, AppSettings, CategoryDto, DownloadDto, HistoryDto, ProbeDto, QueueInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    AddDirectory,
    SettingsDirectory,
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
}

pub enum Command {
    Load,
    Probe(String),
    Add(AddRequest),
    Start(Vec<String>),
    Pause(Vec<String>),
    Cancel(Vec<String>),
    Remove {
        ids: Vec<String>,
        delete_files: bool,
    },
    SaveSettings(AppSettings),
    LoadHistory,
    PickDirectory {
        target: PickTarget,
        default: Option<String>,
    },
    OpenFile(String),
    Reveal(String),
    RevealDirectory(String),
    PauseAll,
    ResumeAll,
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
        settings: AppSettings,
        categories: Vec<CategoryDto>,
        queue: QueueInfo,
        info: AppInfo,
    },
    Engine(EngineEvent),
    Queue(QueueInfo),
    ProbeResult(Result<ProbeDto, String>),
    AddResult(Result<DownloadDto, String>),
    SettingsSaved(Result<AppSettings, String>),
    History(Vec<HistoryDto>),
    DirectoryPicked {
        target: PickTarget,
        path: Option<String>,
    },
    Notice(NoticeMsg),
    /// Bring the main window to the front (tray icon/menu).
    ShowWindow,
    /// Quit the application (tray menu).
    QuitApp,
}

/// Spawn the background service thread. Returns immediately.
pub fn spawn_service(cmd_rx: Receiver<Command>, ui_tx: Sender<UiEvent>) {
    std::thread::Builder::new()
        .name("pdm-service".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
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

    if let Err(err) = queue_service::pump(&session).await {
        warn!(error = %err, "startup queue pump failed");
    }
    send_loaded(&session, &ui_tx).await;

    while let Some(cmd) = async_rx.recv().await {
        handle(&session, cmd, &ui_tx).await;
    }

    let _ = bridge.await;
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
                settings,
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

async fn handle(session: &session::AppSession, cmd: Command, ui_tx: &Sender<UiEvent>) {
    match cmd {
        Command::Load => send_loaded(session, ui_tx).await,
        Command::Probe(url) => {
            let result = async {
                let probe = session.engine.probe(url.trim()).await?;
                Ok::<ProbeDto, AppError>(ProbeDto {
                    url: probe.requested_url,
                    final_url: probe.final_url,
                    file_name: probe.file_name,
                    content_type: probe.content_type,
                    total_bytes: probe.total_bytes.map(|value| value as i64),
                    supports_ranges: probe.supports_ranges,
                })
            }
            .await
            .map_err(|err: AppError| err.to_string());
            let _ = ui_tx.send(UiEvent::ProbeResult(result));
        }
        Command::Add(request) => {
            let result = queue_service::create(
                session,
                queue_service::AddDownloadRequest {
                    url: request.url,
                    file_name: request.file_name,
                    directory: request.directory,
                    category_id: request.category_id,
                    connections: request.connections,
                    scheduled_at: request.scheduled_at,
                    start_immediately: request.start_immediately,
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
        Command::PauseAll => {
            let dtos = session.list_dtos().await.unwrap_or_default();
            let ids: Vec<String> = dtos
                .iter()
                .filter(|dto| crate::format::is_active(&dto.status))
                .map(|dto| dto.id.clone())
                .collect();
            if ids.is_empty() {
                let _ = ui_tx.send(NoticeKind::info("No active downloads to pause"));
            } else {
                let count = ids.len();
                for id in &ids {
                    if let Err(err) = queue_service::pause(session, id).await {
                        warn!(download = %id, error = %err, "pause-all failed");
                    }
                }
                let _ = ui_tx.send(NoticeKind::success(format!(
                    "Paused {count} download{}",
                    if count == 1 { "" } else { "s" }
                )));
            }
            send_loaded(session, ui_tx).await;
        }
        Command::ResumeAll => {
            let dtos = session.list_dtos().await.unwrap_or_default();
            let ids: Vec<String> = dtos
                .iter()
                .filter(|dto| crate::format::can_resume(&dto.status))
                .map(|dto| dto.id.clone())
                .collect();
            if ids.is_empty() {
                let _ = ui_tx.send(NoticeKind::info("No paused downloads to resume"));
            } else {
                let count = ids.len();
                for id in &ids {
                    if let Err(err) = queue_service::resume(session, id).await {
                        warn!(download = %id, error = %err, "resume-all failed");
                    }
                }
                let _ = ui_tx.send(NoticeKind::success(format!(
                    "Resumed {count} download{}",
                    if count == 1 { "" } else { "s" }
                )));
            }
            send_loaded(session, ui_tx).await;
        }
        Command::SaveSettings(settings) => {
            let result = session
                .save_settings(settings)
                .await
                .map_err(|err| err.to_string());
            let ok = result.is_ok();
            let _ = ui_tx.send(UiEvent::SettingsSaved(result));
            if ok {
                send_loaded(session, ui_tx).await;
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
        Command::OpenFile(id) => {
            let result = async {
                let row = repo::get(&session.db, &id)
                    .await?
                    .ok_or(AppError::NotFound)?;
                system::open_download_file(std::path::Path::new(&row.destination))
            }
            .await;
            if let Err(err) = result {
                let _ = ui_tx.send(NoticeKind::error(err.to_string()));
            }
        }
        Command::Reveal(id) => {
            let result = async {
                let row = repo::get(&session.db, &id)
                    .await?
                    .ok_or(AppError::NotFound)?;
                system::reveal_download(std::path::Path::new(&row.destination))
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
