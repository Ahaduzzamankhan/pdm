//! Queue ordering and schedule bookkeeping.

use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QueueEntry {
    pub download_id: String,
    pub priority: i64,
    pub scheduled_at: Option<String>,
}

pub async fn enqueue(
    pool: &SqlitePool,
    id: &str,
    scheduled_at: Option<&str>,
    added_at: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO download_queue (download_id, position, priority, scheduled_at, added_at) \
         VALUES (?, COALESCE((SELECT MAX(position) FROM download_queue), 0) + 1, 0, ?, ?) \
         ON CONFLICT(download_id) DO UPDATE SET scheduled_at = excluded.scheduled_at",
    )
    .bind(id)
    .bind(scheduled_at)
    .bind(added_at)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Raise a queued download above all others (priority bump + pump start).
pub async fn bump_priority(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE download_queue SET priority = \
         COALESCE((SELECT MAX(priority) FROM download_queue), 0) + 1 \
         WHERE download_id = ?",
    )
    .bind(id)
    .execute(pool)
    .await
    .map(|_| ())
}

pub async fn remove(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM download_queue WHERE download_id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<QueueEntry>, sqlx::Error> {
    sqlx::query_as::<_, QueueEntry>(
        "SELECT q.download_id, q.priority, q.scheduled_at \
         FROM download_queue q JOIN downloads d ON d.id = q.download_id \
         WHERE d.status = 'queued' ORDER BY q.priority DESC, q.position ASC",
    )
    .fetch_all(pool)
    .await
}

pub async fn count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM download_queue q JOIN downloads d ON d.id = q.download_id \
         WHERE d.status = 'queued'",
    )
    .fetch_one(pool)
    .await
}

pub async fn scheduled_at(pool: &SqlitePool, id: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT scheduled_at FROM download_queue WHERE download_id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map(|value| value.flatten())
}
