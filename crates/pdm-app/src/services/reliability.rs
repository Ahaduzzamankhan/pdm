//! Automatic recovery for downloads: retry failures with backoff and restart
//! transfers that stop moving bytes.
//!
//! Runs on the service runtime, next to the engine dispatcher. It never
//! deletes anything: a retry goes through the same `resume` path the user
//! triggers, so the segment map and `.part` bytes are reused.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::sync::mpsc::Sender;

use tracing::{info, warn};

use super::queue_service;
use super::session::AppSession;
use super::{NoticeKind, UiEvent};
use crate::error::AppError;
use crate::models::{AppSettings, DownloadDto};

/// Exponential backoff: 10 s, 20 s, 40 s, … capped at 5 minutes.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base: Duration,
    pub cap: Duration,
}

impl RetryPolicy {
    pub fn new(max_attempts: u32) -> Self {
        Self {
            max_attempts: max_attempts.clamp(1, 10),
            base: Duration::from_secs(10),
            cap: Duration::from_secs(300),
        }
    }

    /// `attempt` is the number of tries already made (0 before the first).
    pub fn is_exhausted(&self, attempt: u32) -> bool {
        attempt >= self.max_attempts
    }

    pub fn delay(&self, attempt: u32) -> Duration {
        let seconds = self.base.as_secs().saturating_mul(1u64 << attempt.min(5));
        let capped = seconds.min(self.cap.as_secs());
        // Small deterministic spread so several failures do not restart on
        // the same tick. Never exceeds the cap by much.
        let spread = capped / 5;
        let offset = if spread == 0 {
            0
        } else {
            (u64::from(attempt) * 7) % spread
        };
        Duration::from_secs(capped + offset)
    }
}

#[derive(Default)]
struct Watcher {
    attempts: HashMap<String, u32>,
    ready_at: HashMap<String, Instant>,
    /// id → (last downloaded bytes, last change, automatic restarts made)
    stall: HashMap<String, (i64, Instant, u32)>,
}

/// Start the watchdog. Call once per service run.
pub async fn run(session: Arc<AppSession>, ui_tx: Sender<UiEvent>) {
    let mut watcher = Watcher::default();
    let mut ticker = tokio::time::interval(Duration::from_secs(10));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        if let Err(err) = watcher.tick(&session, &ui_tx).await {
            warn!(error = %err, "reliability check failed");
        }
    }
}

impl Watcher {
    async fn tick(
        &mut self,
        session: &AppSession,
        ui_tx: &Sender<UiEvent>,
    ) -> Result<(), AppError> {
        let settings = session.settings_snapshot().await;
        if !settings.auto_retry && settings.stall_timeout_secs == 0 {
            return Ok(());
        }
        // Only rows that can need watchdog work are loaded; completed
        // downloads (and their segment maps) stay out of this 10-second tick.
        let downloads = session.watchdog_dtos().await?;
        let mut seen: Vec<String> = Vec::with_capacity(downloads.len());
        for item in &downloads {
            seen.push(item.id.clone());
            match item.status.as_str() {
                "failed" if settings.auto_retry => {
                    self.retry_failed(session, item, &settings, ui_tx).await;
                }
                "downloading" if settings.stall_timeout_secs > 0 => {
                    self.check_stall(session, item, &settings, ui_tx).await;
                }
                "completed" | "cancelled" => self.forget(&item.id),
                _ => {}
            }
        }
        // A row that is gone (removed) must not keep its history.
        self.attempts
            .retain(|id, _| seen.iter().any(|live| live == id));
        self.ready_at
            .retain(|id, _| seen.iter().any(|live| live == id));
        self.stall
            .retain(|id, _| seen.iter().any(|live| live == id));
        Ok(())
    }

    fn forget(&mut self, id: &str) {
        self.attempts.remove(id);
        self.ready_at.remove(id);
        self.stall.remove(id);
    }

    async fn retry_failed(
        &mut self,
        session: &AppSession,
        item: &DownloadDto,
        settings: &AppSettings,
        ui_tx: &Sender<UiEvent>,
    ) {
        let policy = RetryPolicy::new(settings.retry_max_attempts);
        let attempt = *self.attempts.get(&item.id).unwrap_or(&0);
        if policy.is_exhausted(attempt) {
            return;
        }
        let now = Instant::now();
        if let Some(ready) = self.ready_at.get(&item.id)
            && now < *ready
        {
            return;
        }
        self.attempts.insert(item.id.clone(), attempt + 1);
        self.ready_at
            .insert(item.id.clone(), now + policy.delay(attempt));
        info!(download = %item.id, attempt = attempt + 1, "retrying failed download");
        match queue_service::resume(session, &item.id).await {
            Ok(()) => {
                let _ = ui_tx.send(NoticeKind::info(format!(
                    "Retrying {} (attempt {}/{})",
                    item.file_name,
                    attempt + 1,
                    policy.max_attempts
                )));
            }
            Err(err) => warn!(download = %item.id, error = %err, "automatic retry failed"),
        }
    }

    async fn check_stall(
        &mut self,
        session: &AppSession,
        item: &DownloadDto,
        settings: &AppSettings,
        ui_tx: &Sender<UiEvent>,
    ) {
        let now = Instant::now();
        let entry = self
            .stall
            .entry(item.id.clone())
            .or_insert((item.downloaded_bytes, now, 0));
        if entry.0 != item.downloaded_bytes || item.speed > 0 {
            *entry = (item.downloaded_bytes, now, 0);
            return;
        }
        let idle = now.duration_since(entry.1);
        if idle < Duration::from_secs(u64::from(settings.stall_timeout_secs)) || entry.2 >= 3 {
            return;
        }
        entry.2 += 1;
        entry.1 = now;
        info!(download = %item.id, seconds = idle.as_secs(), "download stalled; restarting");
        let _ = queue_service::pause(session, &item.id).await;
        let _ = queue_service::resume(session, &item.id).await;
        let _ = ui_tx.send(NoticeKind::info(format!(
            "Restarted a stalled download: {}",
            item.file_name
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_is_capped() {
        let policy = RetryPolicy::new(3);
        let first = policy.delay(0);
        let second = policy.delay(1);
        assert!(first >= Duration::from_secs(10));
        assert!(second > first);
        // Even at high attempt numbers the cap holds (plus the small spread).
        assert!(policy.delay(6) <= Duration::from_secs(360));
    }

    #[test]
    fn attempts_are_clamped_and_exhaust() {
        let policy = RetryPolicy::new(0);
        assert_eq!(policy.max_attempts, 1);
        assert!(policy.is_exhausted(1));
        assert!(!policy.is_exhausted(0));
        assert_eq!(RetryPolicy::new(99).max_attempts, 10);
    }
}
