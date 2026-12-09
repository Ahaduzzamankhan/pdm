//! System tray integration.
//!
//! The tray icon and menu items are `!Send` in tray-icon/muda, so they are
//! created and kept on the GPUI main thread: the icon in a `OnceLock`, the
//! stats menu item inside the view (updated from the render tick). A
//! polling thread only touches the global event receivers (crossbeam
//! channels) and forwards clicks as [`Command`]s / [`UiEvent`]s.

use std::sync::mpsc::Sender;
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};

use crate::services::{Command, UiEvent};

const ID_PAUSE_ALL: &str = "pause_all";
const ID_RESUME_ALL: &str = "resume_all";
const ID_SHOW: &str = "show";
const ID_QUIT: &str = "quit";

struct TrayIds {
    pause_all: MenuId,
    resume_all: MenuId,
    show: MenuId,
    quit: MenuId,
}

/// Create the tray icon and menu. Must be called on the main thread while
/// the platform event loop is starting (GPUI's `run` closure). Returns the
/// stats menu item (kept by the view for live updates) and whether the tray
/// is available — closing behavior depends on it.
pub fn init_tray(icon_rgba: Option<(Vec<u8>, u32, u32)>) -> (Option<MenuItem>, bool) {
    let Some((rgba, width, height)) = icon_rgba else {
        tracing::warn!("no tray icon data available");
        return (None, false);
    };
    let icon = match Icon::from_rgba(rgba, width, height) {
        Ok(icon) => icon,
        Err(err) => {
            tracing::warn!(error = %err, "invalid tray icon data");
            return (None, false);
        }
    };

    let title = MenuItem::new("PDM", false, None);
    let stats = MenuItem::new("Idle — no active downloads", false, None);
    let pause_all = MenuItem::with_id(ID_PAUSE_ALL, "Pause all downloads", true, None);
    let resume_all = MenuItem::with_id(ID_RESUME_ALL, "Resume paused downloads", true, None);
    let show = MenuItem::with_id(ID_SHOW, "Show PDM", true, None);
    let quit = MenuItem::with_id(ID_QUIT, "Quit PDM", true, None);

    let menu = Menu::new();
    let appends = menu
        .append(&title)
        .and_then(|()| menu.append(&stats))
        .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
        .and_then(|()| menu.append(&pause_all))
        .and_then(|()| menu.append(&resume_all))
        .and_then(|()| menu.append(&PredefinedMenuItem::separator()))
        .and_then(|()| menu.append(&show))
        .and_then(|()| menu.append(&quit));
    if let Err(err) = appends {
        tracing::warn!(error = %err, "failed to build tray menu");
        return (None, false);
    }

    match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("PDM")
        .with_icon(icon)
        .build()
    {
        Ok(tray) => {
            // Left click brings the window back; the menu opens on right
            // click (platform default for the icon itself).
            let _ = tray.set_show_menu_on_left_click(false);
            // TrayIcon is !Send and must live on this (main) thread for the
            // process lifetime; forgetting it keeps the icon registered
            // until exit instead of removing it on drop.
            std::mem::forget(tray);
            (Some(stats), true)
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to create tray icon");
            (None, false)
        }
    }
}

/// Spawn the event forwarder thread. It polls the global tray/menu event
/// receivers and translates them into service commands and UI events.
pub fn spawn_event_forwarder(cmd_tx: Sender<Command>, ui_tx: Sender<UiEvent>) {
    let ids = TrayIds {
        pause_all: MenuId::new(ID_PAUSE_ALL),
        resume_all: MenuId::new(ID_RESUME_ALL),
        show: MenuId::new(ID_SHOW),
        quit: MenuId::new(ID_QUIT),
    };
    std::thread::Builder::new()
        .name("pdm-tray-events".to_string())
        .spawn(move || {
            let menu_receiver = MenuEvent::receiver();
            let tray_receiver = TrayIconEvent::receiver();
            loop {
                if let Ok(event) = menu_receiver.try_recv() {
                    if event.id == ids.pause_all {
                        let _ = cmd_tx.send(Command::PauseAll);
                    } else if event.id == ids.resume_all {
                        let _ = cmd_tx.send(Command::ResumeAll);
                    } else if event.id == ids.show {
                        let _ = ui_tx.send(UiEvent::ShowWindow);
                    } else if event.id == ids.quit {
                        let _ = ui_tx.send(UiEvent::QuitApp);
                    }
                }
                if let Ok(event) = tray_receiver.try_recv() {
                    if let TrayIconEvent::Click {
                        button: tray_icon::MouseButton::Left,
                        button_state: tray_icon::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = ui_tx.send(UiEvent::ShowWindow);
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
        .expect("failed to spawn tray event thread");
}
