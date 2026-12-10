//! Download and segment records.

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::models::{HistoryDto, SegmentDto};

pub const ACTIVE_STATUSES: [&str; 2] = ["connecting", "downloading"];

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DownloadRow {
    pub id: String,
    pub url: String,
    pub final_url: Option<String>,
    pub file_name: String,
    pub destination: String,
    pub category_id: Option<i64>,
    pub total_bytes: Option<i64>,
    pub downloaded_bytes: i64,
    pub etag: Option<String>,
    pub supports_ranges: bool,
    pub connections: i64,
    pub status: String,
    pub error: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub category: Option<String>,
    pub mirrors: String,
    pub headers: String,
    pub speed_limit: Option<i64>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SegmentRow {
    pub idx: i64,
    pub start_byte: i64,
    pub end_byte: i64,
    pub downloaded: i64,
}

impl SegmentRow {
    pub fn to_dto(&self) -> SegmentDto {
        SegmentDto {
            index: self.idx,
            start: self.start_byte,
            end: self.end_byte,
            downloaded: self.downloaded,
        }
    }
}

pub struct NewDownload<'a> {
    pub id: &'a str,
    pub url: &'a str,
    pub final_url: Option<&'a str>,
    pub file_name: &'a str,
    pub destination: &'a str,
    pub category_id: Option<i64>,
    pub total_bytes: Option<i64>,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
    pub supports_ranges: bool,
    pub connections: i64,
    pub status: &'a str,
    pub created_at: &'a str,
    pub mirrors: &'a str,
    pub headers: &'a str,
    pub speed_limit: Option<i64>,
}

const SELECT: &str = "SELECT d.id, d.url, d.final_url, d.file_name, d.destination, d.category_id, \
     d.total_bytes, d.downloaded_bytes, d.etag, d.supports_ranges, d.connections, \
     d.status, d.error, d.created_at, d.started_at, d.completed_at, c.name AS category, d.mirrors, d.headers, d.speed_limit \
     FROM downloads d LEFT JOIN categories c ON c.id = d.category_id";

pub async fn insert(pool: &SqlitePool, new: &NewDownload<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO downloads (id, url, final_url, file_name, destination, category_id, total_bytes, \
         downloaded_bytes, etag, last_modified, supports_ranges, connections, status, created_at, mirrors, headers, speed_limit) \
         VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new.id)
    .bind(new.url)
    .bind(new.final_url)
    .bind(new.file_name)
    .bind(new.destination)
    .bind(new.category_id)
    .bind(new.total_bytes)
    .bind(new.etag)
    .bind(new.last_modified)
    .bind(new.supports_ranges)
    .bind(new.connections)
    .bind(new.status)
    .bind(new.created_at)
    .bind(new.mirrors)
    .bind(new.headers)
    .bind(new.speed_limit)
    .execute(pool)
    .await
    .map(|_| ())
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<DownloadRow>, sqlx::Error> {
    let sql = format!("{SELECT} ORDER BY d.created_at DESC");
    sqlx::query_as::<_, DownloadRow>(&sql).fetch_all(pool).await
}

pub async fn get(pool: &SqlitePool, id: &str) -> Result<Option<DownloadRow>, sqlx::Error> {
    let sql = format!("{SELECT} WHERE d.id = ?");
    sqlx::query_as::<_, DownloadRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn set_destination(
    pool: &SqlitePool,
    id: &str,
    destination: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET destination = ? WHERE id = ?")
        .bind(destination)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Rename the stored file name (a video download can end with a different
/// extension than the one guessed before the download started).
pub async fn set_file_name(pool: &SqlitePool, id: &str, name: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET file_name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn set_status(
    pool: &SqlitePool,
    id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET status = ?, error = ? WHERE id = ?")
        .bind(status)
        .bind(error)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn set_progress(
    pool: &SqlitePool,
    id: &str,
    downloaded: i64,
    total: Option<i64>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET downloaded_bytes = ?, total_bytes = COALESCE(?, total_bytes) WHERE id = ?")
        .bind(downloaded)
        .bind(total)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn mark_started(pool: &SqlitePool, id: &str, at: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET started_at = COALESCE(started_at, ?) WHERE id = ?")
        .bind(at)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn mark_completed(pool: &SqlitePool, id: &str, at: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE downloads SET status = 'completed', error = NULL, completed_at = ?, \
         downloaded_bytes = COALESCE(total_bytes, downloaded_bytes) WHERE id = ?",
    )
    .bind(at)
    .bind(id)
    .execute(pool)
    .await
    .map(|_| ())
}

pub async fn replace_segments(
    pool: &SqlitePool,
    id: &str,
    segments: &[SegmentRow],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM download_segments WHERE download_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for segment in segments {
        sqlx::query(
            "INSERT INTO download_segments (download_id, idx, start_byte, end_byte, downloaded) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(segment.idx)
        .bind(segment.start_byte)
        .bind(segment.end_byte)
        .bind(segment.downloaded)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub async fn segments(pool: &SqlitePool, id: &str) -> Result<Vec<SegmentRow>, sqlx::Error> {
    sqlx::query_as::<_, SegmentRow>(
        "SELECT idx, start_byte, end_byte, downloaded FROM download_segments \
         WHERE download_id = ? ORDER BY idx",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

/// All segment rows in one query, grouped by download, to keep list rendering
/// free of per-row queries.
pub async fn segments_by_download(
    pool: &SqlitePool,
) -> Result<HashMap<String, Vec<SegmentRow>>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct OwnedSegment {
        download_id: String,
        idx: i64,
        start_byte: i64,
        end_byte: i64,
        downloaded: i64,
    }

    let rows = sqlx::query_as::<_, OwnedSegment>(
        "SELECT download_id, idx, start_byte, end_byte, downloaded FROM download_segments ORDER BY download_id, idx",
    )
    .fetch_all(pool)
    .await?;

    let mut grouped: HashMap<String, Vec<SegmentRow>> = HashMap::new();
    for row in rows {
        grouped
            .entry(row.download_id)
            .or_default()
            .push(SegmentRow {
                idx: row.idx,
                start_byte: row.start_byte,
                end_byte: row.end_byte,
                downloaded: row.downloaded,
            });
    }
    Ok(grouped)
}

pub async fn push_history(
    pool: &SqlitePool,
    row: &DownloadRow,
    outcome: &str,
    at: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO download_history (download_id, file_name, url, destination, total_bytes, status, occurred_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&row.id)
    .bind(&row.file_name)
    .bind(&row.url)
    .bind(&row.destination)
    .bind(row.total_bytes)
    .bind(outcome)
    .bind(at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub async fn history(pool: &SqlitePool, limit: i64) -> Result<Vec<HistoryDto>, sqlx::Error> {
    sqlx::query_as::<_, HistoryDto>(
        "SELECT id, download_id, file_name, url, destination, total_bytes, status, occurred_at \
         FROM download_history ORDER BY occurred_at DESC, id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM downloads WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Downloads that were in flight when the process exited are not running any
/// more; surface them as paused so they can be resumed deliberately.
pub async fn recover_interrupted(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE downloads SET status = 'paused', \
         error = 'Interrupted when PDM last closed' \
         WHERE status IN (?, ?)",
    )
    .bind(ACTIVE_STATUSES[0])
    .bind(ACTIVE_STATUSES[1])
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}
