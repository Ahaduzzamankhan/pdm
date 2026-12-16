//! Queue manager: admission delegated to `download_engine::Scheduler`;
//! this module picks candidates and hands them to engine.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use download_engine::resume::{file_name_of, sanitize_file_name};
use download_engine::{
    DownloadSpec, QueueCandidate, ResumeRecord, SegmentState, part_path, unique_destination,
};
use serde::Deserialize;
use tracing::warn;
use url::Url;

use crate::database::downloads::{NewDownload, SegmentRow};
use crate::database::{categories, downloads as repo, queue as queue_repo};
use crate::error::AppError;
use crate::models::DownloadDto;
use crate::services::session::{AppSession, now_iso};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadRequest {
    pub url: String,
    pub file_name: Option<String>,
    pub directory: Option<String>,
    pub category_id: Option<i64>,
    pub connections: Option<u32>,
    /// RFC 3339 timestamp. When set, the download waits in the queue.
    pub scheduled_at: Option<String>,
    /// `false` adds the download in a paused state.
    pub start_immediately: Option<bool>,
    /// Additional mirror URLs serving the same file.
    pub mirrors: Option<Vec<String>>,
    /// Extra request headers (Cookie/Referer captured by the browser
    /// extension), applied to probes and segment requests.
    pub headers: Option<Vec<(String, String)>>,
    /// Per-download speed limit in bytes/sec (in addition to the global one).
    pub speed_limit: Option<u64>,
    /// Profile name chosen in the add dialog. `None` = match by host.
    pub profile: Option<String>,
    /// Browser partial file (`.crdownload`/`.part`) to resume from.
    pub partial_path: Option<String>,
    pub partial_bytes: Option<u64>,
}

/// Shared-session `create`; streams/video pages go to yt-dlp, not files.
pub async fn create_or_video(
    session: &Arc<AppSession>,
    request: AddDownloadRequest,
) -> Result<DownloadDto, AppError> {
    if crate::media::classify(&request.url).uses_media_pipeline() {
        let title = request
            .file_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| crate::media::title_from_url(&request.url));
        return download_video(session, &request.url, crate::media::DEFAULT_FORMAT, &title).await;
    }
    create(session, request).await
}

