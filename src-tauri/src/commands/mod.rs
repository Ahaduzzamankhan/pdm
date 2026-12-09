pub mod downloads;
pub mod settings;
pub mod window;

use std::sync::Arc;

use crate::services::session::AppSession;

/// Tauri-managed state handle. Commands take this by reference so they never
/// clone the whole session.
pub struct SessionState(pub Arc<AppSession>);

impl std::ops::Deref for SessionState {
    type Target = AppSession;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}
