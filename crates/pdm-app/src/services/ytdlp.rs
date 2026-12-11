//! yt-dlp integration: the official standalone binary is downloaded on
//! first use into `<app-data>/tools/` (keeps the installer small) and then
//! invoked as a subprocess for metadata probing and downloads. ffmpeg is
//! provisioned the same way when it is missing (yt-dlp needs it to merge
//! separate video/audio streams); an ffmpeg already on PATH is used as-is.
//! All subprocesses run with CREATE_NO_WINDOW on Windows so no CMD window
//! flashes on screen.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use tokio::io::AsyncWriteExt as _;
use tracing::warn;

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

/// tokio Command with no console window on Windows (yt-dlp/ffmpeg are
/// console programs; without CREATE_NO_WINDOW a CMD window appears).
pub fn quiet_command(exe: &Path) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut cmd = tokio::process::Command::new(exe);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd
    }
    #[cfg(not(windows))]
    {
        tokio::process::Command::new(exe)
    }
}

fn quiet_std_command(program: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new(program);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(program)
    }
}

async fn download_to_file(url: &str, dest: &Path) -> Result<(), AppError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|err| AppError::Message(format!("download failed: {err}")))?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|err| AppError::Message(format!("download failed: {err}")))?;
    if !response.status().is_success() {
        return Err(AppError::Message(format!(
            "download failed: HTTP {}",
            response.status()
        )));
    }
    let mut file = tokio::fs::File::create(dest).await?;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| AppError::Message(format!("download failed: {err}")))?
    {
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}

static YTDLP_LAST_FAILURE: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn ytdlp_failure_cell() -> &'static std::sync::Mutex<Option<std::time::Instant>> {
    YTDLP_LAST_FAILURE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Return the yt-dlp binary path, downloading the official standalone
/// build on first use. Failed downloads back off for 2 minutes so a
/// stalling connection cannot make every probe spin again from zero.
pub async fn ensure_ytdlp() -> Result<PathBuf, AppError> {
    if let Some(path) = binary_path() {
        return Ok(path);
    }
    if let Ok(slot) = ytdlp_failure_cell().lock()
        && let Some(failed_at) = *slot
        && failed_at.elapsed() < Duration::from_secs(120)
    {
        return Err(AppError::Message(
            "video engine download failed recently — check your connection and try again in a bit"
                .to_string(),
        ));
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
    let temp = dir.join(".yt-dlp.tmp");
    if let Err(err) = download_to_file(&url, &temp).await {
        if let Ok(mut slot) = ytdlp_failure_cell().lock() {
            *slot = Some(std::time::Instant::now());
        }
        return Err(err);
    }
    if let Ok(mut slot) = ytdlp_failure_cell().lock() {
        *slot = None;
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

fn ffmpeg_binary_name() -> &'static str {
    if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }
}

fn ffprobe_binary_name() -> &'static str {
    if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    }
}

fn ffmpeg_archive_urls() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
            "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
        ]
    } else if cfg!(target_os = "macos") {
        &["https://evermeet.cx/ffmpeg/getrelease/zip"]
    } else {
        &[]
    }
}

pub fn ffmpeg_on_path() -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(ffmpeg_binary_name()).is_file())
}

/// True when a usable ffmpeg is already available (provisioned in the
/// tools dir or on PATH) without downloading anything.
pub fn ffmpeg_ready() -> bool {
    if ffmpeg_on_path() {
        return true;
    }
    match tools_dir() {
        Some(dir) => dir.join(ffmpeg_binary_name()).is_file(),
        None => false,
    }
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().is_some_and(|file| file == name) {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(windows)]
fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Extract a zip archive. Windows uses the system bsdtar when it exists and
/// falls back to PowerShell `Expand-Archive`; a GNU tar from PATH cannot
/// read zip files, which used to leave ffmpeg unprovisioned.
fn extract_zip_archive(archive: &Path, out_dir: &Path) -> bool {
    #[cfg(windows)]
    {
        let system_tar = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("tar.exe"))
            .filter(|path| path.is_file());
        if let Some(tar) = system_tar {
            let status = quiet_std_command(&tar.display().to_string())
                .args([
                    "-xf",
                    &archive.display().to_string(),
                    "-C",
                    &out_dir.display().to_string(),
                ])
                .status();
            if matches!(status, Ok(status) if status.success()) {
                return true;
            }
        }
        let script = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            ps_quote(&archive.display().to_string()),
            ps_quote(&out_dir.display().to_string())
        );
        let status = quiet_std_command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status();
        matches!(status, Ok(status) if status.success())
    }
    #[cfg(not(windows))]
    {
        let status = quiet_std_command("tar")
            .args([
                "-xf",
                &archive.display().to_string(),
                "-C",
                &out_dir.display().to_string(),
            ])
            .status();
        matches!(status, Ok(status) if status.success())
    }
}