/// Validate, probe and persist a new download, then hand it to the queue.
pub async fn create(
    session: &AppSession,
    request: AddDownloadRequest,
) -> Result<DownloadDto, AppError> {
    let url = request.url.trim().to_string();
    let parsed =
        Url::parse(&url).map_err(|_| AppError::Invalid("Enter a valid URL".to_string()))?;
    let http = matches!(parsed.scheme(), "http" | "https");
    if !matches!(
        parsed.scheme(),
        "http" | "https" | "ftp" | "ftps" | "sftp" | "magnet" | "torrent" | "file"
    ) {
        return Err(AppError::Invalid(format!(
            "The {} scheme is not supported",
            parsed.scheme()
        )));
    }
    if parsed.scheme() == "file" {
        if parsed.path().to_ascii_lowercase().ends_with(".torrent") {
            // Local torrent metadata; the adapter reads the file.
        } else {
            return Err(AppError::Invalid(
                "Only .torrent files can be added from disk".to_string(),
            ));
        }
    } else if parsed.scheme() != "magnet" && parsed.host_str().map(str::is_empty).unwrap_or(true) {
        return Err(AppError::Invalid("The URL is missing a host".to_string()));
    }
    if let Some(scheduled) = request.scheduled_at.as_deref()
        && chrono::DateTime::parse_from_rfc3339(scheduled).is_err()
    {
        return Err(AppError::Invalid(
            "The schedule time could not be understood".to_string(),
        ));
    }

    let settings = session.settings_snapshot().await;
    // Probe with the caller's headers (browser captures carry cookies for
    // login-walled links); the internal source marker is never sent out.
    let probe_headers: Vec<(String, String)> = request
        .headers
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("X-PDM-Source"))
        .collect();
    let (file_name_hint, final_url, total_bytes, etag, last_modified, supports_ranges) = if http {
        let probe = session
            .engine
            .probe_with_headers(&url, &probe_headers)
            .await?;
        (
            probe.file_name,
            probe.final_url,
            probe.total_bytes,
            probe.etag,
            probe.last_modified,
            probe.supports_ranges,
        )
    } else {
        // Non-HTTP resources are inspected through their protocol adapter.
        let info = session
            .engine
            .inspect_with_adapter(&url, &probe_headers)
            .await?;
        (
            info.file_name,
            info.final_url,
            info.total_bytes,
            info.etag,
            info.last_modified,
            info.capabilities.ranges,
        )
    };

    let mut directory = request
        .directory
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    if directory.is_none()
        && let Some(category_id) = request.category_id
        && let Some(category) = categories::get(&session.db, category_id).await?
    {
        directory = category.directory.map(PathBuf::from);
    }
    let mut directory = directory.unwrap_or_else(|| PathBuf::from(&settings.download_directory));
    if !directory.is_absolute() {
        return Err(AppError::Invalid(
            "The destination folder must be an absolute path".to_string(),
        ));
    }

    let requested_name = request
        .file_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let mut file_name = match requested_name {
        // Callers (browser extension) may pass a full local path such as
        // C:\Users\...\Downloads\file.exe; only the final component is a name.
        Some(name) => {
            let base = name
                .rsplit(['\\', '/'])
                .find(|part| !part.is_empty())
                .unwrap_or(name);
            sanitize_file_name(strip_partial_suffix(base))
        }
        None => sanitize_file_name(&file_name_hint),
    };

    // Download rules are plain JSON in one settings key (no migration);
    // explicit caller choices win, first match decides rest.
    let rules = crate::rules::RuleSet::parse(&settings.download_rules).unwrap_or_default();
    let mut rule_category: Option<String> = None;
    let mut rule_applied: Option<crate::rules::RuleOutcome> = None;
    if let Some(outcome) = rules.first_match(&final_url, &file_name) {
        if requested_name.is_none()
            && let Some(name) = outcome.file_name.clone()
        {
            file_name = sanitize_file_name(&name);
        }
        let explicit_directory = request
            .directory
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if !explicit_directory && let Some(folder) = outcome.folder.clone() {
            directory = if folder.is_absolute() {
                folder
            } else {
                PathBuf::from(&settings.download_directory).join(folder)
            };
        }
        rule_category = outcome.category.clone();
        rule_applied = Some(outcome);
    }

    // Profiles (Settings → Profiles): the first host match wins. Explicit
    // request values and rules still win over a profile.
    let profile_book =
        crate::profiles::ProfileBook::parse(&settings.download_profiles).unwrap_or_default();
    // A profile picked in the add dialog wins over host matching.
    let profile = request
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .and_then(|name| {
            profile_book
                .profiles
                .iter()
                .find(|profile| profile.name.eq_ignore_ascii_case(name))
        })
        .or_else(|| profile_book.resolve(&final_url));
    let explicit_directory = request
        .directory
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty());
    if rule_applied.is_none()
        && !explicit_directory
        && let Some(folder) = profile
            .map(|profile| profile.directory.trim())
            .filter(|value| !value.is_empty())
    {
        let folder = PathBuf::from(folder);
        if folder.is_absolute() {
            directory = folder;
        }
    }
    let profile_category = profile
        .map(|profile| profile.category.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if !directory.is_absolute() {
        return Err(AppError::Invalid(
            "The destination folder must be an absolute path".to_string(),
        ));
    }
    std::fs::create_dir_all(&directory)?;

    // Existing files are never overwritten; a free name is chosen instead.
    let destination = unique_destination(&directory, &file_name);
    let destination_string = destination.display().to_string();
    let stored_name = file_name_of(&destination);

    let mut category_id = request.category_id;
    if category_id.is_none()
        && let Some(name) = rule_category.or(profile_category)
    {
        category_id = categories::list(&session.db)
            .await?
            .into_iter()
            .find(|category| category.name.eq_ignore_ascii_case(&name))
            .map(|category| category.id);
    }
    if category_id.is_none() {
        category_id = categories::match_extension(&session.db, &stored_name)
            .await?
            .map(|category| category.id);
    }

    let connections = request
        .connections
        .or_else(|| profile.and_then(|profile| profile.connections))
        .unwrap_or(settings.max_connections)
        .clamp(1, settings.max_connections.max(1));
    let start_now = request.start_immediately.unwrap_or(true);
    let mut mirrors: Vec<String> = request
        .mirrors
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty() && *value != url)
        .collect();
    if mirrors.is_empty() && http {
        // Regional mirrors for well-known distributions: probe them in
        // parallel and keep the fastest few that serve the same file.
        mirrors = probe_suggested_mirrors(session, &url, &probe_headers, total_bytes).await;
    }
    let mirrors_json = serde_json::to_string(&mirrors).unwrap_or_else(|_| "[]".to_string());
    let headers_json = serde_json::to_string(&request.headers.clone().unwrap_or_default())
        .unwrap_or_else(|_| "[]".to_string());
    let id = uuid::Uuid::new_v4().to_string();
    let created_at = now_iso();
    let status = if start_now { "queued" } else { "paused" };

    repo::insert(
        &session.db,
        &NewDownload {
            id: &id,
            url: &url,
            final_url: Some(final_url.as_str()),
            file_name: &stored_name,
            destination: &destination_string,
            category_id,
            total_bytes: total_bytes.map(|value| value as i64),
            etag: etag.as_deref(),
            last_modified: last_modified.as_deref(),
            supports_ranges,
            connections: connections as i64,
            status,
            created_at: &created_at,
            mirrors: &mirrors_json,
            headers: &headers_json,
            speed_limit: request
                .speed_limit
                .filter(|value| *value > 0)
                .or_else(|| profile.and_then(|profile| profile.speed_limit))
                .map(|value| value as i64),
        },
    )
    .await?;

    // Resume browser partial: copy bytes into part file as first segment;
    // engine size/etag verification still guards correctness.
    if let (Some(source), Some(bytes)) = (request.partial_path.as_deref(), request.partial_bytes)
        && bytes > 0
        && let Some(total) = total_bytes
    {
        let source_path = PathBuf::from(source);
        if source_path.is_file()
            && let Ok(_) = tokio::fs::copy(&source_path, part_path(&destination)).await
        {
            let _ = tokio::fs::remove_file(&source_path).await;
            let segment = SegmentRow {
                idx: 0,
                start_byte: 0,
                end_byte: total as i64 - 1,
                downloaded: bytes.min(total) as i64,
            };
            let _ = repo::replace_segments(&session.db, &id, &[segment]).await;
        }
    }

    if start_now {
        queue_repo::enqueue(
            &session.db,
            &id,
            request.scheduled_at.as_deref(),
            &created_at,
        )
        .await?;
        pump(session).await?;
    }

    // Automatic-actions activity log: small JSONL beside database
    // explaining moves/renames in Settings.
    if let Some(outcome) = &rule_applied
        && !outcome.description.is_empty()
        && let Ok(paths) = crate::services::paths::AppPaths::resolve()
        && let Some(dir) = paths.database.parent()
    {
        crate::rules::record_activity(dir, &url, &stored_name, outcome);
    }

    session.emit_queue().await;
    session.dto(&id).await?.ok_or(AppError::NotFound)
}

