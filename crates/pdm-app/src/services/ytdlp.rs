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
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    filesize: Option<u64>,
    #[serde(default)]
    filesize_approx: Option<u64>,
    #[serde(default)]
    formats: Vec<RawFormat>,
}

#[derive(Deserialize)]
struct RawFormat {
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    vcodec: Option<String>,
    #[serde(default)]
    acodec: Option<String>,
    #[serde(default)]
    filesize: Option<u64>,
    #[serde(default)]
    filesize_approx: Option<u64>,
}

impl RawFormat {
    fn size(&self) -> Option<u64> {
        self.filesize.or(self.filesize_approx)
    }

    fn has_video(&self) -> bool {
        self.vcodec
            .as_deref()
            .is_some_and(|codec| !codec.is_empty() && codec != "none")
    }

    fn has_audio(&self) -> bool {
        self.acodec
            .as_deref()
            .is_some_and(|codec| !codec.is_empty() && codec != "none")
    }
}

/// Highest video height and best-effort total size for the default
/// `bv*+ba/b` selection. YouTube reports sizes per stream, so a merged
/// video needs both the best video-only stream and the best audio-only
/// stream to get close to the real file size.
fn probe_quality(raw: &RawProbe) -> (Option<u32>, Option<u64>) {
    let mut max_height = raw.height;
    let mut best_video: Option<(u32, u64)> = None;
    let mut best_audio: Option<u64> = None;
    let mut best_combined: Option<(u32, u64)> = None;
    for format in &raw.formats {
        if let Some(height) = format.height {
            max_height = Some(max_height.map_or(height, |current| current.max(height)));
        }
        let Some(size) = format.size() else {
            continue;
        };
        if format.has_video() && format.has_audio() {
            let height = format.height.unwrap_or(0);
            if best_combined.is_none_or(|(current, _)| height >= current) {
                best_combined = Some((height, size));
            }
        } else if format.has_video() {
            let height = format.height.unwrap_or(0);
            if best_video.is_none_or(|(current, _)| height >= current) {
                best_video = Some((height, size));
            }
        } else if format.has_audio() {
            best_audio = Some(best_audio.map_or(size, |current| current.max(size)));
        }
    }
    let size = match (best_video, best_audio) {
        (Some((_, video)), Some(audio)) => Some(video.saturating_add(audio)),
        (Some((_, video)), None) => Some(video),
        _ => raw
            .filesize
            .or(raw.filesize_approx)
            .or(best_combined.map(|(_, size)| size)),
    };
    (max_height.filter(|height| *height > 0), size)
}

fn deno_binary_name() -> &'static str {
    if cfg!(windows) { "deno.exe" } else { "deno" }
}

fn deno_archive_url() -> &'static str {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-pc-windows-msvc.zip"
        } else {
            "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip"
        } else {
            "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-apple-darwin.zip"
        }
    } else if cfg!(target_arch = "aarch64") {
        "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-unknown-linux-gnu.zip"
    } else {
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip"
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// The `--js-runtimes` value yt-dlp should use. YouTube needs a JavaScript
/// runtime to solve the player challenges; without one yt-dlp only sees a
/// reduced format list (often nothing above 720p) and downloads can fail.
/// The bundled Deno wins, then a PATH Deno, then a PATH Node.
pub fn js_runtime_arg() -> Option<String> {
    if let Some(dir) = tools_dir() {
        let deno = dir.join(deno_binary_name());
        if deno.is_file() {
            return Some(format!("deno:{}", deno.display()));
        }
    }
    if find_on_path(deno_binary_name()).is_some() {
        return Some("deno".to_string());
    }
    let node = if cfg!(windows) { "node.exe" } else { "node" };
    find_on_path(node).map(|_| "node".to_string())
}

static DENO_LAST_FAILURE: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn deno_failure_cell() -> &'static std::sync::Mutex<Option<std::time::Instant>> {
    DENO_LAST_FAILURE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Return a usable JS runtime for yt-dlp, provisioning a standalone Deno
/// build into the tools dir when neither Deno nor Node is available.
/// Best effort: callers keep working without a runtime, just with fewer
/// formats available.
pub async fn ensure_js_runtime() -> Option<String> {
    if let Some(runtime) = js_runtime_arg() {
        return Some(runtime);
    }
    if let Ok(slot) = deno_failure_cell().lock()
        && let Some(failed_at) = *slot
        && failed_at.elapsed() < Duration::from_secs(300)
    {
        return None;
    }
    let dir = tools_dir()?;
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let archive = dir.join(".deno-archive.zip");
    let extract_dir = dir.join(".deno-extract");
    let downloaded = download_to_file(deno_archive_url(), &archive).await.is_ok();
    let installed = if downloaded {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        tokio::fs::create_dir_all(&extract_dir).await.ok()?;
        let found = if extract_zip_archive(&archive, &extract_dir) {
            find_file(&extract_dir, deno_binary_name())
        } else {
            None
        };
        let _ = tokio::fs::remove_file(&archive).await;
        let result = match found {
            Some(binary) => {
                let target = dir.join(deno_binary_name());
                let copied = tokio::fs::copy(&binary, &target).await.is_ok();
                if copied {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = tokio::fs::set_permissions(
                            &target,
                            std::fs::Permissions::from_mode(0o755),
                        )
                        .await;
                    }
                    let status = quiet_std_command(&target.display().to_string())
                        .arg("--version")
                        .status();
                    matches!(status, Ok(status) if status.success())
                } else {
                    false
                }
            }
            None => false,
        };
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        result
    } else {
        false
    };
    if installed {
        if let Ok(mut slot) = deno_failure_cell().lock() {
            *slot = None;
        }
        return js_runtime_arg();
    }
    if let Ok(mut slot) = deno_failure_cell().lock() {
        *slot = Some(std::time::Instant::now());
    }
    let _ = tokio::fs::remove_file(dir.join(deno_binary_name())).await;
    None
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
    // Up to two minutes on the first probe: Deno may be provisioned here
    // too, which is what unlocks the full YouTube format list.
    let runtime = tokio::time::timeout(Duration::from_secs(90), ensure_js_runtime())
        .await
        .ok()
        .flatten();
    let mut command = quiet_command(&exe);
    command.args([
        "--dump-json",
        "--no-playlist",
        "--socket-timeout",
        "15",
        "--retries",
        "2",
        "--extractor-retries",
        "2",
        "-f",
        "bv*+ba/b",
    ]);
    if let Some(runtime) = &runtime {
        command.args(["--js-runtimes", runtime]);
    }
    let output = tokio::time::timeout(Duration::from_secs(90), command.arg(url).output())
        .await
        .map_err(|_| {
            AppError::Message(
                "yt-dlp probe timed out (YouTube took too long — try again)".to_string(),
            )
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
    let (max_height, size_bytes) = probe_quality(&raw);
    Ok(VideoProbeDto {
        title: raw.title,
        duration: raw.duration.map(|value| value as i64),
        max_height,
        size_bytes,
    })
}
