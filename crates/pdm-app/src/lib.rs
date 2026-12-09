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

use std::borrow::Cow;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::app::{PdmApp, bind_keys};
use crate::services::UiEvent;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/icon.png");
const APP_ICON_PATH: &str = "icons/icon.png";

/// Asset source: GPUI Kit's icon catalog plus the application icon, so the
/// title bar can render it with `img("icons/icon.png")`.
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON_PATH {
            return Ok(Some(Cow::Borrowed(APP_ICON_PNG)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::AllAssets.list(path)?;
        if APP_ICON_PATH.starts_with(path) {
            paths.push(APP_ICON_PATH.into());
        }
        Ok(paths)
    }
}

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    image::load_from_memory(APP_ICON_PNG)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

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
            let _ = writeln!(file, "PANIC at {location}: {payload}\n{info}");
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
        .with_assets(AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            // `init` starts the light theme; the view switches to the saved
            // system/light/dark preference as soon as settings load.

            // Custom-drawn title bar (see `TitleBar` in the view): native
            // decorations are hidden and the component owns dragging,
            // double-click zoom, and the platform window controls.
            let mut options = TitleBar::window_options();
            options.window_bounds = Some(WindowBounds::centered(
                None,
                size(px(1280.0), px(800.0)),
                cx,
            ));
            options.window_min_size = Some(size(px(880.0), px(560.0)));
            options.icon = load_window_icon();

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