/// Header marking DB rows owned by the yt-dlp pipeline.
const VIDEO_FORMAT_HEADER: &str = "X-PDM-Video-Format";

fn video_format_of(row: &repo::DownloadRow) -> Option<String> {
    let headers: Vec<(String, String)> = serde_json::from_str(&row.headers).ok()?;
    headers
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(VIDEO_FORMAT_HEADER))
        .map(|(_, format)| format)
}

/// Mark a download completed adopting its finished on-disk file.
async fn adopt_completed(
    session: &AppSession,
    row: &repo::DownloadRow,
    len: u64,
) -> Result<(), AppError> {
    repo::set_progress(&session.db, &row.id, len as i64, Some(len as i64)).await?;
    repo::set_status(&session.db, &row.id, "completed", None).await?;
    repo::mark_completed(&session.db, &row.id, &now_iso()).await?;
    let _ = repo::push_history(&session.db, row, "completed", &now_iso()).await;
    queue_repo::remove(&session.db, &row.id).await?;
    super::send_loaded(session, &session.ui_sender()).await;
    session.emit_queue().await;
    Ok(())
}

/// Hand a queued download to the engine.
async fn launch(session: &AppSession, id: &str) -> Result<(), AppError> {
    let row = repo::get(&session.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    if row.status == "completed" {
        return Err(AppError::Invalid(
            "This download is already complete".to_string(),
        ));
    }
    // Stale runtime from paused/failed attempt must not block new worker
    // owning same id.
    if session.engine.contains(id) {
        session.engine.release(id);
    }

    // Video rows resume through yt-dlp, not the generic engine path.
    if let Some(format) = video_format_of(&row) {
        let dest = PathBuf::from(&row.destination);
        if let Ok(meta) = tokio::fs::metadata(&dest).await
            && meta.is_file()
            && meta.len() > 0
            && media_magic_ok(&dest)
        {
            return adopt_completed(session, &row, meta.len()).await;
        }
        let Some(arc) = session.arc_self() else {
            return Err(AppError::Invalid("session unavailable".to_string()));
        };
        let title = dest
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("video")
            .to_string();
        let dest_dir = dest
            .parent()
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        repo::set_status(&session.db, id, "downloading", None).await?;
        let _ = repo::mark_started(&session.db, id, &now_iso()).await;
        spawn_video_task(&arc, id, &row.url, &format, &title, &dest_dir);
        return Ok(());
    }

    // Rename-at-completion invariant: full-size destination was finished.
    if let Some(total) = row.total_bytes.filter(|value| *value > 0) {
        let dest = PathBuf::from(&row.destination);
        if let Ok(meta) = tokio::fs::metadata(&dest).await
            && meta.is_file()
            && meta.len() == total as u64
        {
            return adopt_completed(session, &row, meta.len()).await;
        }
    }

    let settings = session.settings_snapshot().await;
    let segments = repo::segments(&session.db, id).await?;
    let resume = if segments.is_empty() {
        None
    } else {
        Some(ResumeRecord {
            total_bytes: row.total_bytes.map(|value| value.max(0) as u64),
            etag: row.etag.clone(),
            segments: segments
                .iter()
                .map(|segment| SegmentState {
                    index: segment.idx as u32,
                    start: segment.start_byte.max(0) as u64,
                    end: segment.end_byte.max(0) as u64,
                    downloaded: segment.downloaded.max(0) as u64,
                })
                .collect(),
        })
    };

    // Sockets are shared budget: new download cannot starve running ones,
    // but always gets at least one (no deadlock).
    let requested = (row.connections.max(1) as u32).min(settings.max_connections.max(1));
    let live = session.engine.active_connections();
    let budget = settings.max_total_connections.saturating_sub(live).max(1);
    let connections = requested.min(budget);

    let spec = DownloadSpec {
        id: id.to_string(),
        url: row.url.clone(),
        urls: serde_json::from_str(&row.mirrors).unwrap_or_default(),
        headers: serde_json::from_str::<Vec<(String, String)>>(&row.headers)
            .unwrap_or_default()
            .into_iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("X-PDM-Source")
                    && !name.eq_ignore_ascii_case(VIDEO_FORMAT_HEADER)
            })
            .collect(),
        destination: PathBuf::from(&row.destination),
        connections,
        speed_limit: row
            .speed_limit
            .filter(|value| *value > 0)
            .map(|value| value as u64),
        max_retries: 8,
        resume,
    };

    match session.engine.start(spec).await {
        Ok(snapshot) => {
            repo::set_status(&session.db, id, snapshot.status.as_str(), None).await?;
            repo::mark_started(&session.db, id, &now_iso()).await?;
            queue_repo::remove(&session.db, id).await?;
            Ok(())
        }
        Err(err) => {
            let message = err.to_string();
            warn!(download = %id, error = %message, "could not start download");
            repo::set_status(&session.db, id, "failed", Some(&message)).await?;
            queue_repo::remove(&session.db, id).await?;
            if row.headers.contains("X-PDM-Source") {
                crate::services::native_host::record_capture_failure(
                    id,
                    &row.url,
                    Some(&row.file_name),
                );
            }
            Err(AppError::Engine(err))
        }
    }
}

