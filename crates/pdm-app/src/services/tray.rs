//! System tray integration.
//!
//! Left click opens the native system menu; right click opens the app's own
//! (custom) popup window. The tray icon and menu items are `!Send` in
//! tray-icon/muda, so they are created and kept on the GPUI main thread: the
//! icon in a thread-local slot (so it can be removed on quit), the stats menu
//! item inside the view (updated from the render tick). A polling thread only
//! touches the global event receivers (crossbeam channels) and forwards
//! clicks as [`Command`]s / [`UiEvent`]s.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::services::{Command, UiEvent};

const ID_PAUSE_ALL: &str = "pause_all";
const ID_RESUME_ALL: &str = "resume_all";
const ID_SHOW: &str = "show";
const ID_QUIT: &str = "quit";

thread_local! {
    /// The live tray icon. Kept here (not leaked) so `shutdown_tray` can
    /// remove it from the taskbar when the app really quits.
    static TRAY_ICON: RefCell<Option<TrayIcon>> = RefCell::new(None);
}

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
        .with_tooltip("PDM — Public Download Manager")
        .with_icon(icon)
        .build()
    {
        Ok(tray) => {
            // Left click opens the native menu; right click must NOT open a
            // menu — it opens the custom popup (see the event forwarder).
            let _ = tray.set_show_menu_on_left_click(true);
            let _ = tray.set_show_menu_on_right_click(false);
            TRAY_ICON.with(|slot| {
                *slot.borrow_mut() = Some(tray);
            });
            (Some(stats), true)
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to create tray icon");
            (None, false)
        }
    }
}

/// Remove the tray icon. Call on the main thread when the app quits, so the
/// icon does not stay in the taskbar behind a dead process.
pub fn shutdown_tray() {
    TRAY_ICON.with(|slot| {
        // Dropping the TrayIcon unregisters it from the taskbar.
        let _ = slot.borrow_mut().take();
    });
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
                while let Ok(event) = menu_receiver.try_recv() {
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
                // Right click (button release) opens the custom popup. The
                // native menu is left to the platform's left-click handling.
                while let Ok(event) = tray_receiver.try_recv() {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: tray_icon::MouseButton::Right,
                            button_state: tray_icon::MouseButtonState::Up,
                            ..
                        }
                    ) {
                        let _ = ui_tx.send(UiEvent::TrayPopupToggle);
                    }
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        })
        .expect("failed to spawn tray event thread");
}
