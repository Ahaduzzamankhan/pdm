//! PDM design tokens as a gpui global. Values follow the prototype's
//! obsidian (dark) / daylight (light) palettes with a blue primary.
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
    /// Obsidian dark: near-black blue-tinted surfaces, blue primary.
    pub fn dark() -> Self {
        Self {
            background: hex(0x121317),
            sidebar: hex(0x0D0E11),
            list: hex(0x16181E),
            list_hover: hex(0x1B1D24),
            list_active: hex(0x22252E),
            border: hex(0x262A33),
            foreground: hex(0xE2E8F0),
            muted: hex(0x1B1D24),
            muted_foreground: hex(0x94A3B8),
            primary: hex(0x3B82F6),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x2563EB),
            button_primary_hover: hex(0x3B82F6),
            button_primary_active: hex(0x1D4ED8),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0x22252E),
            button_secondary_hover: hex(0x2A2E39),
            button_secondary_active: hex(0x1B1D24),
            button_secondary_foreground: hex(0xE2E8F0),
            button_danger: hex(0xF43F5E),
            button_danger_hover: hex(0xFB7185),
            button_danger_active: hex(0xE11D48),
            button_danger_foreground: hex(0xFFF1F2),
            accent: hex(0x172554),
            accent_foreground: hex(0xBFDBFE),
            secondary: hex(0x22252E),
            success: hex(0x10B981),
            warning: hex(0xF59E0B),
            danger: hex(0xF43F5E),
            danger_foreground: hex(0xFFF1F2),
            info: hex(0x38BDF8),
            chart_1: hex(0x3B82F6),
            chart_2: hex(0x10B981),
        }
    }

    /// Daylight light: white surfaces, blue primary.
    pub fn light() -> Self {
        Self {
            background: hex(0xFFFFFF),
            sidebar: hex(0xF3F4F6),
            list: hex(0xF9FAFB),
            list_hover: hex(0xF3F4F6),
            list_active: hex(0xE5E7EB),
            border: hex(0xE5E7EB),
            foreground: hex(0x111827),
            muted: hex(0xF3F4F6),
            muted_foreground: hex(0x6B7280),
            primary: hex(0x2563EB),
            primary_foreground: hex(0xFFFFFF),
            button_primary: hex(0x2563EB),
            button_primary_hover: hex(0x3B82F6),
            button_primary_active: hex(0x1D4ED8),
            button_primary_foreground: hex(0xFFFFFF),
            button_secondary: hex(0xF3F4F6),
            button_secondary_hover: hex(0xE5E7EB),
            button_secondary_active: hex(0xE5E7EB),
            button_secondary_foreground: hex(0x111827),
            button_danger: hex(0xE11D48),
            button_danger_hover: hex(0xF43F5E),
            button_danger_active: hex(0xBE123C),
            button_danger_foreground: hex(0xFFF1F2),
            accent: hex(0xDBEAFE),
            accent_foreground: hex(0x1E40AF),
            secondary: hex(0xF3F4F6),
            success: hex(0x059669),
            warning: hex(0xD97706),
            danger: hex(0xE11D48),
            danger_foreground: hex(0xFFF1F2),
            info: hex(0x0284C7),
            chart_1: hex(0x2563EB),
            chart_2: hex(0x059669),
        }
    }
}