/// Start as many queued downloads as the scheduler allows.
pub async fn pump(session: &AppSession) -> Result<(), AppError> {
    loop {
        let settings = session.settings_snapshot().await;
        let entries = queue_repo::list(&session.db).await?;
        if entries.is_empty() {
            break;
        }

        let active = session.engine.active_count();
        let now = chrono::Utc::now().timestamp();
        let candidates: Vec<QueueCandidate> = entries
            .iter()
            .map(|entry| QueueCandidate {
                priority: entry.priority as i32,
                scheduled_for: entry
                    .scheduled_at
                    .as_deref()
                    .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                    .map(|value| value.timestamp()),
            })
            .collect();

        let picked = {
            let mut scheduler = session.scheduler.lock().expect("scheduler poisoned");
            scheduler.set_max_concurrent(settings.max_concurrent);
            scheduler.set_running(active);
            scheduler.pick_next(&candidates, now)
        };

        let Some(index) = picked else { break };
        let id = entries[index].download_id.clone();
        // Remove before launching: a failure must not be retried in a loop.
        queue_repo::remove(&session.db, &id).await?;
        if let Err(err) = launch(session, &id).await {
            warn!(download = %id, error = %err, "queued download failed to start");
        }
    }

    session.emit_queue().await;
    Ok(())
}

fn abort_video_task(session: &AppSession, id: &str) {
    if let Some(handle) = session
        .video_tasks
        .lock()
        .expect("video tasks poisoned")
        .remove(id)
    {
        handle.abort();
    }
}

pub async fn pause(session: &AppSession, id: &str) -> Result<(), AppError> {
    abort_video_task(session, id);
    if session.engine.contains(id)
        && let Some(snapshot) = session.engine.snapshot(id)
        && snapshot.status.is_active()
    {
        match session.engine.pause(id).await {
            Ok(_) => {}
            Err(download_engine::EngineError::InvalidTransition { .. }) => {}
            Err(err) => return Err(AppError::Engine(err)),
        }
    }
    queue_repo::remove(&session.db, id).await?;
    repo::set_status(&session.db, id, "paused", None).await?;

    // Persist the exact byte offsets the engine stopped at.
    if let Some(snapshot) = session.engine.snapshot(id) {
        let segments: Vec<SegmentRow> = snapshot
            .segments
            .iter()
            .map(|segment| SegmentRow {
                idx: segment.index as i64,
                start_byte: segment.start as i64,
                end_byte: segment.end as i64,
                downloaded: segment.downloaded as i64,
            })
            .collect();
        repo::set_progress(
            &session.db,
            id,
            snapshot.downloaded_bytes as i64,
            snapshot.total_bytes.map(|value| value as i64),
        )
        .await?;
        repo::replace_segments(&session.db, id, &segments).await?;
    }

    session.emit_queue().await;
    Ok(())
}

pub async fn resume(session: &AppSession, id: &str) -> Result<(), AppError> {
    let row = repo::get(&session.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    if row.status == "completed" {
        return Err(AppError::Invalid(
            "This download is already complete".to_string(),
        ));
    }
    if session.engine.contains(id) {
        if let Some(snapshot) = session.engine.snapshot(id)
            && snapshot.status.is_active()
        {
            return Ok(());
        }
        session.engine.release(id);
    }
    repo::set_status(&session.db, id, "queued", None).await?;
    queue_repo::enqueue(&session.db, id, None, &now_iso()).await?;
    pump(session).await
}

fn strip_partial_suffix(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    for suffix in [".crdownload", ".part", ".download"] {
        if lower.ends_with(suffix) {
            return &name[..name.len() - suffix.len()];
        }
    }
    name
}

/// Regional mirrors for well-known distributions (same path, other hosts).
pub fn suggested_mirrors(url: &str) -> Vec<String> {
    let Ok(parsed) = Url::parse(url) else {
        return Vec::new();
    };
    let bases: &[&str] = match parsed.host_str() {
        Some("releases.ubuntu.com") => &[
            "https://mirrors.edge.kernel.org/ubuntu-releases",
            "https://mirrorservice.org/sites/releases.ubuntu.com",
            "https://ftp2.nluug.nl/os/Linux/distr/ubuntu-releases",
            "https://mirrors.tuna.tsinghua.edu.cn/ubuntu-releases",
        ],
        _ => return Vec::new(),
    };
    let path = parsed.path();
    if path.is_empty() || path == "/" {
        return Vec::new();
    }
    bases.iter().map(|base| format!("{base}{path}")).collect()
}

async fn probe_suggested_mirrors(
    session: &AppSession,
    url: &str,
    headers: &[(String, String)],
    total: Option<u64>,
) -> Vec<String> {
    let candidates = suggested_mirrors(url);
    if candidates.is_empty() {
        return Vec::new();
    }
    // Suggested mirrors are third-party hosts: never send capture secrets.
    let safe_headers: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            ![
                "cookie",
                "referer",
                "authorization",
                "proxy-authorization",
                "x-api-key",
                "x-auth-token",
            ]
            .iter()
            .any(|sensitive| name.eq_ignore_ascii_case(sensitive))
        })
        .cloned()
        .collect();
    let headers: &[(String, String)] = &safe_headers;
    let probes = futures_util::future::join_all(candidates.into_iter().map(|candidate| {
        let headers = headers.to_vec();
        async move {
            let started = Instant::now();
            let result = session
                .engine
                .probe_with_headers(&candidate, &headers)
                .await;
            (candidate, started.elapsed(), result)
        }
    }))
    .await;
    let mut good: Vec<(Duration, String)> = probes
        .into_iter()
        .filter_map(|(candidate, elapsed, result)| {
            let probed = result.ok()?;
            if total.is_none() || probed.total_bytes == total {
                Some((elapsed, candidate))
            } else {
                None
            }
        })
        .collect();
    good.sort_by_key(|(elapsed, _)| *elapsed);
    good.into_iter()
        .take(3)
        .map(|(_, candidate)| candidate)
        .collect()
}

