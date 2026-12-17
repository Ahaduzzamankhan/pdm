//! Hand-written button: variants (primary/ghost/secondary/danger), sizes,
//! icon+label, disabled/selected/loading states, 6px default radius.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::*;

use crate::icon::{Icon, IconName};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Ghost,
    Secondary,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Size {
    Default,
    Small,
    XSmall,
}

type ClickHandler = Arc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button element. Build fluently:
/// `Button::new("id").primary().small().icon(IconName::Plus).label("Add")
/// .on_click(cx.listener(|this, _, _, cx| ...))`
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<IconName>,
    variant: Variant,
    size: Size,
    compact: bool,
    disabled: bool,
    selected: bool,
    loading: bool,
    radius: Pixels,
    #[allow(dead_code)]
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            variant: Variant::Ghost,
            size: Size::Default,
            compact: false,
            disabled: false,
            selected: false,
            loading: false,
            radius: px(6.0),
            tooltip: None,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.variant = Variant::Secondary;
        self
    }

    pub fn danger(mut self) -> Self {
        self.variant = Variant::Danger;
        self
    }

    pub fn small(mut self) -> Self {
        self.size = Size::Small;
        self
    }

    pub fn xsmall(mut self) -> Self {
        self.size = Size::XSmall;
        self
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// Show a small hover tip with this text.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Arc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        let transparent = Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: 0.0,
        };
        let (bg, fg, hover_bg, active_bg, border) = match self.variant {
            Variant::Primary => (
                theme.button_primary,
                theme.button_primary_foreground,
                theme.button_primary_hover,
                theme.button_primary_active,
                theme.button_primary,
            ),
            Variant::Secondary => (
                theme.button_secondary,
                theme.button_secondary_foreground,
                theme.button_secondary_hover,
                theme.button_secondary_active,
                theme.border,
            ),
            Variant::Danger => (
                theme.button_danger,
                theme.button_danger_foreground,
                theme.button_danger_hover,
                theme.button_danger_active,
                theme.button_danger,
            ),
            Variant::Ghost => {
                if self.selected {
                    (
                        theme.accent,
                        theme.accent_foreground,
                        theme.primary.opacity(0.20),
                        theme.primary.opacity(0.30),
                        transparent,
                    )
                } else {
                    (
                        transparent,
                        theme.foreground,
                        theme.list_hover,
                        theme.list_active,
                        transparent,
                    )
                }
            }
        };
        let (height, text_size, icon_size, pad_x) = match self.size {
            Size::Default => (
                px(30.0),
                px(13.0),
                px(15.0),
                if self.compact { px(8.0) } else { px(10.0) },
            ),
            Size::Small => (
                px(26.0),
                px(12.0),
                px(14.0),
                if self.compact { px(6.0) } else { px(9.0) },
            ),
            Size::XSmall => (
                px(22.0),
                px(11.0),
                px(12.0),
                if self.compact { px(4.0) } else { px(7.0) },
            ),
        };

        let mut el = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .h(height)
            .px(pad_x)
            .rounded(self.radius)
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(text_size)
            .font_weight(FontWeight::MEDIUM)
            .flex_shrink_0();
        if !self.disabled {
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg));
        } else {
            el = el.opacity(0.45);
        }
        let icon = if self.loading {
            Some(IconName::LoaderCircle)
        } else {
            self.icon
        };
        if let Some(icon) = icon {
            el = el.child(Icon::new(icon).text_color(fg).w(icon_size).h(icon_size));
        }
        if let Some(label) = self.label.clone() {
            el = el.child(div().child(label));
        }
        if !self.disabled
            && let Some(handler) = self.on_click.clone()
        {
            el = el.on_click(move |event, window, cx| handler(event, window, cx));
        }
        if let Some(tooltip) = self.tooltip.clone() {
            el = el.tooltip(tooltip_builder(tooltip));
        }
        el
    }
}

/// Build the hover tip view used by buttons and small controls.
pub fn tooltip_builder(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text: SharedString = text.into();
    move |_, cx| AnyView::from(cx.new(|_| TooltipView { text: text.clone() }))
}

struct TooltipView {
    text: SharedString,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        div()
            .px_2()
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .text_color(theme.foreground)
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .shadow_lg()
            .child(self.text.clone())
    }
}
