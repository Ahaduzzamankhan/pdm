//! Commands that drive downloads. They are thin wrappers over the services so
//! the queue logic stays in one place.

use std::path::{Path, PathBuf};

use tauri::State;

use crate::commands::SessionState;
use crate::error::AppError;
use crate::models::{DownloadDto, ProbeDto};
use crate::services::queue::{self, AddDownloadRequest};

#[tauri::command]
pub async fn list_downloads(state: State<'_, SessionState>) -> Result<Vec<DownloadDto>, AppError> {
    state.list_dtos().await
}

#[tauri::command]
pub async fn get_download(
    state: State<'_, SessionState>,
    id: String,
) -> Result<Option<DownloadDto>, AppError> {
    state.dto(&id).await
}

#[tauri::command]
pub async fn probe_url(
    state: State<'_, SessionState>,
    url: String,
) -> Result<ProbeDto, AppError> {
    let probe = state.engine.probe(url.trim()).await?;
    Ok(ProbeDto {
        url: probe.requested_url,
        final_url: probe.final_url,
        file_name: probe.file_name,
        content_type: probe.content_type,
        total_bytes: probe.total_bytes.map(|value| value as i64),
        supports_ranges: probe.supports_ranges,
    })
}

#[tauri::command]
pub async fn add_download(
    state: State<'_, SessionState>,
    request: AddDownloadRequest,
) -> Result<DownloadDto, AppError> {
    queue::create(&state, request).await
}

/// Resume, retry or restart the given downloads. Every id is attempted; the
/// first failure is reported after the loop so one bad row cannot hide the rest.
#[tauri::command]
pub async fn start_downloads(
    state: State<'_, SessionState>,
    ids: Vec<String>,
) -> Result<Vec<DownloadDto>, AppError> {
    let mut first_error = None;
    for id in &ids {
        if let Err(err) = queue::resume(&state, id).await {
            if first_error.is_none() {
                first_error = Some(err);
            }
        }
    }
    if let Some(err) = first_error {
        return Err(err);
    }
    state.dtos_for(&ids).await
}

#[tauri::command]
pub async fn pause_downloads(
    state: State<'_, SessionState>,
    ids: Vec<String>,
) -> Result<Vec<DownloadDto>, AppError> {
    for id in &ids {
        if let Err(err) = queue::pause(&state, id).await {
            tracing::warn!(download = %id, error = %err, "pause failed");
        }
    }
    state.dtos_for(&ids).await
}

#[tauri::command]
pub async fn cancel_downloads(
    state: State<'_, SessionState>,
    ids: Vec<String>,
) -> Result<Vec<DownloadDto>, AppError> {
    for id in &ids {
        if let Err(err) = queue::cancel(&state, id).await {
            tracing::warn!(download = %id, error = %err, "cancel failed");
        }
    }
    state.dtos_for(&ids).await
}

#[tauri::command]
pub async fn remove_downloads(
    state: State<'_, SessionState>,
    ids: Vec<String>,
    delete_files: bool,
) -> Result<(), AppError> {
    for id in &ids {
        if let Err(err) = queue::remove(&state, id, delete_files).await {
            tracing::warn!(download = %id, error = %err, "remove failed");
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn open_download_folder(
    state: State<'_, SessionState>,
    id: String,
) -> Result<(), AppError> {
    let row = crate::database::downloads::get(&state.db, &id)
        .await?
        .ok_or(AppError::NotFound)?;
    let destination = PathBuf::from(&row.destination);
    if destination.exists() {
        reveal(&destination)?;
    } else {
        let directory = destination.parent().unwrap_or(Path::new("."));
        reveal(directory)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn open_download_file(
    state: State<'_, SessionState>,
    id: String,
) -> Result<(), AppError> {
    let row = crate::database::downloads::get(&state.db, &id)
        .await?
        .ok_or(AppError::NotFound)?;
    let destination = PathBuf::from(&row.destination);
    if !destination.exists() {
        return Err(AppError::Invalid(
            "The file is not on disk yet. Resume the download first.".to_string(),
        ));
    }
    open_path(&destination)?;
    Ok(())
}

#[tauri::command]
pub async fn reveal_directory(path: String) -> Result<(), AppError> {
    let directory = PathBuf::from(path);
    if !directory.is_absolute() {
        return Err(AppError::Invalid("Path must be absolute".to_string()));
    }
    reveal(&directory)?;
    Ok(())
}

#[tauri::command]
pub async fn pick_directory(default_path: Option<String>) -> Result<Option<String>, AppError> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title("Choose a folder");
    if let Some(path) = default_path.filter(|value| !value.trim().is_empty()) {
        dialog = dialog.set_directory(path);
    }
    Ok(dialog
        .pick_folder()
        .await
        .map(|handle| handle.path().display().to_string()))
}

/// Open Explorer with the item selected.
#[cfg(windows)]
fn reveal(path: &Path) -> Result<(), AppError> {
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(AppError::from)
}

#[cfg(not(windows))]
fn reveal(path: &Path) -> Result<(), AppError> {
    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    std::process::Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(AppError::from)
}

/// Hand a file to its default application.
#[cfg(windows)]
fn open_path(path: &Path) -> Result<(), AppError> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(AppError::from)
}

#[cfg(not(windows))]
fn open_path(path: &Path) -> Result<(), AppError> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(AppError::from)
}
