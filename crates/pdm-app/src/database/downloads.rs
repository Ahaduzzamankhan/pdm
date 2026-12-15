//! Download and segment records.

use std::collections::HashMap;

use sqlx::{QueryBuilder, Sqlite, SqlitePool};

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

const LIST_SQL: &str = "SELECT d.id, d.url, d.final_url, d.file_name, d.destination, d.category_id, \
     d.total_bytes, d.downloaded_bytes, d.etag, d.supports_ranges, d.connections, \
     d.status, d.error, d.created_at, d.started_at, d.completed_at, c.name AS category, d.mirrors, d.headers, d.speed_limit \
     FROM downloads d LEFT JOIN categories c ON c.id = d.category_id ORDER BY d.created_at DESC";

const GET_SQL: &str = "SELECT d.id, d.url, d.final_url, d.file_name, d.destination, d.category_id, \
     d.total_bytes, d.downloaded_bytes, d.etag, d.supports_ranges, d.connections, \
     d.status, d.error, d.created_at, d.started_at, d.completed_at, c.name AS category, d.mirrors, d.headers, d.speed_limit \
     FROM downloads d LEFT JOIN categories c ON c.id = d.category_id WHERE d.id = ?";

/// Only the rows the recovery watchdog cares about: active, queued and
/// failed downloads. Completed history is never loaded on its tick.
const WATCHDOG_SQL: &str = "SELECT d.id, d.url, d.final_url, d.file_name, d.destination, d.category_id, \
     d.total_bytes, d.downloaded_bytes, d.etag, d.supports_ranges, d.connections, \
     d.status, d.error, d.created_at, d.started_at, d.completed_at, c.name AS category, d.mirrors, d.headers, d.speed_limit \
     FROM downloads d LEFT JOIN categories c ON c.id = d.category_id \
     WHERE d.status IN ('failed', 'downloading', 'connecting', 'queued') \
     ORDER BY d.created_at DESC";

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
    sqlx::query_as::<_, DownloadRow>(LIST_SQL)
        .fetch_all(pool)
        .await
}

