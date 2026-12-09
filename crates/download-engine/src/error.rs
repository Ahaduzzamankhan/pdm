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

    /// A segment made no progress for a long interval; the request is
    /// dropped and the remainder retried (watchdog).
    #[error("segment stalled: {0}")]
    Stalled(String),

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

    /// The server asked us to slow down. `retry_after` is in seconds.
    #[error("server is throttling requests (HTTP {status})")]
    RateLimited {
        status: u16,
        retry_after: Option<u64>,
    },

    #[error("{0}")]
    Other(String),
}

impl EngineError {
    /// Transient failures are retried by the segment worker with backoff.
    pub fn is_retryable(&self) -> bool {
        match self {
            EngineError::Network(_) | EngineError::Io(_) | EngineError::Stalled(_) => true,
            EngineError::RateLimited { .. } => true,
            EngineError::Http { status, .. } => {
                *status == 408 || *status == 425 || *status == 429 || *status >= 500
            }
            _ => false,
        }
    }

    /// True when the server rejected the request itself, not the transfer.
    /// These never succeed on retry, so the UI can say what to fix.
    pub fn is_permanent(&self) -> bool {
        match self {
            EngineError::Url(_) | EngineError::UnsupportedScheme(_) => true,
            EngineError::Http { status, .. } => {
                matches!(*status, 400 | 401 | 403 | 404 | 405 | 410 | 451)
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_failures_are_retryable() {
        assert!(EngineError::Http {
            status: 503,
            url: "u".into()
        }
        .is_retryable());
        assert!(EngineError::Http {
            status: 429,
            url: "u".into()
        }
        .is_retryable());
        assert!(EngineError::RateLimited {
            status: 429,
            retry_after: Some(2)
        }
        .is_retryable());
    }

    #[test]
    fn permanent_failures_are_not_retryable() {
        for status in [400, 401, 403, 404, 410] {
            let error = EngineError::Http {
                status,
                url: "u".into(),
            };
            assert!(!error.is_retryable(), "HTTP {status} must not be retried");
            assert!(error.is_permanent());
        }
    }

    #[test]
    fn range_errors_are_not_retried() {
        assert!(
            !EngineError::Server("server ignored the byte range request".into()).is_retryable()
        );
    }
}
