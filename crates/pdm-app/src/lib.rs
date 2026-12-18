//! PDM desktop app: native GPUI shell over download-engine; engine/services
//! run on background Tokio, this crate owns window + view state.

pub mod app;
pub mod batch;
pub mod database;
pub mod detect;
pub mod error;
pub mod format;
pub mod i18n;
pub mod media;
pub mod models;
pub mod profiles;
pub mod rules;
pub mod schedule;
pub mod services;
pub mod update;

use std::borrow::Cow;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc;

use gpui::prelude::*;
use gpui::*;

use crate::app::{PdmApp, bind_keys};
use crate::services::UiEvent;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/icon.png");
const SPACE_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/SpaceMono-Regular.ttf");
const SPACE_MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/SpaceMono-Bold.ttf");
const SPACE_MONO_ITALIC: &[u8] = include_bytes!("../assets/fonts/SpaceMono-Italic.ttf");
const APP_ICON_PATH: &str = "icons/icon.png";

/// Asset source: GPUI Kit's icon catalog plus the application icon, so the
/// title bar can render it with `img("icons/icon.png")`.
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON_PATH {
            return Ok(Some(Cow::Borrowed(APP_ICON_PNG)));
        }
        pdm_ui::EmbeddedAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut paths = pdm_ui::EmbeddedAssets.list(path)?;
        if APP_ICON_PATH.starts_with(path) {
            paths.push(APP_ICON_PATH.into());
        }
        Ok(paths)
    }
}

/// Record panics (esp. startup, invisible in release) to panic.log
/// beside rotating log.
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

/// Run app until windows close. Read settings synchronously for correct
/// first-frame theme/geometry; failures fall back to defaults.
fn saved_startup_settings() -> Option<crate::models::AppSettings> {
    let paths = services::paths::AppPaths::resolve().ok()?;
    if !paths.database.exists() {
        return None;
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(async move {
        let url = format!("sqlite://{}?mode=ro", paths.database.display());
        let Ok(pool) = sqlx::SqlitePool::connect(&url).await else {
            return None;
        };
        let loaded = crate::database::settings::load(&pool).await;
        pool.close().await;
        loaded.ok().flatten()
    })
}

pub fn run() {
    // Browser native-messaging host mode: stdio is the protocol channel,
    // so this must happen before any logging or output setup.
    if std::env::args().any(|arg| arg == "--native-host") {
        std::process::exit(services::native_host::run_native_host());
    }
    // Delta-update helper mode: must precede the single-instance guard.
    if std::env::args().any(|arg| arg == "--apply-delta") {
        std::process::exit(update::delta::run_apply_delta_mode());
    }
    // Single instance: second launch would race DB and duplicate window;
    // restore existing window instead (recoverable from app icon).
    if services::native_host::gui_running() {
        #[cfg(windows)]
        {
            if services::tray::activate_existing() {
                tracing::info!("restored the window of the running PDM instance");
                return;
            }
            // Recorded process has no window (stale/broken run): start
            // fresh instance rather than leaving no UI.
            tracing::warn!("running PDM instance has no window; starting a new one");
        }
        #[cfg(not(windows))]
        {
            tracing::warn!("another PDM instance is already running; exiting");
            return;
        }
    }
    services::native_host::write_pid_file();
    // Logging first: the service thread writes here from the start.
    if let Ok(paths) = services::paths::AppPaths::resolve() {
        let _ = std::fs::create_dir_all(&paths.log_dir);
        install_panic_hook(paths.log_dir.clone());
        services::logging::init(&paths.log_dir);
    }
    update::installer::cleanup_stale_backups();
    tracing::info!("starting PDM (GPUI)");

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ui_tx, ui_rx) = mpsc::channel::<UiEvent>();
    services::spawn_service(cmd_rx, ui_tx);

    gpui::Application::new()
        .with_assets(AppAssets)
        .run(move |cx| {
            cx.set_global(pdm_ui::Theme::dark());
            pdm_ui::input::bind_text_input_keys(cx);
            if let Err(err) = cx.text_system().add_fonts(vec![
                Cow::Borrowed(SPACE_MONO_REGULAR),
                Cow::Borrowed(SPACE_MONO_BOLD),
                Cow::Borrowed(SPACE_MONO_ITALIC),
            ]) {
                tracing::warn!(error = %err, "failed to register Space Mono fonts");
            }
            bind_keys(cx);
            let saved_settings = saved_startup_settings();
            let saved_theme = saved_settings.as_ref().map(|s| s.theme.clone());
            // Init starts light theme; constructor applies saved preference
            // before first frame, avoiding light flash on dark installs.

            // Custom-drawn title bar: native decorations hidden; dragging
            // only on non-button areas, controls stay clickable.
            let mut options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("PDM".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(12.0), px(15.0))),
                }),
                ..Default::default()
            };
            let saved_bounds = saved_settings.as_ref().and_then(|s| {
                match (s.window_x, s.window_y, s.window_width, s.window_height) {
                    (Some(x), Some(y), Some(w), Some(h)) => Some(Bounds {
                        origin: point(px(x as f32), px(y as f32)),
                        size: size(px(w as f32), px(h as f32)),
                    }),
                    _ => None,
                }
            });
            // Clamp to primary display: saved bounds may come from
            // larger/disconnected monitor, stranding window/captions off-screen.
            let saved_bounds = saved_bounds.map(|bounds| {
                let Some(display) = cx.primary_display() else {
                    return bounds;
                };
                let area = display.bounds();
                let width = f32::from(bounds.size.width).min(f32::from(area.size.width));
                let height = f32::from(bounds.size.height).min(f32::from(area.size.height));
                let max_x = f32::from(area.origin.x) + f32::from(area.size.width) - width;
                let max_y = f32::from(area.origin.y) + f32::from(area.size.height) - height;
                let origin_x = f32::from(bounds.origin.x).clamp(f32::from(area.origin.x), max_x);
                let origin_y = f32::from(bounds.origin.y).clamp(f32::from(area.origin.y), max_y);
                Bounds {
                    origin: point(px(origin_x), px(origin_y)),
                    size: size(px(width), px(height)),
                }
            });
            options.window_bounds = Some(match saved_bounds {
                Some(bounds) => WindowBounds::Windowed(bounds),
                None => WindowBounds::centered(size(px(1280.0), px(800.0)), cx),
            });
            options.window_min_size = Some(size(px(880.0), px(560.0)));

            match cx.open_window(options, move |window, cx| {
                tracing::info!("building main window");
                cx.new(move |cx| PdmApp::new(window, cx, cmd_tx, ui_rx, saved_theme.clone()))
            }) {
                Ok(_) => tracing::info!("main window opened"),
                Err(err) => tracing::error!(error = %err, "failed to open main window"),
            }
        });
}
