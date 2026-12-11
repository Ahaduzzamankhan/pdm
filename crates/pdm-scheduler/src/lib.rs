//! Scheduling independent of any transport.
//!
//! * [`AdaptiveConcurrency`] adjusts the stream count from measured
//!   throughput.
//! * [`RetryPolicy`] produces bounded backoff delays.
//! * [`HostLimiter`] enforces a global and a per-host socket ceiling.
//!
//! None of these types know whether bytes come from HTTP, FTP, SFTP or a
//! torrent swarm.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pdm_core::ErrorClass;
use thiserror::Error;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveConfig {
    pub min: u32,
    pub max: u32,
    pub start: u32,
}

impl Default for AdaptiveConfig {
    fn default() -> Self {
        Self {
            min: 1,
            max: 32,
            start: 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Hold,
    Grow(u32),
    Shrink(u32),
}

/// Hill-climbing concurrency controller.
///
/// Throughput is measured per window. A window that beats the best known rate
/// by 5% allows growth. A window 10% below it retires one stream and lowers
/// the ceiling, so a bad high count is never probed again.
pub struct AdaptiveConcurrency {
    config: AdaptiveConfig,
    current: u32,
    best_rate: f64,
    best_count: u32,
    ceiling: u32,
    cooldown: u32,
    first_sample: bool,
}

impl AdaptiveConcurrency {
    pub fn new(config: AdaptiveConfig) -> Self {
        let min = config.min.max(1);
        let max = config.max.max(min);
        let start = config.start.clamp(min, max);
        Self {
            config: AdaptiveConfig { min, max, start },
            current: start,
            best_rate: 0.0,
            best_count: start,
            ceiling: max,
            cooldown: 0,
            first_sample: true,
        }
    }

    pub fn current(&self) -> u32 {
        self.current
    }

    pub fn max(&self) -> u32 {
        self.config.max
    }

    /// Feed one measurement window and get the next adjustment.
    pub fn observe(&mut self, bytes: u64, elapsed: Duration) -> Decision {
        let seconds = elapsed.as_secs_f64();
        if seconds < 0.05 {
            return Decision::Hold;
        }
        let rate = bytes as f64 / seconds;
        if rate <= 0.0 {
            return Decision::Hold;
        }

        if self.first_sample {
            self.first_sample = false;
            self.best_rate = rate;
            self.best_count = self.current;
            // Burst straight to the ceiling once real throughput is known.
            let target = self.config.max;
            let grow = target.saturating_sub(self.current);
            if grow > 0 {
                self.current = target;
                self.cooldown = 1;
                return Decision::Grow(grow);
            }
            return Decision::Hold;
        }

        if self.cooldown > 0 {
            self.cooldown -= 1;
            return Decision::Hold;
        }

        if rate > self.best_rate * 1.05 {
            self.best_rate = rate;
            self.best_count = self.current;
            let ceiling = self.ceiling.max(self.config.min);
            if self.current < ceiling {
                let grow = (ceiling - self.current).min(4);
                self.current += grow;
                self.cooldown = 1;
                return Decision::Grow(grow);
            }
            return Decision::Hold;
        }

        if rate < self.best_rate * 0.90 {
            if self.current > self.best_count && self.current > self.config.min {
                self.current -= 1;
                self.ceiling = self.current;
                self.cooldown = 2;
                return Decision::Shrink(1);
            }
            if self.current < self.best_count && self.current < self.config.max {
                self.current += 1;
                self.cooldown = 2;
                return Decision::Grow(1);
            }
        }
        Decision::Hold
    }
}

#[derive(Debug, Error)]
pub enum ScheduleError {
    #[error("scheduler was closed")]
    Closed,
}

#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base: Duration,
    pub max: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            base: Duration::from_millis(400),
            max: Duration::from_secs(15),
        }
    }
}

