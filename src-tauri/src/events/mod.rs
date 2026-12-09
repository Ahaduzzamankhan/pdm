//! Engine event plumbing.
//!
//! The engine emits synchronously from worker tasks, so events are pushed into a
//! channel and applied on a dedicated task. That keeps database writes and IPC
//! emission off the transfer path entirely.

use std::sync::Arc;

use crate::services::session::AppSession;

pub fn spawn_dispatcher(session: Arc<AppSession>) {
    let Some(mut receiver) = session.take_receiver() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        while let Some(event) = receiver.recv().await {
            session.apply_engine_event(&event).await;
        }
    });
}
