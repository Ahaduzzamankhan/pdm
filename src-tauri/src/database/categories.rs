//! Download categories and their file-extension mapping.

use std::path::Path;

use sqlx::SqlitePool;

use crate::models::CategoryDto;

pub async fn list(pool: &SqlitePool) -> Result<Vec<CategoryDto>, sqlx::Error> {
    sqlx::query_as::<_, CategoryDto>(
        "SELECT id, name, extensions, directory FROM categories ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<CategoryDto>, sqlx::Error> {
    sqlx::query_as::<_, CategoryDto>(
        "SELECT id, name, extensions, directory FROM categories WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// Category whose extension list contains the file's extension.
pub async fn match_extension(
    pool: &SqlitePool,
    file_name: &str,
) -> Result<Option<CategoryDto>, sqlx::Error> {
    let extension = Path::new(file_name)
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension.is_empty() {
        return Ok(None);
    }
    let categories = list(pool).await?;
    Ok(categories.into_iter().find(|category| {
        category
            .extensions
            .split(',')
            .map(|value| value.trim().to_ascii_lowercase())
            .any(|value| !value.is_empty() && value == extension)
    }))
}