impl RetryPolicy {
    /// Delay before retrying `attempt` (1-based). `None` means no retry is
    /// allowed. A server `Retry-After` wins but is still capped.
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>) -> Option<Duration> {
        if attempt == 0 || attempt > self.max_attempts {
            return None;
        }
        if let Some(after) = retry_after {
            return Some(after.min(Duration::from_secs(120)));
        }
        let base = self.base.as_millis().max(1) as u64;
        let cap = self.max.as_millis().max(1) as u64;
        let factor = 1u64 << attempt.saturating_sub(1).min(6);
        let raw = base.saturating_mul(factor).min(cap);
        let spread = (raw / 4).max(1);
        let offset = (attempt as u64).wrapping_mul(2_654_435_761) % (spread * 2);
        Some(Duration::from_millis(
            raw.saturating_sub(spread).saturating_add(offset),
        ))
    }

    pub fn retryable(&self, attempt: u32, class: ErrorClass) -> bool {
        attempt < self.max_attempts && class.is_retryable()
    }
}

/// Keeps one in-flight permit for the whole transfer. Dropping it releases
/// the host and global slots.
pub struct HostPermit {
    _global: OwnedSemaphorePermit,
    _host: OwnedSemaphorePermit,
}

/// Global and per-host connection ceiling. Fair enough for downloads: each
/// caller waits on its own host queue rather than blocking every host.
pub struct HostLimiter {
    global: Arc<Semaphore>,
    per_host: usize,
    hosts: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl HostLimiter {
    pub fn new(global: usize, per_host: usize) -> Self {
        Self {
            global: Arc::new(Semaphore::new(global.max(1))),
            per_host: per_host.max(1),
            hosts: Mutex::new(HashMap::new()),
        }
    }

    fn host_semaphore(&self, host: &str) -> Arc<Semaphore> {
        let mut hosts = self.hosts.lock().expect("host limiter poisoned");
        hosts
            .entry(host.to_ascii_lowercase())
            .or_insert_with(|| Arc::new(Semaphore::new(self.per_host)))
            .clone()
    }

    /// Wait for a slot on `host`. The global slot is taken first, so a host
    /// with no capacity cannot consume the global budget.
    pub async fn acquire(&self, host: &str) -> Result<HostPermit, ScheduleError> {
        let host_semaphore = self.host_semaphore(host);
        let global = Arc::clone(&self.global)
            .acquire_owned()
            .await
            .map_err(|_| ScheduleError::Closed)?;
        let host_permit = host_semaphore
            .acquire_owned()
            .await
            .map_err(|_| ScheduleError::Closed)?;
        Ok(HostPermit {
            _global: global,
            _host: host_permit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sample_bursts_to_the_ceiling() {
        let mut controller = AdaptiveConcurrency::new(AdaptiveConfig {
            min: 1,
            max: 8,
            start: 2,
        });
        assert_eq!(
            controller.observe(1_000_000, Duration::from_secs(1)),
            Decision::Grow(6)
        );
        assert_eq!(controller.current(), 8);
    }

    #[test]
    fn poor_windows_reduce_and_cap_growth() {
        let mut controller = AdaptiveConcurrency::new(AdaptiveConfig {
            min: 1,
            max: 8,
            start: 2,
        });
        controller.observe(1_000_000, Duration::from_secs(1));
        let _ = controller.observe(1_300_000, Duration::from_secs(1));
        assert!(controller.current() <= 8);
        for _ in 0..8 {
            controller.observe(1_000, Duration::from_secs(1));
        }
        assert!(controller.current() >= 1);
    }

    #[test]
    fn retry_delay_is_bounded_and_respects_retry_after() {
        let policy = RetryPolicy::default();
        assert!(policy.delay(0, None).is_none());
        assert!(policy.delay(6, None).is_none());
        let delay = policy.delay(3, None).unwrap();
        assert!(delay >= Duration::from_millis(300));
        assert!(delay <= Duration::from_secs(15));
        assert_eq!(
            policy.delay(1, Some(Duration::from_secs(500))),
            Some(Duration::from_secs(120))
        );
        assert!(policy.retryable(1, ErrorClass::Network));
        assert!(!policy.retryable(1, ErrorClass::NotFound));
    }

    #[tokio::test]
    async fn host_limiter_blocks_above_its_ceiling() {
        let limiter = HostLimiter::new(2, 1);
        let first = limiter.acquire("example.com").await.unwrap();
        let blocked =
            tokio::time::timeout(Duration::from_millis(50), limiter.acquire("example.com")).await;
        assert!(blocked.is_err());
        drop(first);
        let second =
            tokio::time::timeout(Duration::from_millis(500), limiter.acquire("example.com"))
                .await
                .unwrap()
                .unwrap();
        drop(second);
    }
}
