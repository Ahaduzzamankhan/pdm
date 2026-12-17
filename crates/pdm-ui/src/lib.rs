//! Hand-written PDM widgets on gpui: theme, button, input, Lucide icons;
//! no premade kit.

pub mod assets;
pub mod button;
pub mod icon;
pub mod input;
pub mod motion;
pub mod spinner;
pub mod theme;

pub use assets::EmbeddedAssets;
pub use button::{Button, tooltip_builder};
pub use icon::{Icon, IconName};
pub use input::{Input, InputEvent, InputState};
pub use spinner::Spinner;
pub use theme::Theme;
