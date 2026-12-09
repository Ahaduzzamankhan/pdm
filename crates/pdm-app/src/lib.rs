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

use std::sync::mpsc;

use gpui_kit::component::theme::ThemeMode;
use gpui_kit::*;

use crate::app::{PdmApp, bind_keys};
use crate::services::UiEvent;

/// Run the application. Blocks until every window closes.
pub fn run() {
    // Logging first: the service thread writes here from the start.
    if let Ok(paths) = services::paths::AppPaths::resolve() {
        let _ = std::fs::create_dir_all(&paths.log_dir);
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
            // The saved theme (system/light/dark) is applied by the view as
            // soon as settings load; start from light meanwhile.
            gpui_kit::component::theme::Theme::change(ThemeMode::Light, None, cx);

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

            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(move |cx| PdmApp::new(window, cx, cmd_tx, ui_rx))
            })
            .detach_and_log_err(cx);
        });
}
