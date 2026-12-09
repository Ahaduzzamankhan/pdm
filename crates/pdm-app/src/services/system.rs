//! OS integration: open a file with its default app, reveal it in the file
//! manager. Spawned child processes are never waited on.

use std::path::{Path, PathBuf};

use crate::error::AppError;

pub fn reveal(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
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
}

pub fn open_path(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
}

/// Open the folder containing `destination`, selecting the file when it exists.
pub fn reveal_download(destination: &Path) -> Result<(), AppError> {
    if destination.exists() {
        reveal(destination)
    } else {
        let directory = destination.parent().unwrap_or(Path::new("."));
        reveal(directory)
    }
}

pub fn open_download_file(destination: &Path) -> Result<(), AppError> {
    if !destination.exists() {
        return Err(AppError::Invalid(
            "The file is not on disk yet. Resume the download first.".to_string(),
        ));
    }
    open_path(destination)
}

pub fn reveal_directory(path: &str) -> Result<(), AppError> {
    let directory = PathBuf::from(path);
    if !directory.is_absolute() {
        return Err(AppError::Invalid("Path must be absolute".to_string()));
    }
    reveal(&directory)
}
