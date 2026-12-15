//! Smooth scrolling: an exponentially damped offset controller per scroll
//! container.
//!
//! GPUI applies wheel deltas instantly. This controller instead accumulates
//! wheel/trackpad deltas into a target offset and eases the displayed offset
//! toward it, which gives mouse wheels a short glide and keeps trackpad
//! input responsive (events keep retargeting while moving). Movement is
//! monotonic — the offset never overshoots either bound — and the
//! controller reports "settled" so callers stop requesting frames.
//!
//! Offsets follow GPUI's convention: `0` at the top, increasingly negative
//! when scrolled down. External offset changes (scrollbar drags, keyboard
//! navigation, resizes) are handled by [`SmoothScroll::sync`] from the
//! wheel handler whenever the controller is idle, so the animation never
//! fights the user.

use std::time::{Duration, Instant};

/// Which scroll container a controller belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollKind {
    MainList,
    Sidebar,
    Settings,
    AddDialog,
    BatchDialog,
    HistoryDialog,
    Details,
}

/// Damping time constant for scroll easing. ~90 ms feels native for both
/// wheel glides and trackpad follow-through without long trailing motion.
const TAU: Duration = Duration::from_millis(90);

/// Maximum distance (px) the target may lead the current offset. Bounds the
/// glide after a burst of rapid wheel events so the view never feels like
/// it is chasing a far-away destination.
const MAX_LEAD_PX: f32 = 1800.0;

#[derive(Debug, Clone)]
pub struct SmoothScroll {
    current: f32,
    target: f32,
    active: bool,
    last_tick: Instant,
}

