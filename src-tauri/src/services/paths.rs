//! Filesystem locations used by the application.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub download_dir: PathBuf,
    pub database: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> Result<Self, AppError> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|err| AppError::message(err.to_string()))?;
        let downloads_root = app
            .path()
            .download_dir()
            .map_err(|err| AppError::message(err.to_string()))?;
        let log_dir = app
            .path()
            .app_log_dir()
            .map_err(|err| AppError::message(err.to_string()))?;

        let download_dir = downloads_root.join("PDM");
        std::fs::create_dir_all(&download_dir)?;
        std::fs::create_dir_all(&data_dir)?;
        std::fs::create_dir_all(&log_dir)?;

        Ok(Self {
            database: data_dir.join("pdm.db"),
            download_dir,
            log_dir,
        })
    }
}
