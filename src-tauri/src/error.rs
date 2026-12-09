//! Application error type.
//!
//! Commands return `Result<T, AppError>`; the frontend receives a plain string
//! so error reporting never depends on internal enum shapes.

use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Engine(#[from] download_engine::EngineError),

    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("file system error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid input: {0}")]
    Invalid(String),

    #[error("{0}")]
    Message(String),

    #[error("download not found")]
    NotFound,
}

impl AppError {
    pub fn message(value: impl Into<String>) -> Self {
        AppError::Message(value.into())
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(value: tauri::Error) -> Self {
        AppError::Message(value.to_string())
    }
}
