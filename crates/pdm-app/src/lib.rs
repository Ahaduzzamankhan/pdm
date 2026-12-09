//! PDM desktop application: a native GPUI shell over `download-engine`.
//!
//! The engine and application services run on a background Tokio runtime
//! (see `services`); this crate owns only the window and the view state.

pub mod app;
pub mod database;
pub mod error;
pub mod format;
pub mod models;
pub mod services;

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc;

use gpui_kit::*;

use crate::app::{PdmApp, bind_keys};
use crate::services::UiEvent;

/// Record panics (especially startup ones, which are invisible in release
/// builds with no console) to `panic.log` next to the rotating app log.
fn install_panic_hook(log_dir: PathBuf) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_default();
        let payload: &str = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "<unknown payload>"
        };
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("panic.log"))
        {
            let _ = writeln!(
                file,
                "PANIC at {location}: {payload}\n{}",
                info.to_string()
            );
        }
        default_hook(info);
    }));
}

/// Run the application. Blocks until every window closes.
pub fn run() {
    // Logging first: the service thread writes here from the start.
    if let Ok(paths) = services::paths::AppPaths::resolve() {
        let _ = std::fs::create_dir_all(&paths.log_dir);
        install_panic_hook(paths.log_dir.clone());
        services::logging::init(&paths.log_dir);
    }
    tracing::info!("starting PDM (GPUI)");

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ui_tx, ui_rx) = mpsc::channel::<UiEvent>();
    services::spawn_service(cmd_rx, ui_tx);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            // `init` starts the light theme; the view switches to the saved
            // system/light/dark preference as soon as settings load.

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1280.0), px(800.0)),
                    cx,
                )),
                window_min_size: Some(size(px(880.0), px(560.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("PDM".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };

            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                tracing::info!("building main window");
                cx.new(move |cx| PdmApp::new(window, cx, cmd_tx, ui_rx))
            });
            cx.spawn(async move |_| match opened.await {
                Ok(_) => tracing::info!("main window opened"),
                Err(err) => tracing::error!(error = %err, "failed to open main window"),
            })
            .detach();
        });
}
