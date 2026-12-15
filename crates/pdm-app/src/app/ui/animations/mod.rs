//! Animation subsystems. Shared tokens/easing live in
//! `pdm_ui::motion`; per-surface behavior lives here:
//!
//! - [`scroll`] — smooth wheel/trackpad scrolling controllers
//! - [`download`] — progress/speed smoothing from engine data
//! - [`updater`] — update-checker state motion decisions
//! - [`loading`] — spinner/indeterminate/skeleton helpers
//! - [`transition`] — dialog/panel/content entrance & exit wrappers
//! - [`notification`] — toast lifecycle timing
//! - [`interaction`] — color/state interaction interpolation
//!
//! App-level state and the scroll frame loop live in
//! [`super::animation::AppAnimations`].

pub(crate) mod download;
pub(crate) mod interaction;
pub(crate) mod loading;
pub(crate) mod notification;
pub(crate) mod scroll;
pub(crate) mod transition;
pub(crate) mod updater;
