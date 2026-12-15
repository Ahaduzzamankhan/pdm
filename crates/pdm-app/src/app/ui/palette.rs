#![allow(unused_imports)]
//! Semantic color palette derived from the active `pdm-ui` theme.

use gpui::*;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) background: Hsla,
    pub(crate) surface: Hsla,
    pub(crate) surface_raised: Hsla,
    pub(crate) secondary: Hsla,
    pub(crate) sidebar: Hsla,
    pub(crate) border: Hsla,
    pub(crate) border_subtle: Hsla,
    pub(crate) text: Hsla,
    pub(crate) faint: Hsla,
    pub(crate) muted_text: Hsla,
    pub(crate) primary: Hsla,
    pub(crate) primary_fg: Hsla,
    pub(crate) accent: Hsla,
    pub(crate) accent_fg: Hsla,
    pub(crate) hover: Hsla,
    pub(crate) selected: Hsla,
    pub(crate) success: Hsla,
    pub(crate) warning: Hsla,
    pub(crate) danger: Hsla,
    pub(crate) danger_fg: Hsla,
    pub(crate) info: Hsla,
    pub(crate) violet: Hsla,
    pub(crate) indigo: Hsla,
    pub(crate) chart_1: Hsla,
    pub(crate) chart_2: Hsla,
}

impl Palette {
    pub(crate) fn from_theme(cx: &App) -> Self {
        let t = cx
            .try_global::<pdm_ui::Theme>()
            .cloned()
            .unwrap_or_default();
        Self {
            background: t.background,
            surface: t.list,
            surface_raised: t.surface_raised,
            secondary: t.secondary,
            sidebar: t.sidebar,
            border: t.border,
            border_subtle: t.border_subtle,
            text: t.foreground,
            faint: t.muted_foreground,
            muted_text: t.muted_text,
            primary: t.primary,
            primary_fg: t.primary_foreground,
            accent: t.accent,
            accent_fg: t.accent_foreground,
            hover: t.list_hover,
            selected: t.list_active,
            success: t.success,
            warning: t.warning,
            danger: t.danger,
            danger_fg: t.danger_foreground,
            info: t.info,
            violet: t.violet,
            indigo: t.indigo,
            chart_1: t.chart_1,
            chart_2: t.chart_2,
        }
    }

    pub(crate) fn status_color(&self, status: &str) -> Hsla {
        match status {
            "downloading" => self.primary,
            "connecting" => self.warning,
            "queued" => self.faint,
            "paused" | "canceled" => self.warning,
            "completed" => self.success,
            "failed" => self.danger,
            _ => self.faint,
        }
    }
}

pub(crate) fn overlay_color() -> Hsla {
    Hsla {
        h: 220.0 / 360.0,
        s: 0.08,
        l: 0.03,
        a: 0.66,
    }
}
