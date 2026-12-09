//! PDM application crate: wires the download engine to Tauri.

mod commands;
mod database;
mod error;
mod events;
mod models;
mod services;

use tauri::Manager;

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
