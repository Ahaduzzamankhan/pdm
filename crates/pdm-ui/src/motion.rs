//! Motion tokens: the durations, easing curves and pulse shape every PDM
//! animation uses.
//!
//! Durations are deliberately short. Motion only smooths a surface that has
//! already rendered; it must never delay a click, a download or a repaint of
//! live progress. Callers pass the user's reduced-motion preference to
//! [`duration`], which collapses a transition to a single frame.

use std::time::Duration;

/// Hover, press and menu feedback.
pub const FAST_MS: u64 = 120;
/// Notices and small status changes.
pub const BASE_MS: u64 = 180;
/// Dialogs and side panels.
pub const SLOW_MS: u64 = 220;
/// One pass of a repeating loading indicator.
pub const LOOP_MS: u64 = 1400;

/// Deceleration curve for entrances (fast start, soft finish).
pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Snappier deceleration for small surfaces.
pub fn ease_out_quad(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(2)
}

/// Symmetric curve for looping indicators.
pub fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

/// A 0 → 1 → 0 pulse from a 0..1 loop position.
pub fn pulse(t: f32) -> f32 {
    0.5 - 0.5 * (t * std::f32::consts::TAU).cos()
}

/// Duration for one transition. Reduced motion resolves to a single frame so
/// the surface still appears, just without movement.
pub fn duration(ms: u64, reduced: bool) -> Duration {
    Duration::from_millis(if reduced { 1 } else { ms })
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
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
    }

    #[test]
    fn pulse_starts_and_ends_low() {
        assert!(pulse(0.0) < 0.01);
        assert!(pulse(0.5) > 0.99);
        assert!(pulse(1.0) < 0.01);
    }
}
