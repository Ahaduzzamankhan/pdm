//! Loading indicators: shared decisions + element builders.
//!
//! Reuses the existing entity-isolated pulse/indeterminate views (see
//! `widgets.rs`) and the `pdm-ui` circular spinner so loaders never create
//! per-row frame loops in the root view. When a loader is hidden the
//! caller simply does not render it — GPUI then stops requesting frames
//! for it automatically.

use gpui::prelude::*;
use gpui::*;

use pdm_ui::Spinner;

/// Whether a looping indicator should animate: only while its work is
/// active and reduced motion is off.
pub(crate) fn should_animate(active: bool, reduced_motion: bool) -> bool {
    active && !reduced_motion
}

/// Circular spinner element (custom arc SVG, rotating via GPUI animation).
/// Renders a static arc when animation is disabled.
pub(crate) fn spinner_element(
    color: Hsla,
    size: Pixels,
    animate: bool,
    key: SharedString,
) -> AnyElement {
    Spinner::new(size, color)
        .id(key)
        .animate(animate)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // No `use super::*`: gpui::* would shadow plain `#[test]` expansion.
    use super::should_animate;

    #[test]
    fn loaders_only_animate_when_active_and_motion_allowed() {
        assert!(should_animate(true, false));
        assert!(!should_animate(true, true));
        assert!(!should_animate(false, false));
        assert!(!should_animate(false, true));
    }
}
