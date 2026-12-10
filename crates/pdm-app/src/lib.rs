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
pub mod update;

use std::borrow::Cow;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use gpui_kit::*;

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

fn tray_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    image::load_from_memory(APP_ICON_PNG).ok().map(|img| {
        let rgba = img.to_rgba8();
        let (width, height) = (rgba.width(), rgba.height());
        (rgba.into_raw(), width, height)
    })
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
/// Read the saved theme preference synchronously so the first frame can be
/// painted in the right theme (no light flash while settings load async).
/// Best-effort: any failure falls back to the system appearance.
fn saved_theme_preference() -> Option<String> {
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
        loaded.ok().flatten().map(|settings| settings.theme)
    })
}

pub fn run() {
    // Browser native-messaging host mode: stdio is the protocol channel,
    // so this must happen before any logging or output setup.
    if std::env::args().any(|arg| arg == "--native-host") {
        std::process::exit(services::native_host::run_native_host());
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
    let tray_cmd_tx = cmd_tx.clone();
    let tray_ui_tx = ui_tx.clone();
    let app_ui_tx = ui_tx.clone();
    services::spawn_service(cmd_rx, ui_tx);

    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            if let Err(err) = cx.text_system().add_fonts(vec![
                Cow::Borrowed(SPACE_MONO_REGULAR),
                Cow::Borrowed(SPACE_MONO_BOLD),
                Cow::Borrowed(SPACE_MONO_ITALIC),
            ]) {
                tracing::warn!(error = %err, "failed to register Space Mono fonts");
            }
            gpui_kit::component::theme::Theme::update(cx, |theme| {
                theme.mono_font_family = "Space Mono".into();
            });
            bind_keys(cx);
            let (tray_stats_item, tray_ok) = services::tray::init_tray(tray_icon_rgba());
            if tray_ok {
                services::tray::spawn_event_forwarder(tray_cmd_tx, tray_ui_tx);
            }
            // `init` starts the light theme; the view constructor applies
            // the saved preference (read synchronously below) before the
            // first frame so there is no light flash on dark installs.

            // Custom-drawn title bar (see `render_titlebar` in the view):
            // native decorations are hidden; dragging is handled only on
            // non-button areas so every control stays clickable.
            let mut options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("PDM".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(12.0), px(15.0))),
                }),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            options.window_bounds = Some(WindowBounds::centered(
                None,
                size(px(1280.0), px(800.0)),
                cx,
            ));
            options.window_min_size = Some(size(px(880.0), px(560.0)));
            options.icon = load_window_icon();

            let saved_theme = saved_theme_preference();
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                tracing::info!("building main window");
                cx.new(move |cx| {
                    PdmApp::new(
                        window,
                        cx,
                        cmd_tx,
                        ui_rx,
                        app_ui_tx,
                        tray_stats_item,
                        tray_ok,
                        saved_theme.clone(),
                    )
                })
            });
            cx.spawn(async move |_| match opened.await {
                Ok(_) => tracing::info!("main window opened"),
                Err(err) => tracing::error!(error = %err, "failed to open main window"),
            })
            .detach();
        });
}
