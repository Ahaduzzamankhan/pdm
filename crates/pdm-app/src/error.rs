//! Application error type. UI receives plain strings over the service channel.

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
