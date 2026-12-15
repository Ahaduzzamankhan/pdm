//! PDM design tokens as a gpui global. Values follow a premium desktop
//! palette: deep navy/charcoal surfaces with electric blue, indigo and a
//! restrained violet accent (light and dark variants).
//! Installed once via `cx.set_global(Theme::dark())` (or light);
//! widgets read it with `cx.try_global::<Theme>()`.

use gpui::{Global, Hsla, Rgba};

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub list: Hsla,
    pub list_hover: Hsla,
    pub list_active: Hsla,
    pub surface_raised: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub button_primary: Hsla,
    pub button_primary_hover: Hsla,
    pub button_primary_active: Hsla,
    pub button_primary_foreground: Hsla,
    pub button_secondary: Hsla,
    pub button_secondary_hover: Hsla,
    pub button_secondary_active: Hsla,
    pub button_secondary_foreground: Hsla,
    pub button_danger: Hsla,
    pub button_danger_hover: Hsla,
    pub button_danger_active: Hsla,
    pub button_danger_foreground: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub secondary: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub danger_foreground: Hsla,
    pub info: Hsla,
    pub violet: Hsla,
    pub indigo: Hsla,
    pub chart_1: Hsla,
    pub chart_2: Hsla,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

fn hex(value: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.0,
        g: ((value >> 8) & 0xff) as f32 / 255.0,
        b: (value & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}

impl Theme {
    /// Premium dark: deep navy/charcoal surfaces, electric blue primary and
    /// restrained indigo/violet accents.
    pub fn dark() -> Self {
        Self {
            background: hex(0x0B0E14),
            sidebar: hex(0x080B11),
            list: hex(0x10141E),
            list_hover: hex(0x161B28),
            list_active: hex(0x1C2334),
            surface_raised: hex(0x141A27),
            border: hex(0x222A3B),
            border_subtle: hex(0x1A2130),
            foreground: hex(0xE6EAF4),
            muted: hex(0x121722),
            muted_foreground: hex(0x8B95AC),
            primary: hex(0x5B8CFF),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x3F63F2),
            button_primary_hover: hex(0x557CFF),
            button_primary_active: hex(0x3352D6),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0x1A2030),
            button_secondary_hover: hex(0x222B40),
            button_secondary_active: hex(0x141A27),
            button_secondary_foreground: hex(0xE6EAF4),
            button_danger: hex(0xE8506E),
            button_danger_hover: hex(0xF56A85),
            button_danger_active: hex(0xCC3B58),
            button_danger_foreground: hex(0xFFF2F4),
            accent: hex(0x1A2242),
            accent_foreground: hex(0xC7D2FE),
            secondary: hex(0x1A2030),
            success: hex(0x3DBE8B),
            warning: hex(0xE8B05C),
            danger: hex(0xE8506E),
            danger_foreground: hex(0xFFF2F4),
            info: hex(0x60A5FA),
            violet: hex(0x8B7CF6),
            indigo: hex(0x6366F1),
            chart_1: hex(0x5B8CFF),
            chart_2: hex(0x3DBE8B),
        }
    }

    /// Daylight light: soft white/slate surfaces with the same accent hues.
    pub fn light() -> Self {
        Self {
            background: hex(0xF7F8FC),
            sidebar: hex(0xEFF1F8),
            list: hex(0xFFFFFF),
            list_hover: hex(0xEEF1F8),
            list_active: hex(0xE2E8F6),
            surface_raised: hex(0xFFFFFF),
            border: hex(0xDCE1EE),
            border_subtle: hex(0xE8ECF5),
            foreground: hex(0x0F172A),
            muted: hex(0xEEF1F8),
            muted_foreground: hex(0x64748B),
            primary: hex(0x3D6BF5),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x345EF0),
            button_primary_hover: hex(0x4D74FF),
            button_primary_active: hex(0x2848C9),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0xEEF1F8),
            button_secondary_hover: hex(0xE2E7F3),
            button_secondary_active: hex(0xD7DEED),
            button_secondary_foreground: hex(0x0F172A),
            button_danger: hex(0xDC3556),
            button_danger_hover: hex(0xEC4A69),
            button_danger_active: hex(0xBE2543),
            button_danger_foreground: hex(0xFFF2F4),
            accent: hex(0xE7ECFF),
            accent_foreground: hex(0x2B3F9E),
            secondary: hex(0xEEF1F8),
            success: hex(0x178F63),
            warning: hex(0xB7791F),
            danger: hex(0xDC3556),
            danger_foreground: hex(0xFFF2F4),
            info: hex(0x1D72D8),
            violet: hex(0x6D5BD0),
            indigo: hex(0x4F5BD5),
            chart_1: hex(0x3D6BF5),
            chart_2: hex(0x178F63),
        }
    }
}
