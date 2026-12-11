//! System tray integration, extracted from the app crate.
//!
//! The tray icon and menu items are `!Send` in tray-icon/muda, so they are
//! created and kept on the GPUI main thread: the icon in a `OnceLock`
//! (forgotten for the process lifetime), the stats menu item handed to the
//! caller for live updates. A polling thread only touches the global
//! event receivers (crossbeam channels) and forwards clicks as
//! [`TrayEvent`]s through the caller's callback.
//!
//! Lifecycle contract with the app: closing the window minimizes to the
//! tray (downloads keep running); left-clicking the tray icon shows the
//! window; the tray menu's Quit item is the clean exit.

use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};

pub use tray_icon::menu::MenuItem as TrayMenuItem;

/// Events forwarded from tray icon/menu interactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    PauseAll,
    ResumeAll,
    ShowWindow,
    QuitApp,
}

const ID_PAUSE_ALL: &str = "pause_all";
const ID_RESUME_ALL: &str = "resume_all";
const ID_SHOW: &str = "show";
const ID_QUIT: &str = "quit";

/// Create the tray icon and menu. Must be called on the main thread while
/// the platform event loop is starting (GPUI's `run` closure). Returns the
/// stats menu item (kept by the caller for live updates) and whether the
/// tray is available (gates the event-forwarder thread and close-to-tray).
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
    let show = MenuItem::with_id(ID_SHOW, "Open PDM", true, None);
    let quit = MenuItem::with_id(ID_QUIT, "Exit PDM", true, None);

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
            // Left click shows the window; the menu opens on right click
            // (platform default for the icon itself).
            tray.set_show_menu_on_left_click(false);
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

/// Spawn the event forwarder thread. `on_event` is called (from the
/// forwarder thread) for every tray interaction.
pub fn spawn_event_forwarder<F>(on_event: F)
where
    F: Fn(TrayEvent) + Send + 'static,
{
    let ids = (
        MenuId::new(ID_PAUSE_ALL),
        MenuId::new(ID_RESUME_ALL),
        MenuId::new(ID_SHOW),
        MenuId::new(ID_QUIT),
    );
    std::thread::Builder::new()
        .name("pdm-tray-events".to_string())
        .spawn(move || {
            let menu_receiver = MenuEvent::receiver();
            let tray_receiver = TrayIconEvent::receiver();
            loop {
                if let Ok(event) = menu_receiver.try_recv() {
                    if event.id == ids.0 {
                        on_event(TrayEvent::PauseAll);
                    } else if event.id == ids.1 {
                        on_event(TrayEvent::ResumeAll);
                    } else if event.id == ids.2 {
                        on_event(TrayEvent::ShowWindow);
                    } else if event.id == ids.3 {
                        on_event(TrayEvent::QuitApp);
                    }
                }
                if let Ok(TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }) = tray_receiver.try_recv()
                {
                    on_event(TrayEvent::ShowWindow);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
        .expect("failed to spawn tray event thread");
}
