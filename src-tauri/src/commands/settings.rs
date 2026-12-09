//! Settings and metadata commands.

use std::path::PathBuf;

use tauri::State;

use crate::commands::SessionState;
use crate::database::{self, settings as settings_repo};
use crate::error::AppError;
use crate::models::{AppInfo, AppSettings, CategoryDto};
use crate::services::queue;

#[tauri::command]
pub async fn get_settings(state: State<'_, SessionState>) -> Result<AppSettings, AppError> {
    Ok(state.settings_snapshot().await)
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, SessionState>,
    settings: AppSettings,
) -> Result<AppSettings, AppError> {
    let mut next = settings;
    next.normalize();

    let directory = PathBuf::from(next.download_directory.trim());
    if next.download_directory.trim().is_empty() || !directory.is_absolute() {
        return Err(AppError::Invalid(
            "Choose an absolute folder for downloads".to_string(),
        ));
    }
    std::fs::create_dir_all(&directory)?;
    next.download_directory = directory.display().to_string();

    settings_repo::save(&state.db, &next).await?;
    *state.settings.write().await = next.clone();
    state.engine.set_global_speed_limit(next.global_speed_limit);
    queue::pump(&state).await?;
    state.emit_queue().await;
    Ok(next)
}

#[tauri::command]
pub async fn list_categories(state: State<'_, SessionState>) -> Result<Vec<CategoryDto>, AppError> {
    Ok(database::categories::list(&state.db).await?)
}

#[tauri::command]
pub async fn app_info(state: State<'_, SessionState>) -> Result<AppInfo, AppError> {
    let settings = state.settings_snapshot().await;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        download_directory: settings.download_directory,
        database_path: state.paths.database.display().to_string(),
        log_directory: state.paths.log_dir.display().to_string(),
        os: std::env::consts::OS.to_string(),
    })
}
