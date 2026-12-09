//! Filesystem locations used by the application.
//!
//! The data-directory identity (`app.pdm.desktop`) is preserved from the
//! Tauri build so an existing `pdm.db` is picked up in place.

use std::path::PathBuf;

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub download_dir: PathBuf,
    pub database: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, AppError> {
        let data_dir = app_data_dir()?;
        let downloads_root = downloads_dir()?;
        let log_dir = data_dir.join("logs");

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

fn app_data_dir() -> Result<PathBuf, AppError> {
    #[cfg(windows)]
    {
        if let Some(roaming) = std::env::var_os("APPDATA") {
            return Ok(PathBuf::from(roaming).join("app.pdm.desktop"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home)
                .join("Library/Application Support/app.pdm.desktop"));
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg).join("app.pdm.desktop"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home).join(".local/share/app.pdm.desktop"));
        }
    }
    Err(AppError::message(
        "could not determine the application data directory",
    ))
}

fn downloads_dir() -> Result<PathBuf, AppError> {
    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return Ok(PathBuf::from(profile).join("Downloads"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home).join("Downloads"));
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg));
        }
        if let Some(home) = std::env::var_os("HOME") {
            // Best-effort: many desktops expose ~/Downloads; fall back to it.
            return Ok(PathBuf::from(home).join("Downloads"));
        }
    }
    Err(AppError::message(
        "could not determine the downloads directory",
    ))
}
