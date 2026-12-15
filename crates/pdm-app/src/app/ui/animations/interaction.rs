//! Small interaction-motion helpers: color interpolation for state-driven
//! surfaces (checkboxes, nav indicators) whose colors change instantly in
//! GPUI's style system. Lerping the color over the FAST token duration
//! turns those flips into short, reversible transitions without any
//! per-frame state in the view.

use gpui::*;
use pdm_ui::motion;

/// Linear interpolation between two colors (per-channel, clamped).
pub(crate) fn lerp_color(from: Hsla, to: Hsla, t: f32) -> Hsla {
    Hsla {
        h: motion::lerp(from.h, to.h, t),
        s: motion::lerp(from.s, to.s, t),
        l: motion::lerp(from.l, to.l, t),
        a: motion::lerp(from.a, to.a, t),
    }
}

#[cfg(test)]
mod tests {
    // NOTE: no `use super::*` here — gpui::* re-exports a `test` attribute
    // macro that breaks plain `#[test]` expansion (recursion limit).
    use super::lerp_color;
    use gpui::Hsla;

    fn color(h: f32, s: f32, l: f32, a: f32) -> Hsla {
        Hsla { h, s, l, a }
    }

    #[test]
    fn lerp_endpoints_match() {
        let a = color(0.5, 0.2, 0.1, 1.0);
        let b = color(0.7, 0.4, 0.9, 0.5);
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
    }

    #[test]
    fn lerp_midpoint_is_average() {
        let a = color(0.0, 0.0, 0.0, 0.0);
        let b = color(1.0, 1.0, 1.0, 1.0);
        let m = lerp_color(a, b, 0.5);
        assert_eq!(m, color(0.5, 0.5, 0.5, 0.5));
    }

    #[test]
    fn lerp_clamps_overshoot_t() {
        let a = color(0.0, 0.0, 0.0, 1.0);
        let b = color(1.0, 1.0, 1.0, 1.0);
        assert_eq!(lerp_color(a, b, 2.0), b);
        assert_eq!(lerp_color(a, b, -1.0), a);
    }
}
