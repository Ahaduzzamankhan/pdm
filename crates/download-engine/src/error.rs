//! Error surface for the download engine.
//!
//! Errors are classified so the retry policy can make a decision without
//! string matching.

use thiserror::Error;

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("invalid URL: {0}")]
    Url(String),

    #[error("unsupported URL scheme: {0}")]
    UnsupportedScheme(String),

    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("server returned HTTP {status} for {url}")]
    Http { status: u16, url: String },

    #[error("server error: {0}")]
    Server(String),

    #[error("download not found")]
    NotFound,

    #[error("state transition rejected: {from} -> {to}")]
    InvalidTransition { from: String, to: String },

    #[error("destination already exists: {0}")]
    DestinationExists(String),

    #[error("download incomplete: {downloaded} of {total} bytes")]
    Incomplete { downloaded: u64, total: u64 },

    #[error("download canceled")]
    Canceled,

    #[error("{0}")]
    Other(String),
}

impl EngineError {
    /// Transient failures are retried by the segment worker with backoff.
    pub fn is_retryable(&self) -> bool {
        match self {
            EngineError::Network(_) | EngineError::Io(_) => true,
            EngineError::Http { status, .. } => {
                *status == 408 || *status == 425 || *status == 429 || *status >= 500
            }
            _ => false,
        }
    }
}
