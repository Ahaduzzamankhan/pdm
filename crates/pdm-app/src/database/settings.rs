//! Settings persistence as a flat key/value table.

use sqlx::SqlitePool;

use crate::models::AppSettings;

pub async fn load(pool: &SqlitePool) -> Result<Option<AppSettings>, sqlx::Error> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings")
        .fetch_all(pool)
        .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut settings = AppSettings::default();
    for (key, value) in rows {
        settings.apply(&key, &value);
    }
    settings.normalize();
    Ok(Some(settings))
}

pub async fn save(pool: &SqlitePool, settings: &AppSettings) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (key, value) in settings.entries() {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn settings_round_trip() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        for statement in crate::database::SCHEMA {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }

        assert!(load(&pool).await.unwrap().is_none());

        let settings = AppSettings {
            max_concurrent: 4,
            global_speed_limit: Some(1_048_576),
            theme: "dark".to_string(),
            ..Default::default()
        };
        save(&pool, &settings).await.unwrap();

        let loaded = load(&pool).await.unwrap().expect("settings");
        assert_eq!(loaded.max_concurrent, 4);
        assert_eq!(loaded.global_speed_limit, Some(1_048_576));
        assert_eq!(loaded.theme, "dark");
    }
}
