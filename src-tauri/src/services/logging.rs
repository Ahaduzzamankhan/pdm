//! Structured logging setup.
//!
//! Logs go to a daily rolling file in the app log directory; stderr is kept for
//! development runs. The non-blocking writer guard is stored for the lifetime
//! of the process so buffered lines are never dropped silently.

use std::sync::OnceLock;

use tauri::{AppHandle, Manager};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::error::AppError;

static GUARD: OnceLock<WorkerGuard> = OnceLock::new();

pub fn init(app: &AppHandle) -> Result<(), AppError> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|err| AppError::message(err.to_string()))?;
    std::fs::create_dir_all(&log_dir)?;

    let appender = tracing_appender::rolling::daily(&log_dir, "pdm.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = GUARD.set(guard);

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("pdm=info,download_engine=info,sqlx=warn,tao=warn,wry=warn")
    });

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false);
    let stderr_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();

    tracing::info!(directory = %log_dir.display(), "logging initialised");
    Ok(())
}
