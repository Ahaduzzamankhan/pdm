//! Concurrency admission for queued downloads.
//!
//! The scheduler owns no I/O: it answers "may another download start right
//! now?" and "which queued item is next?". The queue itself lives in the
//! application layer.

use crate::segments::MAX_CONNECTIONS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerConfig {
    pub max_concurrent: usize,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self { max_concurrent: 3 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueCandidate {
    /// Higher runs first.
    pub priority: i32,
    /// Epoch seconds; `None` means "as soon as possible".
    pub scheduled_for: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Scheduler {
    config: SchedulerConfig,
    running: usize,
}

impl Scheduler {
    pub fn new(config: SchedulerConfig) -> Self {
        Self { config, running: 0 }
    }

    pub fn max_concurrent(&self) -> usize {
        self.config.max_concurrent.max(1)
    }

    pub fn set_max_concurrent(&mut self, value: usize) {
        self.config.max_concurrent = value.clamp(1, MAX_CONNECTIONS as usize);
    }

    pub fn running(&self) -> usize {
        self.running
    }

    pub fn capacity_left(&self) -> usize {
        self.max_concurrent().saturating_sub(self.running)
    }

    pub fn is_full(&self) -> bool {
        self.capacity_left() == 0
    }

    /// Reserve a slot. Returns false when the scheduler is already saturated.
    pub fn acquire(&mut self) -> bool {
        if self.is_full() {
            return false;
        }
        self.running += 1;
        true
    }

    /// Release a slot when a download leaves the active set.
    pub fn release(&mut self) {
        self.running = self.running.saturating_sub(1);
    }

    /// Re-synchronise with the engine's actual active count.
    pub fn set_running(&mut self, running: usize) {
        self.running = running;
    }

    pub fn release_many(&mut self, count: usize) {
        self.running = self.running.saturating_sub(count);
    }

    /// Index of the next runnable queued item, if there is capacity.
    pub fn pick_next(&self, candidates: &[QueueCandidate], now: i64) -> Option<usize> {
        if self.is_full() {
            return None;
        }
        candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| candidate.scheduled_for.map(|at| at <= now).unwrap_or(true))
            .min_by_key(|(index, candidate)| {
                (
                    -candidate.priority,
                    candidate.scheduled_for.unwrap_or(0),
                    *index,
                )
            })
            .map(|(index, _)| index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_concurrency_limit() {
        let mut scheduler = Scheduler::new(SchedulerConfig { max_concurrent: 2 });
        assert!(scheduler.acquire());
        assert!(scheduler.acquire());
        assert!(!scheduler.acquire());
        assert!(scheduler.is_full());
        scheduler.release();
        assert_eq!(scheduler.capacity_left(), 1);
    }

    #[test]
    fn picks_highest_priority_runnable_item() {
        let scheduler = Scheduler::new(SchedulerConfig::default());
        let candidates = [
            QueueCandidate {
                priority: 0,
                scheduled_for: None,
            },
            QueueCandidate {
                priority: 5,
                scheduled_for: None,
            },
            QueueCandidate {
                priority: 9,
                scheduled_for: Some(4_000),
            },
        ];
        assert_eq!(scheduler.pick_next(&candidates, 1_000), Some(1));
        assert_eq!(scheduler.pick_next(&candidates, 5_000), Some(2));
    }

    #[test]
    fn returns_none_when_nothing_is_due_or_full() {
        let scheduler = Scheduler::new(SchedulerConfig::default());
        let candidates = [QueueCandidate {
            priority: 0,
            scheduled_for: Some(9_999),
        }];
        assert_eq!(scheduler.pick_next(&candidates, 1_000), None);

        let mut full = Scheduler::new(SchedulerConfig { max_concurrent: 1 });
        assert!(full.acquire());
        let due = [QueueCandidate {
            priority: 0,
            scheduled_for: None,
        }];
        assert_eq!(full.pick_next(&due, 1_000), None);
    }
}
