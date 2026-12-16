//! PDM design tokens as gpui global: restrained dark/light palette,
//! installed once via set_global, read via try_global.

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
    pub muted_text: Hsla,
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
    /// Minimal dark: neutral charcoal surfaces, hairline borders, soft blue
    /// accent and restrained semantic colors.
    pub fn dark() -> Self {
        Self {
            background: hex(0x101114),
            sidebar: hex(0x101114),
            list: hex(0x0D0F12),
            list_hover: hex(0x15171B),
            list_active: hex(0x1A1C21),
            surface_raised: hex(0x1A1C21),
            border: hex(0x292C33),
            border_subtle: hex(0x1F2228),
            foreground: hex(0xE1E2E5),
            muted: hex(0x15171B),
            muted_foreground: hex(0x92959D),
            muted_text: hex(0x656A74),
            primary: hex(0x6C91F5),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x5C82EF),
            button_primary_hover: hex(0x7497F6),
            button_primary_active: hex(0x4C70DA),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0x1A1C21),
            button_secondary_hover: hex(0x22252B),
            button_secondary_active: hex(0x15171B),
            button_secondary_foreground: hex(0xE1E2E5),
            button_danger: hex(0xDC6679),
            button_danger_hover: hex(0xE57E8F),
            button_danger_active: hex(0xC25668),
            button_danger_foreground: hex(0xFFFFFF),
            accent: hex(0x1A1F2A),
            accent_foreground: hex(0xA9C0F7),
            secondary: hex(0x15171B),
            success: hex(0x32B98B),
            warning: hex(0xD9A441),
            danger: hex(0xDC6679),
            danger_foreground: hex(0xFFFFFF),
            info: hex(0x6C91F5),
            violet: hex(0x8A93A6),
            indigo: hex(0x6C91F5),
            chart_1: hex(0x6C91F5),
            chart_2: hex(0x32B98B),
        }
    }

    /// Daylight light: warm paper surfaces, softer contrast, same accent.
    pub fn light() -> Self {
        Self {
            background: hex(0xE9E7E1),
            sidebar: hex(0xDEDBD3),
            list: hex(0xF1EFE9),
            list_hover: hex(0xE7E4DC),
            list_active: hex(0xDCE3EF),
            surface_raised: hex(0xF7F5F0),
            border: hex(0xCFC9BC),
            border_subtle: hex(0xDDD8CD),
            foreground: hex(0x26231E),
            muted: hex(0xE3E0D8),
            muted_foreground: hex(0x6B6659),
            muted_text: hex(0x97907F),
            primary: hex(0x4763B8),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x4763B8),
            button_primary_hover: hex(0x5874C6),
            button_primary_active: hex(0x3A56A8),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0xE9E6DE),
            button_secondary_hover: hex(0xDDD9CE),
            button_secondary_active: hex(0xCFC9BA),
            button_secondary_foreground: hex(0x26231E),
            button_danger: hex(0xB84A58),
            button_danger_hover: hex(0xC95D6B),
            button_danger_active: hex(0x9E3D4B),
            button_danger_foreground: hex(0xFFFFFF),
            accent: hex(0xE1E7F2),
            accent_foreground: hex(0x33509E),
            secondary: hex(0xE9E6DE),
            success: hex(0x1F7A57),
            warning: hex(0x8F6A1D),
            danger: hex(0xB84A58),
            danger_foreground: hex(0xFFFFFF),
            info: hex(0x4763B8),
            violet: hex(0x6E7284),
            indigo: hex(0x4763B8),
            chart_1: hex(0x4763B8),
            chart_2: hex(0x1F7A57),
        }
    }
}