pub async fn move_to_top(session: &AppSession, ids: &[String]) -> Result<(), AppError> {
    for id in ids {
        queue_repo::bump_priority(&session.db, id).await?;
    }
    pump(session).await
}

/// One machine-readable progress sample from yt-dlp (see
/// `--progress-template` in `run_video_download`).
#[derive(Debug, Clone, Copy)]
struct YtProgress {
    downloaded: u64,
    total: Option<u64>,
    speed: Option<u64>,
    eta: Option<u64>,
}

/// yt-dlp writes `NA` for unknowns; parse raw numbers, not percentage
/// line whose estimates jump between streams.
fn yt_number(value: Option<&str>) -> Option<u64> {
    let value = value?;
    if value == "NA" || value == "None" {
        return None;
    }
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .map(|number| number as u64)
}

fn parse_yt_progress(line: &str) -> Option<YtProgress> {
    let rest = line.trim().strip_prefix("PDMPROGRESS ")?;
    let mut parts = rest.split_whitespace();
    let downloaded = yt_number(parts.next())?;
    let raw_total = parts.next();
    let raw_estimate = parts.next();
    let raw_speed = parts.next();
    let raw_eta = parts.next();
    Some(YtProgress {
        downloaded,
        total: yt_number(raw_total).or_else(|| yt_number(raw_estimate)),
        speed: yt_number(raw_speed),
        eta: yt_number(raw_eta),
    })
}

fn spawn_video_task(
    session: &Arc<AppSession>,
    id: &str,
    url: &str,
    format: &str,
    title: &str,
    dest_dir: &Path,
) {
    let task_session = session.clone();
    let task_id = id.to_string();
    let task_url = url.to_string();
    let task_format = format.to_string();
    let task_title = title.to_string();
    let task_dest = dest_dir.to_path_buf();
    let handle = tokio::spawn(async move {
        let _ = run_video_download(
            task_session.clone(),
            &task_id,
            &task_url,
            &task_format,
            &task_title,
            &task_dest,
        )
        .await;
        task_session
            .video_tasks
            .lock()
            .expect("video tasks poisoned")
            .remove(&task_id);
    });
    let previous = session
        .video_tasks
        .lock()
        .expect("video tasks poisoned")
        .insert(id.to_string(), handle.abort_handle());
    if let Some(previous) = previous {
        previous.abort();
    }
}

/// Start yt-dlp video/audio download as pseudo row driven by subprocess.
pub async fn download_video(
    session: &Arc<AppSession>,
    url: &str,
    format: &str,
    title: &str,
) -> Result<DownloadDto, AppError> {
    let settings = session.settings_snapshot().await;
    let dest_dir = PathBuf::from(&settings.download_directory);
    tokio::fs::create_dir_all(&dest_dir).await?;
    let ext = if format.starts_with("ba") {
        "mp3"
    } else {
        "mp4"
    };
    let safe_title = sanitize_file_name(title);
    let safe_title = if safe_title.trim().is_empty() {
        "video".to_string()
    } else {
        safe_title
    };
    let file_name = format!("{safe_title}.{ext}");
    let destination = unique_destination(&dest_dir, &file_name);
    let destination_string = destination.display().to_string();
    let stored_name = file_name_of(&destination);
    // yt-dlp must use unique destination stem, not bare title, or
    // same-title downloads corrupt shared template.
    let unique_stem = destination
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(&safe_title)
        .to_string();
    let category_id = categories::match_extension(&session.db, &stored_name)
        .await?
        .map(|category| category.id);
    let id = uuid::Uuid::new_v4().to_string();
    let created_at = now_iso();
    let video_headers = serde_json::json!([[VIDEO_FORMAT_HEADER, format]]).to_string();
    repo::insert(
        &session.db,
        &NewDownload {
            id: &id,
            url,
            final_url: None,
            file_name: &stored_name,
            destination: &destination_string,
            category_id,
            total_bytes: None,
            etag: None,
            last_modified: None,
            supports_ranges: false,
            connections: 0,
            status: "downloading",
            created_at: &created_at,
            mirrors: "[]",
            headers: &video_headers,
            speed_limit: None,
        },
    )
    .await?;
    let _ = repo::mark_started(&session.db, &id, &now_iso()).await;

    spawn_video_task(session, &id, url, format, &unique_stem, &dest_dir);
    session.dto(&id).await?.ok_or(AppError::NotFound)
}

