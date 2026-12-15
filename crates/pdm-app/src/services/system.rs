//! OS integration: open a file with its default app, reveal it in the file
//! manager. Spawned child processes are never waited on.

use std::path::{Path, PathBuf};

use crate::error::AppError;

/// Shell commands resolve a relative path against the process working
/// directory, which is not the folder the user expects. Always hand the
/// shell an absolute path.
fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    }
}

pub fn reveal(path: &Path) -> Result<(), AppError> {
    let path = absolute(path);
    let path = path.as_path();
    #[cfg(windows)]
    {
        // Pass the switch and the path as separate arguments. Embedding
        // quotes in one argument makes Explorer ignore /select on some
        // systems and open its default folder (often Desktop) instead.
        std::process::Command::new("explorer.exe")
            .arg("/select,")
            .arg(path)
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
    let path = absolute(path);
    let path = path.as_path();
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

/// Open a URL in the user's default browser. Returns once the launcher
/// process is spawned; the browser itself is not waited on.
pub fn open_url(url: &str) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(AppError::from)
    }
}

/// Open the folder containing `destination`, selecting the file when it exists.
pub fn reveal_download(destination: &Path) -> Result<(), AppError> {
    let destination = absolute(destination);
    if destination.exists() {
        reveal(&destination)
    } else if let Some(directory) = destination.parent().filter(|dir| dir.is_dir()) {
        reveal(directory)
    } else {
        Err(AppError::Invalid(format!(
            "The file is not on disk: {}",
            destination.display()
        )))
    }
}

pub fn open_download_file(destination: &Path) -> Result<(), AppError> {
    let destination = absolute(destination);
    if !destination.exists() {
        return Err(AppError::Invalid(
            "The file is not on disk yet. Resume the download first.".to_string(),
        ));
    }
    open_path(&destination)
}

pub fn reveal_directory(path: &str) -> Result<(), AppError> {
    let directory = PathBuf::from(path);
    if !directory.is_absolute() {
        return Err(AppError::Invalid("Path must be absolute".to_string()));
    }
    reveal(&directory)
}
