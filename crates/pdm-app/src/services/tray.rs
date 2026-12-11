//! Adapter between the `pdm-tray` crate and the app services: tray events
//! become service commands / UI events. The tray itself (icon, menu,
//! forwarder thread) lives in `pdm-tray`.

use std::sync::mpsc::Sender;

use crate::services::{Command, UiEvent};

pub use pdm_tray::init_tray;

/// Spawn the tray event forwarder, translating `pdm_tray::TrayEvent`s into
/// app commands/UI events on the provided channels.
pub fn spawn_event_forwarder(cmd_tx: Sender<Command>, ui_tx: Sender<UiEvent>) {
    pdm_tray::spawn_event_forwarder(move |event| match event {
        pdm_tray::TrayEvent::PauseAll => {
            let _ = cmd_tx.send(Command::PauseAll);
        }
        pdm_tray::TrayEvent::ResumeAll => {
            let _ = cmd_tx.send(Command::ResumeAll);
        }
        pdm_tray::TrayEvent::ShowWindow => {
            let _ = ui_tx.send(UiEvent::ShowWindow);
        }
        pdm_tray::TrayEvent::QuitApp => {
            let _ = ui_tx.send(UiEvent::QuitApp);
        }
    });
}