/// Newest non-fragment file with `title` stem in `dest_dir`, if any.
async fn find_merged_file(dest_dir: &Path, title: &str) -> Option<PathBuf> {
    let mut found: Option<(PathBuf, Option<std::time::SystemTime>)> = None;
    if let Ok(mut rd) = tokio::fs::read_dir(dest_dir).await {
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.file_stem().and_then(|s| s.to_str()) != Some(title) {
                continue;
            }
            if path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|name| is_fragment_file(title, name))
            {
                continue;
            }
            let modified = entry.metadata().await.and_then(|m| m.modified()).ok();
            if found
                .as_ref()
                .is_none_or(|(_, current)| modified > *current)
            {
                found = Some((path, modified));
            }
        }
    }
    found.map(|(path, _)| path)
}

async fn run_video_download(
    session: Arc<AppSession>,
    id: &str,
    url: &str,
    format: &str,
    title: &str,
    dest_dir: &Path,
) -> Result<(), String> {
    let exe = crate::services::ytdlp::ensure_ytdlp()
        .await
        .map_err(|err| err.to_string())?;
    let template = dest_dir
        .join(format!("{title}.%(ext)s"))
        .display()
        .to_string();
    // Provision ffmpeg only when merge needs it; otherwise use tools-dir/PATH
    // copy. (Eager provisioning stalled every video on ~80MB fetch.)
    let needs_merge = format.contains('+');
    let ffmpeg_dir = if needs_merge {
        crate::services::ytdlp::ensure_ffmpeg_location().await
    } else {
        None
    };
    let has_ffmpeg = ffmpeg_dir.is_some() || crate::services::ytdlp::ffmpeg_ready();
    let mut args: Vec<String> = vec![
        "--no-playlist".to_string(),
        "--newline".to_string(),
        // One stable, machine-readable progress line per sample instead of
        // the display line, whose size can change between streams.
        "--progress-template".to_string(),
        "download:PDMPROGRESS %(progress.downloaded_bytes)s %(progress.total_bytes)s \
         %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s"
            .to_string(),
        "--socket-timeout".to_string(),
        "20".to_string(),
        "--retries".to_string(),
        "5".to_string(),
    ];
    // Full YouTube support needs JS runtime; passing missing runtime
    // reduces formats (often ≤720p), so flag only when present.
    if let Some(runtime) = tokio::time::timeout(
        Duration::from_secs(90),
        crate::services::ytdlp::ensure_js_runtime(),
    )
    .await
    .ok()
    .flatten()
    {
        args.push("--js-runtimes".to_string());
        args.push(runtime);
    }
    if let Some(dir) = &ffmpeg_dir {
        args.push("--ffmpeg-location".to_string());
        args.push(dir.display().to_string());
    }
    // Without ffmpeg, merged formats leave corrupt fragments; fall back
    // to one complete file instead.
    let selected_format = if has_ffmpeg || !format.contains('+') {
        format.to_string()
    } else if format.starts_with("ba") {
        "ba[ext=m4a]/ba/b".to_string()
    } else {
        "b[ext=mp4]/b".to_string()
    };
    args.push("-f".to_string());
    args.push(selected_format);
    if format.starts_with("ba") {
        // Audio-only: convert to MP3 with ffmpeg to match .mp3 name;
        // without it, completion scan adopts best native audio.
        if has_ffmpeg {
            args.push("-x".to_string());
            args.push("--audio-format".to_string());
            args.push("mp3".to_string());
        }
    }
    // Don't force merge container: yt-dlp picks mp4 for H.264/M4A,
    // mkv/webm for VP9/AV1+Opus; single-format flag broke merges.
    args.push("-o".to_string());
    args.push(template);
    args.push(url.to_string());
    let mut child = crate::services::ytdlp::quiet_command(&exe)
        .args(&args)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start yt-dlp: {err}"))?;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = child.stdout.take() {
        let tx2 = tx.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx2.send(line);
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let tx2 = tx.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx2.send(line);
            }
        });
    }
    drop(tx);

    let mut last_emit = Instant::now();
    let mut last_line = String::new();
    // yt-dlp downloads video then audio, each restarting at 0; keep
    // finished bytes so bar never goes backwards.
    let mut base_bytes: u64 = 0;
    let mut stream_downloaded: u64 = 0;
    let mut stream_total: Option<u64> = None;
    let mut max_total: u64 = 0;
    // No yt-dlp output for 120s means stalled; kill for retryable failure.
    let mut stalled = false;
    while let Some(line) = match tokio::time::timeout(Duration::from_secs(120), rx.recv()).await {
        Ok(Some(line)) => Some(line),
        Ok(None) => None,
        Err(_) => {
            stalled = true;
            None
        }
    } {
        if !line.trim().is_empty() {
            last_line = line.clone();
        }
        if let Some(progress) = parse_yt_progress(&line) {
            if stream_downloaded > 0 && progress.downloaded < stream_downloaded / 2 {
                base_bytes += stream_total
                    .unwrap_or(stream_downloaded)
                    .max(stream_downloaded);
                stream_total = None;
                last_emit = Instant::now() - Duration::from_secs(1);
            }
            stream_downloaded = progress.downloaded;
            if let Some(total) = progress.total {
                stream_total = Some(total);
            }
            let downloaded = base_bytes + stream_downloaded;
            if let Some(total) = stream_total {
                max_total = max_total.max(base_bytes + total);
            }
            let total = (max_total > 0).then_some(max_total);
            if last_emit.elapsed() >= Duration::from_millis(500) {
                last_emit = Instant::now();
                let _ = repo::set_progress(
                    &session.db,
                    id,
                    downloaded as i64,
                    total.map(|value| value as i64),
                )
                .await;
                let snapshot = download_engine::DownloadSnapshot {
                    id: id.to_string(),
                    url: url.to_string(),
                    final_url: url.to_string(),
                    file_name: title.to_string(),
                    destination: dest_dir.display().to_string(),
                    status: download_engine::DownloadStatus::Downloading,
                    total_bytes: total,
                    downloaded_bytes: downloaded,
                    speed: progress.speed.unwrap_or(0),
                    eta_secs: progress.eta,
                    connections: 1,
                    active_connections: 1,
                    supports_ranges: false,
                    segments: Vec::new(),
                    error: None,
                };
                let _ = session.ui_sender().send(crate::services::UiEvent::Engine(
                    download_engine::EngineEvent {
                        phase: download_engine::EnginePhase::Progress,
                        snapshot,
                        checkpoint: false,
                    },
                ));
            }
        }
    }

    if stalled {
        let _ = child.kill().await;
    }
    let status = child.wait().await.map_err(|err| err.to_string())?;
    remove_fragments(dest_dir, title).await;
    if status.success() {
        let found: Option<(PathBuf, Option<std::time::SystemTime>)> =
            find_merged_file(dest_dir, title)
                .await
                .map(|path| (path, None));
        if let Some((file, _)) = found {
            let file_len = tokio::fs::metadata(&file)
                .await
                .map(|meta| meta.len())
                .unwrap_or(0);
            let actual_name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(title)
                .to_string();
            let _ =
                repo::set_progress(&session.db, id, file_len as i64, Some(file_len as i64)).await;
            let _ = repo::set_destination(&session.db, id, &file.display().to_string()).await;
            let _ = repo::set_file_name(&session.db, id, &actual_name).await;
            if file_len == 0 || !media_magic_ok(&file) {
                // Exit 0 but disk content isn't media (e.g. HTML watch page):
                // never report success.
                let message = "downloaded file is not a valid media file (a webpage or empty file was saved instead — try again)".to_string();
                let _ = repo::set_status(&session.db, id, "failed", Some(&message)).await;
                if let Ok(Some(row)) = repo::get(&session.db, id).await {
                    let _ = repo::push_history(&session.db, &row, "failed", &now_iso()).await;
                }
                session.emit_queue().await;
                return Err(message);
            }
            let _ = repo::set_status(&session.db, id, "completed", None).await;
            let _ = repo::mark_completed(&session.db, id, &now_iso()).await;
            if let Ok(Some(row)) = repo::get(&session.db, id).await {
                let _ = repo::push_history(&session.db, &row, "completed", &now_iso()).await;
            }
            session.emit_queue().await;
            Ok(())
        } else {
            // Exit 0 but no merged file (ffmpeg missing): report failure,
            // not false completion.
            let message = "yt-dlp produced no merged file (ffmpeg may be missing)".to_string();
            let _ = repo::set_status(&session.db, id, "failed", Some(&message)).await;
            if let Ok(Some(row)) = repo::get(&session.db, id).await {
                let _ = repo::push_history(&session.db, &row, "failed", &now_iso()).await;
            }
            session.emit_queue().await;
            Err(message)
        }
    } else {
        // yt-dlp can exit nonzero after merging; adopt valid merged file.
        if let Some(file) = find_merged_file(dest_dir, title).await {
            let len = tokio::fs::metadata(&file)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            if len > 0 && media_magic_ok(&file) {
                let actual_name = file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(title)
                    .to_string();
                let _ = repo::set_progress(&session.db, id, len as i64, Some(len as i64)).await;
                let _ = repo::set_destination(&session.db, id, &file.display().to_string()).await;
                let _ = repo::set_file_name(&session.db, id, &actual_name).await;
                let _ = repo::set_status(&session.db, id, "completed", None).await;
                let _ = repo::mark_completed(&session.db, id, &now_iso()).await;
                if let Ok(Some(row)) = repo::get(&session.db, id).await {
                    let _ = repo::push_history(&session.db, &row, "completed", &now_iso()).await;
                }
                session.emit_queue().await;
                return Ok(());
            }
        }
        let message = if stalled {
            "yt-dlp stalled with no progress; resume to retry".to_string()
        } else if last_line.trim().is_empty() {
            "yt-dlp failed".to_string()
        } else {
            last_line.trim().to_string()
        };
        let _ = repo::set_status(&session.db, id, "failed", Some(&message)).await;
        if let Ok(Some(row)) = repo::get(&session.db, id).await {
            let _ = repo::push_history(&session.db, &row, "failed", &now_iso()).await;
        }
        session.emit_queue().await;
        Err(message)
    }
}

