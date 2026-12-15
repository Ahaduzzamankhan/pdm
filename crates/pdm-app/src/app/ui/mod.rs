//! UI building blocks split out of the main app module: palette, widgets,
//! titlebar/toolbar, sidebar/list header. Render impls for the remaining
//! surfaces (list rows, details, dialogs) stay in `app.rs`.

pub(crate) mod animation;
pub(crate) mod animations;
pub(crate) mod palette;
pub(crate) mod sidebar;
pub(crate) mod titlebar;
pub(crate) mod widgets;