/// Directory to pass to yt-dlp as `--ffmpeg-location`, provisioning a
/// static ffmpeg build into the tools dir on first use when ffmpeg is
/// neither in the tools dir nor on PATH. Returns None when yt-dlp can use
/// a PATH ffmpeg, or when provisioning is unavailable/failed (the format
/// fallback chain still applies then).
pub async fn ensure_ffmpeg_location() -> Option<PathBuf> {
    let dir = tools_dir()?;
    if dir.join(ffmpeg_binary_name()).is_file() {
        return Some(dir);
    }
    if ffmpeg_on_path() {
        return None;
    }
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let mut provisioned = false;
    for url in ffmpeg_archive_urls() {
        let ok = async {
            let archive = dir.join(".ffmpeg-archive.zip");
            download_to_file(url, &archive).await.ok()?;
            let extract_dir = dir.join(".ffmpeg-extract");
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            tokio::fs::create_dir_all(&extract_dir).await.ok()?;
            let ffmpeg = if extract_zip_archive(&archive, &extract_dir) {
                find_file(&extract_dir, ffmpeg_binary_name())
            } else {
                None
            };
            let _ = tokio::fs::remove_file(&archive).await;
            let ffmpeg = ffmpeg?;
            tokio::fs::copy(&ffmpeg, dir.join(ffmpeg_binary_name()))
                .await
                .ok()?;
            if let Some(probe) = find_file(&extract_dir, ffprobe_binary_name()) {
                let _ = tokio::fs::copy(&probe, dir.join(ffprobe_binary_name())).await;
            }
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            #[cfg(windows)]
            {
                // A half-extracted binary must not be trusted: yt-dlp would
                // fail to merge and leave separate video/audio fragments.
                let status =
                    quiet_std_command(&dir.join(ffmpeg_binary_name()).display().to_string())
                        .arg("-version")
                        .status();
                if !matches!(status, Ok(status) if status.success()) {
                    let _ = tokio::fs::remove_file(dir.join(ffmpeg_binary_name())).await;
                    let _ = tokio::fs::remove_file(dir.join(ffprobe_binary_name())).await;
                    return None;
                }
            }
            Some(())
        }
        .await;
        if ok.is_some() {
            provisioned = true;
            break;
        }
        warn!(
            url,
            "ffmpeg provisioning attempt failed; trying next source"
        );
        let _ = tokio::fs::remove_file(dir.join(".ffmpeg-archive.zip")).await;
        let _ = tokio::fs::remove_dir_all(dir.join(".ffmpeg-extract")).await;
    }
    if !provisioned {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(
            dir.join(ffmpeg_binary_name()),
            std::fs::Permissions::from_mode(0o755),
        )
        .await;
    }
    Some(dir)
}

#[derive(Deserialize)]
struct RawProbe {
    title: String,
    duration: Option<f64>,
}

pub async fn probe_video(url: &str) -> Result<VideoProbeDto, AppError> {
    // Bounded end to end: preparing the binary (first-run download) and
    // the probe itself each get 60s — "probing" can never spin for minutes.
    let exe = match tokio::time::timeout(Duration::from_secs(60), ensure_ytdlp()).await {
        Ok(Ok(path)) => path,
        Ok(Err(err)) => return Err(err),
        Err(_) => {
            return Err(AppError::Message(
                "timed out preparing the video engine (check your connection, then try again)"
                    .to_string(),
            ));
        }
    };
    let output = tokio::time::timeout(
        Duration::from_secs(60),
        quiet_command(&exe)
            .args([
                "--dump-json",
                "--no-playlist",
                "--socket-timeout",
                "15",
                "--retries",
                "2",
                "--extractor-retries",
                "2",
                "--js-runtimes",
                "deno",
                "--js-runtimes",
                "node",
                url,
            ])
            .output(),
    )
    .await
    .map_err(|_| {
        AppError::Message("yt-dlp probe timed out (YouTube took too long — try again)".to_string())
    })?
    .map_err(|err| AppError::Message(format!("failed to run yt-dlp: {err}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let last = detail
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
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