/// Sniff-check finished file matches claimed media type; catches HTML
/// watch pages saved under media names.
fn media_magic_ok(path: &Path) -> bool {
    use std::io::Read;

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 16];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    if n == 0 {
        return false;
    }
    let head = &buf[..n];
    let text_start: Vec<u8> = head
        .iter()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(15)
        .copied()
        .collect();
    let text_lower: String = text_start
        .iter()
        .map(|b| b.to_ascii_lowercase() as char)
        .collect();
    if text_lower.starts_with("<!doctype") || text_lower.starts_with("<html") {
        return false;
    }
    match ext.as_str() {
        "mp4" | "mov" | "m4v" | "m4a" | "3gp" => n >= 8 && &head[4..8] == b"ftyp",
        "webm" | "mkv" => head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]),
        "mp3" => {
            head.starts_with(b"ID3") || (n >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0)
        }
        "opus" | "ogg" => head.starts_with(b"OggS"),
        "wav" => head.starts_with(b"RIFF"),
        "flac" => head.starts_with(b"fLaC"),
        _ => true,
    }
}

/// True for yt-dlp leftovers from a format that needed a merge:
/// `Title.f137.mp4`, `Title.part`, `Title.ytdl` and similar.
fn is_fragment_file(title: &str, name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(title)
        .and_then(|rest| rest.strip_prefix('.'))
    else {
        return false;
    };
    if rest.ends_with(".part") || rest.ends_with(".ytdl") || rest.ends_with(".temp") {
        return true;
    }
    let mut parts = rest.splitn(2, '.');
    let first = parts.next().unwrap_or("");
    parts.next().is_some()
        && first.len() > 1
        && first.starts_with('f')
        && first[1..].chars().all(|c| c.is_ascii_digit())
}

