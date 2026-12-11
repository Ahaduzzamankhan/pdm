#![allow(unused_imports)]
//! Semantic color palette derived from the active gpui-kit theme.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) background: Hsla,
    pub(crate) surface: Hsla,
    pub(crate) sidebar: Hsla,
    pub(crate) border: Hsla,
    pub(crate) text: Hsla,
    pub(crate) muted: Hsla,
    pub(crate) faint: Hsla,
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
    pub(crate) chart_1: Hsla,
    pub(crate) chart_2: Hsla,
}

impl Palette {
    pub(crate) fn from_theme(cx: &App) -> Self {
        let t = cx.theme();
        let c = &t.colors;
        Self {
            background: c.background,
            surface: c.list,
            sidebar: c.sidebar,
            border: c.border,
            text: c.foreground,
            muted: c.muted,
            faint: c.muted_foreground,
            primary: c.primary,
            primary_fg: c.primary_foreground,
            accent: c.accent,
            accent_fg: c.accent_foreground,
            hover: c.list_hover,
            selected: c.list_active,
            success: c.success,
            warning: c.warning,
            danger: c.danger,
            danger_fg: c.danger_foreground,
            info: c.info,
            chart_1: c.chart_1,
            chart_2: c.chart_2,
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

pub(crate) fn hex_color(value: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.0,
        g: ((value >> 8) & 0xff) as f32 / 255.0,
        b: (value & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}

pub(crate) fn overlay_color() -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.45,
    }
}
