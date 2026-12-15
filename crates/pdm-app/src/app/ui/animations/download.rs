//! Download-state animation: smoothed display values driven by real engine
//! data.
//!
//! The engine reports progress/speed/status through `UiEvent`s on its own
//! cadence. Rendering those raw values makes bars step and numbers jump.
//! This animator keeps one exponentially damped value per download for the
//! displayed fraction and speed, ticked from the app's existing 120 ms
//! poll loop — no extra threads, no per-row repaint loops, and the values
//! always converge to (never invent) the engine's numbers. It also tracks
//! status-change times so rows can pulse briefly on transitions such as
//! completion.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use pdm_ui::motion::AnimatedValue;

use crate::models::DownloadDto;

/// Per-download display smoothing + status-change tracking.
#[derive(Debug, Default)]
pub struct DownloadAnimator {
    fractions: HashMap<String, AnimatedValue>,
    speeds: HashMap<String, AnimatedValue>,
    status_seen: HashMap<String, String>,
    status_changed_at: HashMap<String, Instant>,
}

impl DownloadAnimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance every known download toward its current engine values.
    /// Returns `true` while any displayed value is still converging.
    /// Entries for downloads that no longer exist are pruned.
    pub fn tick(&mut self, items: &[DownloadDto], dt: Duration, reduced: bool) -> bool {
        let mut animating = false;
        let mut live: Vec<&str> = Vec::with_capacity(items.len());
        for item in items {
            live.push(item.id.as_str());
            let raw_fraction = crate::format::progress_of(item.downloaded_bytes, item.total_bytes)
                .clamp(0.0, 1.0) as f32;
            let fraction = self
                .fractions
                .entry(item.id.clone())
                .or_insert_with(|| AnimatedValue::new(raw_fraction));
            fraction.set_target(raw_fraction);
            animating |= fraction.tick(dt, reduced);

            let raw_speed = item.speed.max(0) as f32;
            let speed = self
                .speeds
                .entry(item.id.clone())
                .or_insert_with(|| AnimatedValue::new(raw_speed));
            speed.set_target(raw_speed);
            animating |= speed.tick(dt, reduced);

            match self.status_seen.get(&item.id) {
                Some(seen) if seen == &item.status => {}
                _ => {
                    self.status_seen
                        .insert(item.id.clone(), item.status.clone());
                    self.status_changed_at
                        .insert(item.id.clone(), Instant::now());
                }
            }
        }
        self.fractions.retain(|id, _| live.contains(&id.as_str()));
        self.speeds.retain(|id, _| live.contains(&id.as_str()));
        self.status_seen.retain(|id, _| live.contains(&id.as_str()));
        self.status_changed_at
            .retain(|id, _| live.contains(&id.as_str()));
        animating
    }

    /// Smoothed progress fraction for display; falls back to the raw value
    /// for downloads not yet seen by the animator.
    pub fn fraction(&self, id: &str, actual: f64) -> f64 {
        match self.fractions.get(id) {
            Some(v) => (v.value() as f64).clamp(0.0, 1.0),
            None => actual.clamp(0.0, 1.0),
        }
    }

    /// Smoothed speed (bytes/sec) for display.
    pub fn speed(&self, id: &str, actual: i64) -> i64 {
        match self.speeds.get(id) {
            Some(v) => v.value().round().max(0.0) as i64,
            None => actual.max(0),
        }
    }

    /// How long ago this download's status last changed.
    pub fn status_age(&self, id: &str) -> Option<Duration> {
        self.status_changed_at.get(id).map(|t| t.elapsed())
    }

    /// True when the status changed within `within` (drives the completion
    /// pulse; callers also gate on reduced motion).
    pub fn just_changed(&self, id: &str, within: Duration) -> bool {
        self.status_age(id).is_some_and(|age| age < within)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dto(id: &str, downloaded: i64, total: Option<i64>, status: &str) -> DownloadDto {
        DownloadDto {
            id: id.to_string(),
            url: format!("https://example.com/{id}"),
            final_url: None,
            file_name: format!("{id}.bin"),
            destination: String::new(),
            directory: String::new(),
            category_id: None,
            category: None,
            total_bytes: total,
            downloaded_bytes: downloaded,
            status: status.to_string(),
            error: None,
            supports_ranges: false,
            connections: 0,
            active_connections: 0,
            speed: 1024,
            eta_secs: None,
            created_at: String::new(),
            started_at: None,
            completed_at: None,
            scheduled_at: None,
            queued: false,
            segments: Vec::new(),
            mirrors: Vec::new(),
            speed_limit: None,
        }
    }

    #[test]
    fn fraction_converges_to_engine_value() {
        let mut anim = DownloadAnimator::new();
        let items = vec![dto("a", 50, Some(100), "downloading")];
        anim.tick(&items, Duration::from_millis(16), false);
        // First sight initializes at the actual value (no fake 0% start).
        assert_eq!(anim.fraction("a", 0.5), 0.5);
        assert_eq!(anim.speed("a", 1024), 1024);

        let items = vec![dto("a", 90, Some(100), "downloading")];
        let mut guard = 0;
        while anim.tick(&items, Duration::from_millis(16), false) {
            guard += 1;
            assert!(guard < 500, "must settle");
        }
        assert!((anim.fraction("a", 0.9) - 0.9).abs() < 0.001);
    }

    #[test]
    fn reduced_motion_snaps() {
        let mut anim = DownloadAnimator::new();
        anim.tick(
            &[dto("a", 0, Some(100), "downloading")],
            Duration::from_millis(16),
            false,
        );
        let items = vec![dto("a", 80, Some(100), "downloading")];
        assert!(!anim.tick(&items, Duration::from_millis(16), true));
        assert!((anim.fraction("a", 0.8) - 0.8).abs() < 0.001);
    }

    #[test]
    fn removed_downloads_are_pruned() {
        let mut anim = DownloadAnimator::new();
        anim.tick(
            &[dto("a", 1, Some(2), "downloading")],
            Duration::from_millis(16),
            false,
        );
        anim.tick(&[], Duration::from_millis(16), false);
        assert!(!anim.fractions.contains_key("a"));
        assert_eq!(anim.fraction("a", 0.25), 0.25);
    }

    #[test]
    fn status_change_is_timestamped() {
        let mut anim = DownloadAnimator::new();
        anim.tick(
            &[dto("a", 1, Some(2), "downloading")],
            Duration::from_millis(16),
            false,
        );
        assert!(anim.just_changed("a", Duration::from_secs(5)));
        anim.tick(
            &[dto("a", 2, Some(2), "completed")],
            Duration::from_millis(16),
            false,
        );
        assert!(anim.just_changed("a", Duration::from_secs(5)));
        assert!(!anim.just_changed("missing", Duration::from_secs(5)));
    }
}
