//! yt-dlp integration: standalone binary auto-downloaded to tools dir on
//! first use; ffmpeg likewise when missing. Subprocesses run
//! CREATE_NO_WINDOW on Windows.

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

/// Cap for provisioned tool downloads (binaries, archives).
const MAX_TOOL_BYTES: u64 = 512 * 1024 * 1024;

async fn download_to_file(url: &str, dest: &Path) -> Result<(), AppError> {
    download_to_file_capped(url, dest, MAX_TOOL_BYTES).await
}

async fn download_to_file_capped(url: &str, dest: &Path, max_bytes: u64) -> Result<(), AppError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .redirect(pdm_network::redirect_policy(10))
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
    if let Some(len) = response.content_length()
        && len > max_bytes
    {
        return Err(AppError::Message(
            "download failed: file exceeds size limit".to_string(),
        ));
    }
    let _ = tokio::fs::remove_file(dest).await;
    let mut file = tokio::fs::File::create_new(dest).await?;
    let mut written: u64 = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| AppError::Message(format!("download failed: {err}")))?
    {
        written += chunk.len() as u64;
        if written > max_bytes {
            drop(file);
            let _ = tokio::fs::remove_file(dest).await;
            return Err(AppError::Message(
                "download failed: file exceeds size limit".to_string(),
            ));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}

/// Expected hash for `name` in SHA2-256SUMS text, if listed.
fn parse_sha256_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        if file.trim_start_matches('*') == name
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            Some(hash.to_ascii_lowercase())
        } else {
            None
        }
    })
}

/// Streaming SHA-256 of a file as lowercase hex.
async fn sha256_file_hex(path: &Path) -> Result<String, AppError> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncReadExt as _;

    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

static YTDLP_LAST_FAILURE: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn ytdlp_failure_cell() -> &'static std::sync::Mutex<Option<std::time::Instant>> {
    YTDLP_LAST_FAILURE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Return yt-dlp path, downloading official standalone on first use;
/// failures back off 2 minutes between retries.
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
    let sums_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
    let sums_dest = dir.join(".yt-dlp-sums.tmp");
    if let Err(err) = download_to_file(sums_url, &sums_dest).await {
        if let Ok(mut slot) = ytdlp_failure_cell().lock() {
            *slot = Some(std::time::Instant::now());
        }
        return Err(err);
    }
    let sums_text = tokio::fs::read_to_string(&sums_dest)
        .await
        .unwrap_or_default();
    let _ = tokio::fs::remove_file(&sums_dest).await;
    let Some(expected) = parse_sha256_sums(&sums_text, binary_name()) else {
        if let Ok(mut slot) = ytdlp_failure_cell().lock() {
            *slot = Some(std::time::Instant::now());
        }
        return Err(AppError::Message(
            "yt-dlp checksum could not be verified".to_string(),
        ));
    };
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
    let actual = sha256_file_hex(&temp).await.unwrap_or_default();
    if actual != expected {
        let _ = tokio::fs::remove_file(&temp).await;
        if let Ok(mut slot) = ytdlp_failure_cell().lock() {
            *slot = Some(std::time::Instant::now());
        }
        return Err(AppError::Message(
            "yt-dlp download failed integrity check".to_string(),
        ));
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
    } else if cfg!(target_os = "linux") {
        match std::env::consts::ARCH {
            "aarch64" => {
                &["https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-arm64-static.tar.xz"]
            }
            _ => &["https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz"],
        }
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
fn system_tar() -> Option<PathBuf> {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("tar.exe"))
        .filter(|path| path.is_file())
}

/// Extract zip after listing members; unsafe members abort extraction.
fn extract_zip_archive(archive: &Path, out_dir: &Path) -> bool {
    #[cfg(windows)]
    {
        let Some(tar) = system_tar() else {
            return false;
        };
        let listing = quiet_std_command(&tar.display().to_string())
            .args(["-tf", &archive.display().to_string()])
            .output();
        let safe = matches!(listing, Ok(out) if out.status.success()
        && crate::services::session::archive_listing_is_safe(
            &String::from_utf8_lossy(&out.stdout)
        ));
        if !safe {
            return false;
        }
        let verbose = quiet_std_command(&tar.display().to_string())
            .args(["-tvf", &archive.display().to_string()])
            .output();
        let links_safe = matches!(verbose, Ok(out) if out.status.success()
        && !crate::services::session::archive_listing_has_links(
            &String::from_utf8_lossy(&out.stdout)
        ));
        if !links_safe {
            return false;
        }
        let status = quiet_std_command(&tar.display().to_string())
            .args([
                "-xf",
                &archive.display().to_string(),
                "-C",
                &out_dir.display().to_string(),
            ])
            .status();
        matches!(status, Ok(status) if status.success())
    }
    #[cfg(not(windows))]
    {
        let listing = quiet_std_command("tar")
            .args(["-tf", &archive.display().to_string()])
            .output();
        let safe = matches!(listing, Ok(out) if out.status.success()
        && crate::services::session::archive_listing_is_safe(
            &String::from_utf8_lossy(&out.stdout)
        ));
        if !safe {
            return false;
        }
        let verbose = quiet_std_command("tar")
            .args(["-tvf", &archive.display().to_string()])
            .output();
        let links_safe = matches!(verbose, Ok(out) if out.status.success()
        && !crate::services::session::archive_listing_has_links(
            &String::from_utf8_lossy(&out.stdout)
        ));
        if !links_safe {
            return false;
        }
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

/// `--ffmpeg-location` dir: provision static ffmpeg into tools dir when
/// missing from tools/PATH; None lets yt-dlp use PATH ffmpeg.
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

/// Highest height + best-effort total size for default bv*+ba/b; merged
/// size needs best video-only plus best audio-only streams.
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

/// `--js-runtimes` choice: YouTube needs JS runtime for player
/// challenges; without one formats shrink (often ≤720p). Bundled Deno,
/// then PATH Deno/Node.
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

/// Return usable JS runtime, provisioning standalone Deno into tools dir
/// when Deno/Node missing; best-effort without it.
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
    // Bounded end-to-end: binary preparation and probe each get 60s;
    // probing never spins minutes.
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
    // Up to two minutes first probe: Deno may provision here, unlocking
    // full YouTube format list.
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
    let output = tokio::time::timeout(Duration::from_secs(90), command.args(["--", url]).output())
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

#[cfg(test)]
mod tests {
    use super::{download_to_file_capped, parse_sha256_sums};

    #[test]
    fn parses_sha256_sums_entries() {
        let hash = "A".repeat(64);
        let text = format!("{hash}  yt-dlp.exe\n{hash}  other.bin\n");
        assert_eq!(
            parse_sha256_sums(&text, "yt-dlp.exe").as_deref(),
            Some("a".repeat(64).as_str())
        );
        assert_eq!(parse_sha256_sums(&text, "missing.bin"), None);
        let starred = format!("{hash} *yt-dlp\n");
        assert!(parse_sha256_sums(&starred, "yt-dlp").is_some());
    }

    #[tokio::test]
    async fn download_cap_rejects_oversized_body() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0u8; 1024];
                let _ = socket.read(&mut request).await;
                let body = vec![b'x'; 4096];
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.flush().await;
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("tool.bin");
        let url = format!("http://{addr}/tool");
        let result = download_to_file_capped(&url, &dest, 1024).await;
        assert!(result.is_err());
        assert!(!dest.exists());
        let _ = server.await;
    }
}