pub async fn get(pool: &SqlitePool, id: &str) -> Result<Option<DownloadRow>, sqlx::Error> {
    sqlx::query_as::<_, DownloadRow>(GET_SQL)
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// Rows that may need recovery work. Keeps the 10-second watchdog tick from
/// loading all completed downloads and their segment maps.
pub async fn list_watchdog(pool: &SqlitePool) -> Result<Vec<DownloadRow>, sqlx::Error> {
    sqlx::query_as::<_, DownloadRow>(WATCHDOG_SQL)
        .fetch_all(pool)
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

pub async fn set_file_name(
    pool: &SqlitePool,
    id: &str,
    file_name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE downloads SET file_name = ? WHERE id = ?")
        .bind(file_name)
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

/// Replace a download's segment map inside an existing transaction. Uses a
/// bulk upsert (150 rows per statement, below SQLite's 999-parameter floor)
/// so a 32-connection / 256-segment checkpoint is a few queries instead of
/// one DELETE plus one INSERT per segment.
pub async fn replace_segments_in(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    id: &str,
    segments: &[SegmentRow],
) -> Result<(), sqlx::Error> {
    if segments.is_empty() {
        sqlx::query("DELETE FROM download_segments WHERE download_id = ?")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        return Ok(());
    }
    for chunk in segments.chunks(150) {
        let mut builder = QueryBuilder::<Sqlite>::new(
            "INSERT INTO download_segments (download_id, idx, start_byte, end_byte, downloaded) ",
        );
        builder.push_values(chunk, |mut row, segment| {
            row.push_bind(id)
                .push_bind(segment.idx)
                .push_bind(segment.start_byte)
                .push_bind(segment.end_byte)
                .push_bind(segment.downloaded);
        });
        builder.push(
            " ON CONFLICT(download_id, idx) DO UPDATE SET \
             start_byte = excluded.start_byte, end_byte = excluded.end_byte, \
             downloaded = excluded.downloaded",
        );
        builder.build().execute(&mut **tx).await?;
    }
    // A previous plan with more segments leaves stale high indices behind.
    sqlx::query("DELETE FROM download_segments WHERE download_id = ? AND idx >= ?")
        .bind(id)
        .bind(segments.len() as i64)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn replace_segments(
    pool: &SqlitePool,
    id: &str,
    segments: &[SegmentRow],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    replace_segments_in(&mut tx, id, segments).await?;
    tx.commit().await
}

/// Write one durable save point (progress, status, segments) in a single
/// transaction and a single UPDATE. Called on every checkpoint of a live
/// download, so statement count matters more here than anywhere else.
#[allow(clippy::too_many_arguments)]
pub async fn persist_checkpoint(
    pool: &SqlitePool,
    id: &str,
    downloaded: i64,
    total: Option<i64>,
    status: &str,
    error: Option<&str>,
    started_at: Option<&str>,
    segments: &[SegmentRow],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE downloads SET downloaded_bytes = ?, total_bytes = COALESCE(?, total_bytes), \
         status = ?, error = ?, \
         started_at = CASE WHEN ? IS NOT NULL THEN COALESCE(started_at, ?) ELSE started_at END \
         WHERE id = ?",
    )
    .bind(downloaded)
    .bind(total)
    .bind(status)
    .bind(error)
    .bind(started_at)
    .bind(started_at)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    replace_segments_in(&mut tx, id, segments).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        for statement in crate::database::SCHEMA {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }
        pool
    }

    async fn insert_row(pool: &SqlitePool, id: &str, status: &str) {
        insert(
            pool,
            &NewDownload {
                id,
                url: "https://example.com/file.bin",
                final_url: None,
                file_name: "file.bin",
                destination: "/tmp/file.bin",
                category_id: None,
                total_bytes: Some(1000),
                etag: None,
                last_modified: None,
                supports_ranges: true,
                connections: 8,
                status,
                created_at: "2026-01-01T00:00:00Z",
                mirrors: "[]",
                headers: "[]",
                speed_limit: None,
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn replace_segments_upserts_and_drops_stale_rows() {
        let pool = test_pool().await;
        insert_row(&pool, "d1", "downloading").await;
        let many: Vec<SegmentRow> = (0..200)
            .map(|index| SegmentRow {
                idx: index,
                start_byte: index * 5,
                end_byte: index * 5 + 4,
                downloaded: 1,
            })
            .collect();
        replace_segments(&pool, "d1", &many).await.unwrap();
        assert_eq!(segments(&pool, "d1").await.unwrap().len(), 200);

        // A smaller plan replaces the map and removes the old extra rows.
        let few = vec![
            SegmentRow {
                idx: 0,
                start_byte: 0,
                end_byte: 499,
                downloaded: 42,
            },
            SegmentRow {
                idx: 1,
                start_byte: 500,
                end_byte: 999,
                downloaded: 7,
            },
        ];
        replace_segments(&pool, "d1", &few).await.unwrap();
        let stored = segments(&pool, "d1").await.unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].downloaded, 42);
        assert_eq!(stored[1].start_byte, 500);
    }

    #[tokio::test]
    async fn persist_checkpoint_writes_progress_status_and_segments() {
        let pool = test_pool().await;
        insert_row(&pool, "d1", "connecting").await;
        let rows = vec![SegmentRow {
            idx: 0,
            start_byte: 0,
            end_byte: 999,
            downloaded: 250,
        }];
        persist_checkpoint(
            &pool,
            "d1",
            250,
            Some(1000),
            "downloading",
            None,
            Some("2026-01-01T00:00:01Z"),
            &rows,
        )
        .await
        .unwrap();
        let row = get(&pool, "d1").await.unwrap().unwrap();
        assert_eq!(row.downloaded_bytes, 250);
        assert_eq!(row.status, "downloading");
        assert_eq!(row.started_at.as_deref(), Some("2026-01-01T00:00:01Z"));
        assert_eq!(segments(&pool, "d1").await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn watchdog_only_lists_active_queued_and_failed_rows() {
        let pool = test_pool().await;
        insert_row(&pool, "done", "completed").await;
        insert_row(&pool, "paused", "paused").await;
        insert_row(&pool, "live", "downloading").await;
        insert_row(&pool, "failed", "failed").await;
        insert_row(&pool, "queued", "queued").await;
        let mut ids: Vec<String> = list_watchdog(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.id)
            .collect();
        ids.sort();
        assert_eq!(ids, vec!["failed", "live", "queued"]);
    }
}
