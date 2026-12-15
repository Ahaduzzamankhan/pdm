//! Entrance/exit transitions shared by dialogs, panels, menus and content
//! swaps. All of them are GPUI `with_animation` wrappers: GPUI requests
//! frames only while the animation runs, so a finished transition costs
//! zero repaints and idle views never redraw for motion.

use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use pdm_ui::motion;

/// Fade + slight rise entrance (ease-out). `rise_px` is the starting
/// downward offset that settles to 0.
pub(crate) fn enter<E>(
    el: E,
    key: SharedString,
    duration_ms: u64,
    reduced_motion: bool,
    rise_px: f32,
) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    el.with_animation(
        key,
        Animation::new(motion::duration(duration_ms, reduced_motion))
            .with_easing(motion::ease_out_cubic),
        move |this, delta| {
            this.opacity(delta)
                .relative()
                .top(px((1.0 - delta) * rise_px))
        },
    )
}

/// Fade-out exit (ease-in), for elements already on screen being dismissed.
pub(crate) fn fade_out<E>(
    el: E,
    key: SharedString,
    duration_ms: u64,
    reduced_motion: bool,
) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    el.with_animation(
        key,
        Animation::new(motion::duration(duration_ms, reduced_motion))
            .with_easing(motion::ease_in_cubic),
        |this, delta| this.opacity(1.0 - delta).relative().top(px(delta * 8.0)),
    )
}

/// One-shot opacity pulse around an arbitrary child (e.g. the completion
/// flash on a progress bar). Reduced motion renders the child unchanged.
pub(crate) fn pulse_once(
    child: AnyElement,
    key: SharedString,
    duration_ms: u64,
    reduced_motion: bool,
) -> AnyElement {
    if reduced_motion {
        return child;
    }
    div()
        .child(child)
        .with_animation(
            key,
            Animation::new(Duration::from_millis(duration_ms)).with_easing(motion::ease_in_out),
            |this, delta| this.opacity(0.55 + 0.45 * motion::pulse(delta)),
        )
        .into_any_element()
}