/// Delete unfinished yt-dlp fragments so a failed merge never looks like a
/// corrupt video in the download folder.
async fn remove_fragments(dir: &Path, title: &str) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if is_fragment_file(title, name) {
            let _ = tokio::fs::remove_file(&path).await;
        }
    }
}

/// Find row's file when stored destination is stale (moved/renamed/folder
/// changed); searches current folder, matches changed extension, repairs row.
pub async fn resolve_file(session: &AppSession, id: &str) -> Result<PathBuf, AppError> {
    let row = repo::get(&session.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let stored = PathBuf::from(&row.destination);
    if stored.is_file() {
        return Ok(stored);
    }
    let settings = session.settings_snapshot().await;
    let download_dir = PathBuf::from(&settings.download_directory);
    let mut directories: Vec<PathBuf> = Vec::new();
    if let Some(parent) = stored.parent()
        && !parent.as_os_str().is_empty()
    {
        directories.push(parent.to_path_buf());
    }
    if !directories.contains(&download_dir) {
        directories.push(download_dir.clone());
    }

    // Exact file name first.
    for directory in &directories {
        let candidate = directory.join(&row.file_name);
        if candidate.is_file() {
            let _ = repo::set_destination(&session.db, id, &candidate.display().to_string()).await;
            session.emit_queue().await;
            return Ok(candidate);
        }
    }

    // Merge can change extension (.mp4→.mkv); match stem when exact
    // name missing.
    if let Some(stem) = Path::new(&row.file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.to_string())
    {
        for directory in &directories {
            let Ok(mut entries) = tokio::fs::read_dir(directory).await else {
                continue;
            };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if !path.is_file()
                    || path.file_stem().and_then(|value| value.to_str()) != Some(stem.as_str())
                {
                    continue;
                }
                let actual = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&row.file_name)
                    .to_string();
                let _ = repo::set_destination(&session.db, id, &path.display().to_string()).await;
                let _ = repo::set_file_name(&session.db, id, &actual).await;
                session.emit_queue().await;
                return Ok(path);
            }
        }
    }

    Err(AppError::Invalid(format!(
        "The file is not on disk. It may have been moved or deleted. Looked in {} as well.",
        download_dir.display()
    )))
}

pub async fn cancel(session: &AppSession, id: &str) -> Result<(), AppError> {
    abort_video_task(session, id);
    if session.engine.contains(id) {
        let _ = session.engine.cancel(id).await;
    }
    queue_repo::remove(&session.db, id).await?;
    repo::set_status(&session.db, id, "canceled", None).await?;
    session.emit_queue().await;
    Ok(())
}

pub async fn remove(session: &AppSession, id: &str, delete_files: bool) -> Result<(), AppError> {
    abort_video_task(session, id);
    if session.engine.contains(id) {
        // Always signal stop when runtime exists, even if snapshot looks
        // inactive; worker must never outlive removed row.
        let _ = session.engine.cancel(id).await;
        session.engine.release(id);
    }

    if let Some(row) = repo::get(&session.db, id).await? {
        if delete_files {
            let destination = PathBuf::from(&row.destination);
            let temporary = part_path(&destination);
            let _ = tokio::fs::remove_file(&destination).await;
            let _ = tokio::fs::remove_file(&temporary).await;
        }
        repo::delete(&session.db, id).await?;
    }

    session.live_forget(id).await;
    session.emit_queue().await;
    Ok(())
}
