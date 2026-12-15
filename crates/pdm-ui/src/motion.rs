//! Motion tokens: the durations, easing curves and pulse shape every PDM
//! animation uses.
//!
//! Durations are deliberately short. Motion only smooths a surface that has
//! already rendered; it must never delay a click, a download or a repaint of
//! live progress. Callers pass the user's reduced-motion preference to
//! [`duration`], which collapses a transition to a single frame.
//!
//! Two animation mechanisms exist, by design:
//! - GPUI [`Animation`](gpui::Animation) via `with_animation` for one-shot
//!   entrances and looping indicators. GPUI only requests frames while the
//!   animation runs, so idle views cost nothing.
//! - [`AnimatedValue`] for state-driven interpolation (download progress,
//!   speeds, scroll offsets) where the target changes continuously and the
//!   displayed value must chase real engine data without ever inventing any.

use std::time::Duration;

/// Hover, press and menu feedback.
pub const FAST_MS: u64 = 120;
/// Button press-down feedback.
pub const PRESS_MS: u64 = 80;
/// Input focus ring transition.
pub const FOCUS_MS: u64 = 140;
/// Dropdown / context-menu entrance.
pub const DROPDOWN_MS: u64 = 140;
/// Tab / settings-section switching.
pub const TAB_MS: u64 = 160;
/// Notices and small status changes.
pub const BASE_MS: u64 = 180;
/// Page-content appearance.
pub const PAGE_MS: u64 = 200;
/// Dialogs and side panels.
pub const SLOW_MS: u64 = 220;
/// Toast entrance.
pub const TOAST_MS: u64 = 220;
/// Download progress smoothing window.
pub const PROGRESS_MS: u64 = 250;
/// Tooltip entrance.
pub const TOOLTIP_MS: u64 = 250;
/// Download completion pulse.
pub const COMPLETE_MS: u64 = 350;
/// One pass of a repeating loading indicator.
pub const LOOP_MS: u64 = 1400;
/// One revolution of the circular spinner.
pub const SPINNER_MS: u64 = 900;

/// Clamp an animation parameter to `0.0..=1.0`.
pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

/// Linear interpolation between `a` and `b` by `t` (clamped to `0.0..=1.0`).
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * clamp01(t)
}

/// Deceleration curve for entrances (fast start, soft finish).
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

/// Snappier deceleration for small surfaces.
pub fn ease_out_quad(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(2)
}

/// Acceleration curve for exits (slow start, fast finish).
pub fn ease_in_cubic(t: f32) -> f32 {
    clamp01(t).powi(3)
}

/// Symmetric curve for layout transitions and looping indicators.
pub fn ease_in_out(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

/// A 0 → 1 → 0 pulse from a 0..1 loop position.
pub fn pulse(t: f32) -> f32 {
    0.5 - 0.5 * (clamp01(t) * std::f32::consts::TAU).cos()
}

/// Duration for one transition. Reduced motion resolves to a single frame so
/// the surface still appears, just without movement.
pub fn duration(ms: u64, reduced: bool) -> Duration {
    Duration::from_millis(if reduced { 1 } else { ms })
}

/// Exponentially damped scalar used for progress/speed/scroll smoothing.
///
/// The value always chases a real target set by the caller (engine data,
/// wheel input); it never extrapolates or invents data. Movement is
/// monotonic — the value never overshoots the target — and it snaps to the
/// target once close enough, after which [`tick`](Self::tick) reports
/// "settled" so callers can stop requesting repaints entirely.
#[derive(Debug, Clone)]
pub struct AnimatedValue {
    current: f32,
    target: f32,
    tau: Duration,
}

impl AnimatedValue {
    /// A settled value at `value` with the default 90 ms time constant
    /// (reaches ~95% of a step change in ~270 ms).
    pub fn new(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            tau: Duration::from_millis(90),
        }
    }

    /// Override the damping time constant (smaller = snappier).
    pub fn with_tau(mut self, tau: Duration) -> Self {
        self.tau = tau;
        self
    }

    pub fn value(&self) -> f32 {
        self.current
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.current).abs() < 0.0005
    }

    /// Jump straight to `value` (no animation).
    pub fn snap(&mut self, value: f32) {
        if value.is_finite() {
            self.current = value;
            self.target = value;
        }
    }

    /// Aim at a new target. Non-finite targets are ignored.
    pub fn set_target(&mut self, value: f32) {
        if value.is_finite() {
            self.target = value;
        }
    }

    /// Advance toward the target by `dt`. Returns `true` while still
    /// animating. With reduced motion, snaps instantly and returns `false`.
    pub fn tick(&mut self, dt: Duration, reduced: bool) -> bool {
        if reduced {
            self.current = self.target;
            return false;
        }
        if self.is_settled() {
            self.current = self.target;
            return false;
        }
        let tau = self.tau.as_secs_f32().max(0.001);
        let k = 1.0 - (-dt.as_secs_f32() / tau).exp();
        self.current += (self.target - self.current) * k.clamp(0.0, 1.0);
        if self.is_settled() {
            self.current = self.target;
            return false;
        }
        true
    }
}

