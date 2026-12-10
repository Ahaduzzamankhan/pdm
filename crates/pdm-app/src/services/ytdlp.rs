//! yt-dlp integration: the official standalone binary is downloaded on
//! first use into `<app-data>/tools/` (keeps the installer small) and then
//! invoked as a subprocess for metadata probing and downloads. ffmpeg is
//! used from PATH / tools when yt-dlp needs it for merging or audio
//! extraction; without it, single-file formats still work.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::AsyncWriteExt as _;

use crate::error::AppError;
use crate::models::VideoProbeDto;

pub fn binary_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else {
        "yt-dlp_linux"
    }
}

pub fn tools_dir() -> Option<PathBuf> {
    crate::services::paths::AppPaths::resolve()
        .ok()
        .and_then(|paths| paths.database.parent().map(|dir| dir.join("tools")))
}

pub fn binary_path() -> Option<PathBuf> {
    let path = tools_dir()?.join(binary_name());
    path.is_file().then_some(path)
}

/// Return the yt-dlp binary path, downloading the official standalone
/// build on first use.
pub async fn ensure_ytdlp() -> Result<PathBuf, AppError> {
    if let Some(path) = binary_path() {
        return Ok(path);
    }
    let dir = tools_dir().ok_or_else(|| {
        AppError::Invalid("could not determine the application data folder".to_string())
    })?;
    tokio::fs::create_dir_all(&dir).await?;
    let dest = dir.join(binary_name());
    let url = format!(
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/{}",
        binary_name()
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|err| AppError::Message(format!("yt-dlp download failed: {err}")))?;
    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|err| AppError::Message(format!("yt-dlp download failed: {err}")))?;
    if !response.status().is_success() {
        return Err(AppError::Message(format!(
            "yt-dlp download failed: HTTP {}",
            response.status()
        )));
    }
    let temp = dir.join(".yt-dlp.tmp");
    {
        let mut file = tokio::fs::File::create(&temp).await?;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| AppError::Message(format!("yt-dlp download failed: {err}")))?
        {
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
    }
    let _ = tokio::fs::remove_file(&dest).await;
    tokio::fs::rename(&temp, &dest).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).await;
    }
    Ok(dest)
}

#[derive(Deserialize)]
struct RawProbe {
    title: String,
    duration: Option<f64>,
}

pub async fn probe_video(url: &str) -> Result<VideoProbeDto, AppError> {
    let exe = ensure_ytdlp().await?;
    let output = tokio::time::timeout(
        Duration::from_secs(180),
        tokio::process::Command::new(&exe)
            .args(["--dump-json", "--no-playlist", url])
            .output(),
    )
    .await
    .map_err(|_| AppError::Message("yt-dlp probe timed out".to_string()))?
    .map_err(|err| AppError::Message(format!("failed to run yt-dlp: {err}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let last = detail
            .lines()
            .filter(|line| !line.trim().is_empty())
            .next_back()
            .unwrap_or("unknown error");
        return Err(AppError::Message(format!(
            "yt-dlp could not read this URL: {last}"
        )));
    }
    let raw: RawProbe = serde_json::from_slice(&output.stdout)
        .map_err(|err| AppError::Message(format!("bad yt-dlp output: {err}")))?;
    Ok(VideoProbeDto {
        title: raw.title,
        duration: raw.duration.map(|value| value as i64),
    })
}
