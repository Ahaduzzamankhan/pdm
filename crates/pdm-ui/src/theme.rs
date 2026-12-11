//! PDM design tokens as a gpui global. Values match the app's established
//! palettes: dark `#262426` family / light `#e3dbc5` family, steel-blue
//! primary. Installed once via `cx.set_global(Theme::dark())` (or light);
//! widgets read it with `cx.try_global::<Theme>()`.

use gpui::{Global, Hsla, Rgba};

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub list: Hsla,
    pub list_hover: Hsla,
    pub list_active: Hsla,
    pub border: Hsla,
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
    pub fn dark() -> Self {
        Self {
            background: hex(0x262426),
            sidebar: hex(0x2b282b),
            list: hex(0x2e2a2e),
            list_hover: hex(0x3a363a),
            list_active: hex(0x454043),
            border: hex(0x403c40),
            foreground: hex(0xece5d8),
            muted: hex(0x3a363a),
            muted_foreground: hex(0xa79b8d),
            primary: hex(0x6ea8d8),
            primary_foreground: hex(0x10151c),
            button_primary: hex(0x6ea8d8),
            button_primary_hover: hex(0x82bce2),
            button_primary_active: hex(0x5b97c6),
            button_primary_foreground: hex(0x10151c),
            button_secondary: hex(0x3a363a),
            button_secondary_hover: hex(0x454043),
            button_secondary_active: hex(0x302d30),
            button_secondary_foreground: hex(0xece5d8),
            button_danger: hex(0xd96a57),
            button_danger_hover: hex(0xe07d6b),
            button_danger_active: hex(0xc45845),
            button_danger_foreground: hex(0xf5ece8),
            accent: hex(0x31465c),
            accent_foreground: hex(0xece5d8),
            secondary: hex(0x3a363a),
            success: hex(0x8fae7c),
            warning: hex(0xd9a441),
            danger: hex(0xd96a57),
            danger_foreground: hex(0xf5ece8),
            info: hex(0x8aa5b8),
            chart_1: hex(0x6ea8d8),
            chart_2: hex(0x8fae7c),
        }
    }

    pub fn light() -> Self {
        Self {
            background: hex(0xe3dbc5),
            sidebar: hex(0xdbd0b2),
            list: hex(0xf0e8d2),
            list_hover: hex(0xd8cdb0),
            list_active: hex(0xcbbd9b),
            border: hex(0xc4b694),
            foreground: hex(0x2e2a23),
            muted: hex(0xdcd1b4),
            muted_foreground: hex(0x6f6552),
            primary: hex(0x2f6db3),
            primary_foreground: hex(0xffffff),
            button_primary: hex(0x2f6db3),
            button_primary_hover: hex(0x3a7cc4),
            button_primary_active: hex(0x28609e),
            button_primary_foreground: hex(0xffffff),
            button_secondary: hex(0xdcd1b4),
            button_secondary_hover: hex(0xd2c5a4),
            button_secondary_active: hex(0xc9bb96),
            button_secondary_foreground: hex(0x2e2a23),
            button_danger: hex(0xb3402e),
            button_danger_hover: hex(0xc04a38),
            button_danger_active: hex(0x9c3727),
            button_danger_foreground: hex(0xf5efe0),
            accent: hex(0xc3d3e2),
            accent_foreground: hex(0x2e2a23),
            secondary: hex(0xdcd1b4),
            success: hex(0x4e7a3a),
            warning: hex(0xa96e14),
            danger: hex(0xb3402e),
            danger_foreground: hex(0xf5efe0),
            info: hex(0x4a6b84),
            chart_1: hex(0x2f6db3),
            chart_2: hex(0x4e7a3a),
        }
    }
}
