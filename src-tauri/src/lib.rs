//! PDM application crate: wires the download engine to Tauri.

mod commands;
mod database;
mod error;
mod events;
mod models;
mod services;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};

/// Turn off the default WebView2/Edge context menu for the main window.
#[cfg(windows)]
fn disable_default_context_menu(window: &tauri::WebviewWindow) {
    let result = window.with_webview(|webview| {
        let core = match unsafe { webview.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(err) => {
                tracing::warn!(error = %err, "WebView2 core is not ready");
                return;
            }
        };
        match unsafe { core.Settings() } {
            Ok(settings) => {
                if let Err(err) = unsafe { settings.SetAreDefaultContextMenusEnabled(false) } {
                    tracing::warn!(error = %err, "could not disable the WebView2 context menu");
                }
            }
            Err(err) => tracing::warn!(error = %err, "could not read the WebView2 settings"),
        }
    });
    if let Err(err) = result {
        tracing::warn!(error = %err, "could not reach the WebView2 webview");
    }
}

/// Bring the main window back from the tray.
fn show_main(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Tray icon with Show and Quit entries. It exists for the whole run, so a
/// hidden window can always be brought back.
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;
    let show = MenuItem::with_id(app, "show", "Show PDM", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit PDM", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    TrayIconBuilder::with_id("pdm")
        .icon(icon)
        .tooltip("PDM")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            services::logging::init(&handle)?;
            tracing::info!("starting PDM");

            // Edge (WebView2) draws its own context menu on right click. PDM
            // ships its own menus, so the browser menu must stay off.
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                disable_default_context_menu(&window);
            }

            build_tray(app)?;

            let session =
                tauri::async_runtime::block_on(services::session::AppSession::new(handle))?;
            events::spawn_dispatcher(session.clone());
            app.manage(commands::SessionState(session.clone()));

            // Queued work from the previous run (including scheduled items).
            tauri::async_runtime::spawn(async move {
                if let Err(err) = services::queue::pump(&session).await {
                    tracing::warn!(error = %err, "startup queue pump failed");
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Live work keeps the app alive: hide the window and leave the
                // download running. With nothing active, a close quits as usual.
                let running = window
                    .state::<commands::SessionState>()
                    .engine
                    .active_count();
                if running > 0 {
                    api.prevent_close();
                    if let Err(err) = window.hide() {
                        tracing::warn!(error = %err, "could not hide PDM to the tray");
                    }
                    tracing::info!(downloads = running, "window hidden; downloads continue");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::downloads::list_downloads,
            commands::downloads::get_download,
            commands::downloads::probe_url,
            commands::downloads::add_download,
            commands::downloads::start_downloads,
            commands::downloads::pause_downloads,
            commands::downloads::cancel_downloads,
            commands::downloads::remove_downloads,
            commands::downloads::open_download_folder,
            commands::downloads::open_download_file,
            commands::downloads::reveal_directory,
            commands::downloads::pick_directory,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::list_categories,
            commands::settings::app_info,
            commands::window::window_minimize,
            commands::window::window_toggle_maximize,
            commands::window::window_is_maximized,
            commands::window::window_close,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PDM");
}
