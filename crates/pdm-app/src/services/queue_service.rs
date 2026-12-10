//! Queue manager: decides what runs next and owns the start/pause/resume
//! lifecycle of individual downloads.
//!
//! Admission control is delegated to `download_engine::Scheduler`; this module
//! only reads the queue table, picks a candidate and hands it to the engine.

use std::path::PathBuf;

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
}

/// Validate, probe and persist a new download, then hand it to the queue.
pub async fn create(
    session: &AppSession,
    request: AddDownloadRequest,
) -> Result<DownloadDto, AppError> {
    let url = request.url.trim().to_string();
    let parsed = Url::parse(&url)
        .map_err(|_| AppError::Invalid("Enter a valid http or https URL".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::Invalid(
            "Only http and https URLs are supported".to_string(),
        ));
    }
    if parsed.host_str().map(str::is_empty).unwrap_or(true) {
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
    let probe = session
        .engine
        .probe_with_headers(&url, &probe_headers)
        .await?;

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
    let directory = directory.unwrap_or_else(|| PathBuf::from(&settings.download_directory));
    if !directory.is_absolute() {
        return Err(AppError::Invalid(
            "The destination folder must be an absolute path".to_string(),
        ));
    }
    std::fs::create_dir_all(&directory)?;

    let requested_name = request
        .file_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let file_name = match requested_name {
        // Callers (browser extension) may pass a full local path such as
        // C:\Users\...\Downloads\file.exe; only the final component is a name.
        Some(name) => sanitize_file_name(
            name.rsplit(|c| c == '\\' || c == '/')
                .find(|part| !part.is_empty())
                .unwrap_or(name),
        ),
        None => sanitize_file_name(&probe.file_name),
    };
    // Existing files are never overwritten; a free name is chosen instead.
    let destination = unique_destination(&directory, &file_name);
    let destination_string = destination.display().to_string();
    let stored_name = file_name_of(&destination);

    let mut category_id = request.category_id;
    if category_id.is_none() {
        category_id = categories::match_extension(&session.db, &stored_name)
            .await?
            .map(|category| category.id);
    }

    let connections = request
        .connections
        .unwrap_or(settings.max_connections)
        .clamp(1, settings.max_connections.max(1));
    let start_now = request.start_immediately.unwrap_or(true);
    let mirrors: Vec<String> = request
        .mirrors
        .unwrap_or_default()
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty() && *value != url)
        .collect();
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
            final_url: Some(probe.final_url.as_str()),
            file_name: &stored_name,
            destination: &destination_string,
            category_id,
            total_bytes: probe.total_bytes.map(|value| value as i64),
            etag: probe.etag.as_deref(),
            last_modified: probe.last_modified.as_deref(),
            supports_ranges: probe.supports_ranges,
            connections: connections as i64,
            status,
            created_at: &created_at,
            mirrors: &mirrors_json,
            headers: &headers_json,
        },
    )
    .await?;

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

    session.emit_queue().await;
    session.dto(&id).await?.ok_or(AppError::NotFound)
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
    // A runtime left over from a paused or failed attempt must not block a new
    // worker from taking ownership of the same id.
    if session.engine.contains(id) {
        session.engine.release(id);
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

    // Sockets are a shared budget: a new download may not take so many that
    // the ones already running lose all of theirs. It always gets at least one
    // so a full budget can never deadlock the queue.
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
            .filter(|(name, _)| !name.eq_ignore_ascii_case("X-PDM-Source"))
            .collect(),
        destination: PathBuf::from(&row.destination),
        connections,
        max_retries: 5,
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

pub async fn pause(session: &AppSession, id: &str) -> Result<(), AppError> {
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

pub async fn cancel(session: &AppSession, id: &str) -> Result<(), AppError> {
    if session.engine.contains(id) {
        let _ = session.engine.cancel(id).await;
    }
    queue_repo::remove(&session.db, id).await?;
    repo::set_status(&session.db, id, "canceled", None).await?;
    session.emit_queue().await;
    Ok(())
}

pub async fn remove(session: &AppSession, id: &str, delete_files: bool) -> Result<(), AppError> {
    if session.engine.contains(id) {
        // Always signal stop when a runtime exists, even if the snapshot
        // looks inactive: a worker must never outlive its removed row.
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
