//! Circular loading spinner built on the custom `spinner-arc` SVG asset.
//!
//! Rotation uses GPUI's `with_animation` + `Transformation::rotate`, which
//! only requests frames while the spinner is mounted. When `animate` is
//! false (reduced motion or hidden), a static arc is rendered and no
//! frames are requested at all.

use std::time::Duration;

use gpui::prelude::*;
use gpui::*;

use crate::icon::IconName;

/// A small rotating arc indicating indeterminate work.
#[derive(IntoElement)]
pub struct Spinner {
    id: SharedString,
    color: Hsla,
    size: Pixels,
    animate: bool,
}

impl Spinner {
    pub fn new(size: Pixels, color: Hsla) -> Self {
        Self {
            id: SharedString::from("spinner"),
            color,
            size,
            animate: true,
        }
    }

    /// Element id scoping the rotation animation state. Multiple spinners
    /// may share the default id (they rotate in sync); give distinct ids
    /// when independent phases matter.
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
    }

    pub fn animate(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let arc = gpui::svg()
            .path(IconName::SpinnerArc.path())
            .w(self.size)
            .h(self.size)
            .text_color(self.color);
        if !self.animate {
            return arc.into_any_element();
        }
        arc.with_animation(
            self.id,
            Animation::new(Duration::from_millis(crate::motion::SPINNER_MS)).repeat(),
            |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
    }
}