impl Default for AnimatedValue {
    fn default() -> Self {
        Self::new(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_is_one_frame() {
        assert_eq!(duration(220, true), Duration::from_millis(1));
        assert_eq!(duration(220, false), Duration::from_millis(220));
    }

    #[test]
    fn easing_endpoints_are_fixed() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_quad(0.0), 0.0);
        assert_eq!(ease_out_quad(1.0), 1.0);
        assert_eq!(ease_in_cubic(0.0), 0.0);
        assert_eq!(ease_in_cubic(1.0), 1.0);
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
    }

    #[test]
    fn easing_inputs_are_clamped() {
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        assert_eq!(ease_in_cubic(2.0), 1.0);
        assert_eq!(lerp(10.0, 20.0, 2.0), 20.0);
        assert_eq!(lerp(10.0, 20.0, -1.0), 10.0);
    }

    #[test]
    fn pulse_starts_and_ends_low() {
        assert!(pulse(0.0) < 0.01);
        assert!(pulse(0.5) > 0.99);
        assert!(pulse(1.0) < 0.01);
    }

    #[test]
    fn animated_value_converges_without_overshoot() {
        let mut v = AnimatedValue::new(0.0);
        v.set_target(1.0);
        let mut prev = v.value();
        for _ in 0..200 {
            let animating = v.tick(Duration::from_millis(16), false);
            assert!(v.value() >= prev, "must be monotonic");
            assert!(v.value() <= 1.0, "must never overshoot");
            prev = v.value();
            if !animating {
                break;
            }
        }
        assert_eq!(v.value(), 1.0);
        assert!(v.is_settled());
    }

    #[test]
    fn animated_value_reduced_motion_snaps() {
        let mut v = AnimatedValue::new(0.0);
        v.set_target(0.75);
        assert!(!v.tick(Duration::from_millis(16), true));
        assert_eq!(v.value(), 0.75);
    }

    #[test]
    fn animated_value_retargets_mid_flight() {
        let mut v = AnimatedValue::new(0.0);
        v.set_target(1.0);
        v.tick(Duration::from_millis(50), false);
        let mid = v.value();
        assert!(mid > 0.0 && mid < 1.0);
        v.set_target(0.0);
        for _ in 0..200 {
            if !v.tick(Duration::from_millis(16), false) {
                break;
            }
        }
        assert_eq!(v.value(), 0.0);
    }

    #[test]
    fn animated_value_ignores_non_finite_targets() {
        let mut v = AnimatedValue::new(0.5);
        v.set_target(f32::NAN);
        v.set_target(f32::INFINITY);
        assert_eq!(v.target(), 0.5);
        v.snap(f32::NAN);
        assert_eq!(v.value(), 0.5);
    }
}
