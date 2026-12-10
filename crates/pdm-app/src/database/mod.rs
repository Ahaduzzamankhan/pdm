//! Persistence layer. All SQL lives in this module tree.

pub mod categories;
pub mod downloads;
pub mod queue;
pub mod settings;

use std::path::Path;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

pub(crate) const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS categories (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        extensions TEXT NOT NULL DEFAULT '',
        directory TEXT
    )",
    "CREATE TABLE IF NOT EXISTS downloads (
        id TEXT PRIMARY KEY,
        url TEXT NOT NULL,
        final_url TEXT,
        mirrors TEXT NOT NULL DEFAULT '[]',
        headers TEXT NOT NULL DEFAULT '[]',
        speed_limit INTEGER,
        file_name TEXT NOT NULL,
        destination TEXT NOT NULL,
        category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL,
        total_bytes INTEGER,
        downloaded_bytes INTEGER NOT NULL DEFAULT 0,
        etag TEXT,
        last_modified TEXT,
        supports_ranges INTEGER NOT NULL DEFAULT 0,
        connections INTEGER NOT NULL DEFAULT 1,
        status TEXT NOT NULL,
        error TEXT,
        created_at TEXT NOT NULL,
        started_at TEXT,
        completed_at TEXT
    )",
    "CREATE TABLE IF NOT EXISTS download_segments (
        download_id TEXT NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
        idx INTEGER NOT NULL,
        start_byte INTEGER NOT NULL,
        end_byte INTEGER NOT NULL,
        downloaded INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (download_id, idx)
    )",
    "CREATE TABLE IF NOT EXISTS download_queue (
        download_id TEXT PRIMARY KEY REFERENCES downloads(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        priority INTEGER NOT NULL DEFAULT 0,
        scheduled_at TEXT,
        added_at TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS download_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        download_id TEXT NOT NULL,
        file_name TEXT NOT NULL,
        url TEXT NOT NULL,
        destination TEXT NOT NULL,
        total_bytes INTEGER,
        status TEXT NOT NULL,
        occurred_at TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status)",
    "CREATE INDEX IF NOT EXISTS idx_downloads_created ON downloads(created_at)",
    "CREATE INDEX IF NOT EXISTS idx_history_occurred ON download_history(occurred_at)",
];

const DEFAULT_CATEGORIES: &[(&str, &str)] = &[
    (
        "Documents",
        "doc,docx,pdf,txt,rtf,odt,xls,xlsx,csv,ppt,pptx,epub",
    ),
    ("Music", "mp3,wav,flac,aac,ogg,m4a,wma,opus"),
    ("Video", "mp4,mkv,avi,mov,wmv,webm,flv,m4v,mpg,mpeg,ts"),
    ("Programs", "exe,msi,msix,appx,iso,apk,dmg,pkg,deb,rpm"),
    ("Compressed", "zip,rar,7z,tar,gz,bz2,xz,zst"),
    ("Images", "jpg,jpeg,png,gif,webp,bmp,svg,ico,tif,tiff,heic"),
    ("Other", ""),
];

pub async fn connect(path: &Path) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await?;

    migrate(&pool).await?;
    Ok(pool)
}

async fn migrate(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    for statement in SCHEMA {
        sqlx::query(statement).execute(pool).await?;
    }
    // Column added after the schema shipped: upgrade existing databases.
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('downloads')")
            .fetch_all(pool)
            .await?;
    if !columns.iter().any(|name| name == "mirrors") {
        sqlx::query("ALTER TABLE downloads ADD COLUMN mirrors TEXT NOT NULL DEFAULT '[]'")
            .execute(pool)
            .await?;
    }
    if !columns.iter().any(|name| name == "headers") {
        sqlx::query("ALTER TABLE downloads ADD COLUMN headers TEXT NOT NULL DEFAULT '[]'")
            .execute(pool)
            .await?;
    }
    if !columns.iter().any(|name| name == "speed_limit") {
        sqlx::query("ALTER TABLE downloads ADD COLUMN speed_limit INTEGER")
            .execute(pool)
            .await?;
    }
    for (name, extensions) in DEFAULT_CATEGORIES {
        sqlx::query("INSERT OR IGNORE INTO categories (name, extensions) VALUES (?, ?)")
            .bind(name)
            .bind(extensions)
            .execute(pool)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_creates_all_tables() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("in-memory database");
        migrate(&pool).await.expect("migration");
        // Running twice must be idempotent.
        migrate(&pool).await.expect("migration is idempotent");

        for table in [
            "categories",
            "downloads",
            "download_segments",
            "download_queue",
            "download_history",
            "settings",
        ] {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .expect("table lookup");
            assert_eq!(count, 1, "{table} should exist");
        }

        let categories: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories")
            .fetch_one(&pool)
            .await
            .expect("category count");
        assert_eq!(categories as usize, DEFAULT_CATEGORIES.len());
    }
}