impl Default for SmoothScroll {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothScroll {
    pub fn new() -> Self {
        Self {
            current: 0.0,
            target: 0.0,
            active: false,
            last_tick: Instant::now(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Current displayed offset (GPUI convention: ≤ 0).
    pub fn offset(&self) -> f32 {
        self.current
    }

    /// Re-sync to an externally changed offset (idle controller only).
    pub fn sync(&mut self, offset: f32) {
        if offset.is_finite() {
            self.current = offset;
            self.target = offset;
            self.active = false;
        }
    }

    /// Fold one wheel delta (already converted to pixels) into the target.
    /// `max_scroll` is the maximum positive scroll amount, so the target is
    /// clamped to `-max_scroll..=0`. Returns `true` when the event was
    /// consumed (the caller then applies the animated offset itself).
    pub fn on_wheel(&mut self, delta_y: f32, max_scroll: f32, sensitivity: f32) -> bool {
        if !delta_y.is_finite() || max_scroll <= 0.0 {
            return false;
        }
        let mut next = self.target + delta_y * sensitivity.max(0.05);
        // Bound the lead over the current position (no runaway glides).
        let lead = next - self.current;
        if lead.abs() > MAX_LEAD_PX {
            next = self.current + lead.signum() * MAX_LEAD_PX;
        }
        self.target = next.clamp(-max_scroll, 0.0);
        // NOTE: intentionally do not reset last_tick here. Wheel events can
        // arrive faster than frames; resetting the clock per event made
        // dt ≈ 0 (frozen offset) followed by a catch-up jump — visible
        // shaking. tick() alone owns the clock.
        self.active = (self.target - self.current).abs() >= 0.5;
        true
    }

    /// Clamp current/target into `-max_scroll..=0` (content height shrank
    /// or GPUI clamped the real offset below our target).
    pub fn clamp_to(&mut self, max_scroll: f32) {
        if max_scroll > 0.0 {
            self.current = self.current.clamp(-max_scroll, 0.0);
            self.target = self.target.clamp(-max_scroll, 0.0);
        }
    }

    /// Adopt GPUI's actual offset when it diverges from ours (its layout
    /// clamp, scrollbar drags, keyboard scrolling), keeping the target
    /// clamped. Prevents the easing loop fighting GPUI's own clamping,
    /// which otherwise oscillates as a shake near the scroll bounds.
    pub fn reconcile(&mut self, actual: f32, max_scroll: f32) {
        if actual.is_finite() && (actual - self.current).abs() > 2.0 {
            self.current = actual;
        }
        self.clamp_to(max_scroll);
    }

    /// Advance toward the target using wall-clock elapsed time. Returns
    /// `true` while still animating.
    pub fn tick(&mut self, reduced_motion: bool) -> bool {
        let dt = self.last_tick.elapsed();
        self.last_tick = Instant::now();
        self.tick_dt(dt, reduced_motion)
    }

    /// Advance toward the target by an explicit `dt` (used by tests for
    /// deterministic stepping). With reduced motion the offset snaps and
    /// animation stops.
    pub fn tick_dt(&mut self, dt: Duration, reduced_motion: bool) -> bool {
        if !self.active {
            return false;
        }
        if reduced_motion {
            self.current = self.target;
            self.active = false;
            return false;
        }
        let k = 1.0 - (-dt.as_secs_f32() / TAU.as_secs_f32()).exp();
        self.current += (self.target - self.current) * k.clamp(0.0, 1.0);
        if (self.target - self.current).abs() < 0.5 {
            self.current = self.target;
            self.active = false;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_down_moves_target_negative_and_settles() {
        let mut s = SmoothScroll::new();
        assert!(s.on_wheel(-120.0, 1000.0, 1.0));
        assert!(s.is_active());
        for _ in 0..200 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!(!s.is_active());
        assert!((s.offset() - (-120.0)).abs() < 0.001);
    }

    #[test]
    fn target_is_clamped_to_bounds() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-5000.0, 300.0, 1.0);
        for _ in 0..300 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!((s.offset() - (-300.0)).abs() < 0.001);
        // Scrolling back up past the top clamps at 0.
        s.on_wheel(5000.0, 300.0, 1.0);
        for _ in 0..300 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!((s.offset() - 0.0).abs() < 0.001);
    }

    #[test]
    fn rapid_events_do_not_overshoot() {
        let mut s = SmoothScroll::new();
        let mut prev = s.offset();
        for _ in 0..50 {
            s.on_wheel(-100.0, 10_000.0, 1.0);
            for _ in 0..10 {
                s.tick_dt(Duration::from_millis(16), false);
                assert!(s.offset() <= prev + 0.001, "monotonic downward only");
                assert!(s.offset() >= -10_000.0);
                prev = s.offset();
            }
        }
    }

    #[test]
    fn sensitivity_scales_delta() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-100.0, 1000.0, 1.5);
        for _ in 0..300 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!((s.offset() - (-150.0)).abs() < 0.001);
    }

    #[test]
    fn reduced_motion_snaps_immediately() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-200.0, 1000.0, 1.0);
        assert!(!s.tick_dt(Duration::from_millis(16), true));
        assert_eq!(s.offset(), -200.0);
        assert!(!s.is_active());
    }

    #[test]
    fn sync_cancels_animation() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-200.0, 1000.0, 1.0);
        assert!(s.is_active());
        s.sync(-40.0);
        assert!(!s.is_active());
        assert_eq!(s.offset(), -40.0);
    }

    #[test]
    fn clamp_to_shrinking_bounds() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-500.0, 1000.0, 1.0);
        s.tick_dt(Duration::from_millis(16), false);
        s.clamp_to(120.0);
        assert!(s.offset() >= -120.0);
        for _ in 0..300 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!((s.offset() - (-120.0)).abs() < 0.001);
    }

    #[test]
    fn reconcile_adopts_external_offset() {
        let mut s = SmoothScroll::new();
        s.on_wheel(-400.0, 1000.0, 1.0);
        s.tick_dt(Duration::from_millis(16), false);
        // GPUI clamped the real offset to -100 (e.g. content shrank).
        s.reconcile(-100.0, 100.0);
        assert_eq!(s.offset(), -100.0);
        for _ in 0..300 {
            if !s.tick_dt(Duration::from_millis(16), false) {
                break;
            }
        }
        assert!((s.offset() - (-100.0)).abs() < 0.001);
    }

    #[test]
    fn zero_max_scroll_consumes_nothing() {
        let mut s = SmoothScroll::new();
        assert!(!s.on_wheel(-100.0, 0.0, 1.0));
        assert!(!s.is_active());
    }
}
