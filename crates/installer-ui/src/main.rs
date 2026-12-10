//! PDM GPUI installer wizard.
//!
//! Visual identity mirrors the PDM application: same palette tokens
//! (dark `#262426` / light `#e3dbc5`, steel-blue primary, Space Mono for
//! technical text), gpui-kit buttons/inputs, 6 px radii. It drives
//! `installer-runtime` on a background thread with progress + cancel.
//!
//! Any CLI arguments (`install`/`uninstall`/`verify`, `--silent`) are
//! forwarded to `installer_runtime::run_cli` so this binary also works as
//! the silent installer. With no arguments it opens the wizard. The
//! payload (manifest + files) is expected next to this executable:
//! `installer-manifest.json` or `pdm-installer-manifest-*.json`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    theme::ThemeMode,
    ActiveTheme as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const APP_ICON_PNG: &[u8] = include_bytes!("../../pdm-app/assets/icons/icon.png");
const SPACE_MONO_REGULAR: &[u8] =
    include_bytes!("../../pdm-app/assets/fonts/SpaceMono-Regular.ttf");
const SPACE_MONO_BOLD: &[u8] = include_bytes!("../../pdm-app/assets/fonts/SpaceMono-Bold.ttf");
const SPACE_MONO_ITALIC: &[u8] = include_bytes!("../../pdm-app/assets/fonts/SpaceMono-Italic.ttf");

mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

/// Decompress the embedded payload blob (empty in dev builds without
/// `PDM_PAYLOAD_DIR`). Format per entry: name_len u32, name, orig_len u64,
/// comp_len u64, zlib bytes — written by `build.rs`.
fn embedded_payload_entries() -> Vec<(String, Vec<u8>)> {
    let blob = payload::PAYLOAD_BLOB;
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= blob.len() {
        let name_len = u32::from_le_bytes(blob[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + name_len + 16 > blob.len() {
            return Vec::new();
        }
        let name = String::from_utf8_lossy(&blob[pos..pos + name_len]).into_owned();
        pos += name_len;
        let orig_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap());
        pos += 8;
        let comp_len = u64::from_le_bytes(blob[pos..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        if pos + comp_len > blob.len() {
            return Vec::new();
        }
        let comp = &blob[pos..pos + comp_len];
        pos += comp_len;
        let mut data = Vec::with_capacity(orig_len as usize);
        {
            use std::io::Read as _;
            let mut decoder = flate2::read::ZlibDecoder::new(comp);
            if decoder.read_to_end(&mut data).is_err() {
                return Vec::new();
            }
        }
        if data.len() as u64 != orig_len {
            return Vec::new();
        }
        out.push((name, data));
    }
    out
}

/// Extract the embedded payload to a temp staging dir and build its
/// manifest. Returns (staging dir, manifest path, manifest).
fn extract_embedded_payload(
    entries: &[(String, Vec<u8>)],
) -> Option<(PathBuf, PathBuf, installer_core::Manifest)> {
    if entries.is_empty() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("pdm-installer-payload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let mut manifest = installer_core::Manifest::new(
        "PDM",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    for (name, data) in entries {
        if !installer_core::manifest::is_safe_relative_path(name) {
            continue;
        }
        let dest = installer_core::join_relative(&dir, name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).ok()?;
        }
        std::fs::write(&dest, data).ok()?;
        let base = name.rsplit('/').next().unwrap_or(name);
        manifest.files.push(installer_core::FileEntry {
            path: name.clone(),
            sha256: installer_core::sha256_bytes(data),
            size: data.len() as u64,
            executable: matches!(
                base,
                "pdm"
                    | "pdm.exe"
                    | "pdm-native-host"
                    | "pdm-native-host.exe"
                    | "pdm-installer"
                    | "pdm-installer.exe"
                    | "pdm-installer-ui"
                    | "pdm-installer-ui.exe"
            ),
        });
    }
    if manifest.files.is_empty() {
        return None;
    }
    let manifest_path = dir.join("installer-manifest.json");
    manifest.save(&manifest_path).ok()?;
    Some((dir, manifest_path, manifest))
}

fn arg_flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn arg_has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

struct InstallerAssets;

impl AssetSource for InstallerAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

fn hex_color(value: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.0,
        g: ((value >> 8) & 0xff) as f32 / 255.0,
        b: (value & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}

#[derive(Debug, Clone, Copy)]
struct Palette {
    background: Hsla,
    surface: Hsla,
    sidebar: Hsla,
    border: Hsla,
    text: Hsla,
    muted: Hsla,
    faint: Hsla,
    primary: Hsla,
    primary_fg: Hsla,
    hover: Hsla,
    danger: Hsla,
}

impl Palette {
    fn from_theme(cx: &App) -> Self {
        let c = &cx.theme().colors;
        Self {
            background: c.background,
            surface: c.list,
            sidebar: c.sidebar,
            border: c.border,
            text: c.foreground,
            muted: c.muted,
            faint: c.muted_foreground,
            primary: c.primary,
            primary_fg: c.primary_foreground,
            hover: c.list_hover,
            danger: c.danger,
        }
    }
}

/// Align gpui-kit theme colors with PDM's palette overrides (same values
/// the application applies in `apply_theme`).
fn apply_initial_theme(dark: bool, cx: &mut App) {
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    gpui_kit::component::theme::Theme::change(mode, None, cx);
    gpui_kit::component::theme::Theme::update(cx, |theme| {
        theme.mono_font_family = "Space Mono".into();
        theme.radius = px(6.0);
        theme.radius_lg = px(8.0);
        theme.shadow = true;
        let c = &mut theme.colors;
        if dark {
            c.background = hex_color(0x262426);
            c.sidebar = hex_color(0x2b282b);
            c.list = hex_color(0x2e2a2e);
            c.list_hover = hex_color(0x3a363a);
            c.list_active = hex_color(0x454043);
            c.border = hex_color(0x403c40);
            c.foreground = hex_color(0xece5d8);
            c.muted = hex_color(0x3a363a);
            c.muted_foreground = hex_color(0xa79b8d);
            c.primary = hex_color(0x6ea8d8);
            c.primary_foreground = hex_color(0x10151c);
            c.button_primary = hex_color(0x6ea8d8);
            c.button_primary_hover = hex_color(0x82bce2);
            c.button_primary_active = hex_color(0x5b97c6);
            c.button_primary_foreground = hex_color(0x10151c);
            c.button_secondary = hex_color(0x3a363a);
            c.button_secondary_hover = hex_color(0x454043);
            c.button_secondary_active = hex_color(0x302d30);
            c.button_secondary_foreground = hex_color(0xece5d8);
            c.danger = hex_color(0xd96a57);
        } else {
            c.background = hex_color(0xe3dbc5);
            c.sidebar = hex_color(0xdbd0b2);
            c.list = hex_color(0xf0e8d2);
            c.list_hover = hex_color(0xd8cdb0);
            c.list_active = hex_color(0xcbbd9b);
            c.border = hex_color(0xc4b694);
            c.foreground = hex_color(0x2e2a23);
            c.muted = hex_color(0xdcd1b4);
            c.muted_foreground = hex_color(0x6f6552);
            c.primary = hex_color(0x2f6db3);
            c.primary_foreground = hex_color(0xffffff);
            c.button_primary = hex_color(0x2f6db3);
            c.button_primary_hover = hex_color(0x3a7cc4);
            c.button_primary_active = hex_color(0x28609e);
            c.button_primary_foreground = hex_color(0xffffff);
            c.danger = hex_color(0xb3402e);
        }
    });
}

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    image::load_from_memory(APP_ICON_PNG)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

fn icon_element(icon: AssetIcon, color: Hsla, size: Pixels) -> AnyElement {
    gpui_kit::component::Icon::new(icon)
        .text_color(color)
        .w(size)
        .h(size)
        .into_any_element()
}

fn text_el(
    label: impl Into<SharedString>,
    color: Hsla,
    size: Pixels,
    weight: FontWeight,
) -> AnyElement {
    div()
        .text_color(color)
        .text_size(size)
        .font_weight(weight)
        .child(label.into())
        .into_any_element()
}

fn mono_el(
    label: impl Into<SharedString>,
    color: Hsla,
    size: Pixels,
    weight: FontWeight,
) -> AnyElement {
    div()
        .font_family("Space Mono")
        .text_color(color)
        .text_size(size)
        .font_weight(weight)
        .child(label.into())
        .into_any_element()
}

fn progress_bar(palette: &Palette, fraction: f64, color: Hsla, height: Pixels) -> AnyElement {
    div()
        .w_full()
        .h(height)
        .rounded_full()
        .bg(palette.muted)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0.0, 1.0) as f32))
                .rounded_full()
                .bg(color),
        )
        .into_any_element()
}

fn checkbox_visual(palette: &Palette, checked: bool) -> AnyElement {
    div()
        .size(px(18.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if checked {
            palette.primary
        } else {
            palette.border
        })
        .bg(if checked {
            palette.primary
        } else {
            palette.background
        })
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when(checked, |d| {
            d.child(icon_element(AssetIcon::Check, palette.primary_fg, px(12.0)))
        })
        .into_any_element()
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.0} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(windows)]
fn available_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "C" {
        fn GetDiskFreeSpaceExW(
            lp_dir_name: *const u16,
            lp_free_bytes_available: *mut u64,
            lp_total_bytes: *mut u64,
            lp_total_free_bytes: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let (mut free, mut total, mut free_total) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut free_total) };
    if ok != 0 {
        Some(free)
    } else {
        None
    }
}

#[cfg(unix)]
fn available_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let cpath = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(cpath.as_ptr(), &mut stat) } == 0 {
        Some((stat.f_bavail as u64).saturating_mul(stat.f_bsize as u64))
    } else {
        None
    }
}

#[cfg(not(any(windows, unix)))]
fn available_space(_dir: &Path) -> Option<u64> {
    None
}

fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Programs").join("PDM");
        }
        return PathBuf::from(r"C:\Program Files\PDM");
    }
    #[cfg(target_os = "macos")]
    {
        return PathBuf::from("/Applications/PDM");
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("pdm");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/share/pdm");
        }
        return PathBuf::from("/opt/PDM");
    }
    #[allow(unreachable_code)]
    PathBuf::from("PDM")
}

fn discover_manifest(exe_dir: &Path) -> Option<PathBuf> {
    let preferred = exe_dir.join("installer-manifest.json");
    if preferred.is_file() {
        return Some(preferred);
    }
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(exe_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("pdm-installer-manifest") && name.ends_with(".json")
                })
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Welcome,
    Directory,
    Options,
    Progress,
    Done,
    Failed,
}

enum WorkerMsg {
    Progress(usize, usize),
    DownloadProgress(u64, u64),
    Finished(Result<(), String>),
}

struct InstallerApp {
    palette: Palette,
    screen: Screen,
    dir_input: Entity<InputState>,
    manifest: Option<installer_core::Manifest>,
    manifest_path: Option<PathBuf>,
    manifest_error: Option<String>,
    payload_dir: PathBuf,
    required_bytes: u64,
    available: Option<u64>,
    desktop_shortcut: bool,
    register_uninstaller: bool,
    overwrite: bool,
    progress_done: usize,
    progress_total: usize,
    error: Option<String>,
    installed_dir: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    worker_rx: Option<mpsc::Receiver<WorkerMsg>>,
    online_mode: bool,
    downloading: bool,
}

fn make_input(
    window: &mut Window,
    cx: &mut Context<InstallerApp>,
    placeholder: &str,
    default: &str,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder.to_string())
            .default_value(default.to_string())
    })
}

fn input_value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

impl InstallerApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        apply_initial_theme(dark, cx);
        let palette = Palette::from_theme(cx);

        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_default();
        let (payload_dir, manifest_path, manifest, manifest_error, online_mode) = {
            let embedded = embedded_payload_entries();
            match extract_embedded_payload(&embedded) {
                Some((dir, path, found)) => (dir, Some(path), Some(found), None, false),
                None => {
                    let discovered = match discover_manifest(&exe_dir) {
                        Some(path) => match installer_core::Manifest::load(&path) {
                            Ok(found) => {
                                if found.os == std::env::consts::OS
                                    && found.arch == std::env::consts::ARCH
                                {
                                    (Some(path), Some(found), None, false)
                                } else {
                                    (
                                        Some(path),
                                        None,
                                        Some(format!(
                                            "This package is built for {}-{}, not this system ({}-{}).",
                                            found.os,
                                            found.arch,
                                            std::env::consts::OS,
                                            std::env::consts::ARCH
                                        )),
                                        false,
                                    )
                                }
                            }
                            Err(err) => (
                                Some(path),
                                None,
                                Some(format!("Invalid manifest: {err}")),
                                false,
                            ),
                        },
                        // No embedded/beside payload: online setup mode —
                        // the wizard downloads the payload at install time.
                        None => (None, None, None, true),
                    };
                    (
                        exe_dir.clone(),
                        discovered.0,
                        discovered.1,
                        discovered.2,
                        discovered.3,
                    )
                }
            }
        };
        let required_bytes = manifest.as_ref().map_or(0, |m| m.total_bytes());
        let default_dir = default_install_dir();
        let dir_input = make_input(
            window,
            cx,
            "Installation folder",
            &default_dir.display().to_string(),
        );
        let available = available_space(&default_dir);

        let mut app = Self {
            palette,
            screen: Screen::Welcome,
            dir_input,
            manifest,
            manifest_path,
            manifest_error,
            payload_dir,
            required_bytes,
            available,
            desktop_shortcut: false,
            register_uninstaller: true,
            overwrite: true,
            progress_done: 0,
            progress_total: 0,
            error: None,
            installed_dir: None,
            cancel: Arc::new(AtomicBool::new(false)),
            worker_rx: None,
            online_mode,
            downloading: false,
        };

        let _tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.poll_worker() {
                    cx.notify();
                }
            });
        });
        _tick.detach();
        app.screen = if app.manifest_error.is_some() {
            Screen::Failed
        } else {
            Screen::Welcome
        };
        app
    }

    fn poll_worker(&mut self) -> bool {
        let Some(rx) = self.worker_rx.take() else {
            return false;
        };
        let mut changed = false;
        let mut finished = false;
        while let Ok(msg) = rx.try_recv() {
            changed = true;
            match msg {
                WorkerMsg::DownloadProgress(done, total) => {
                    self.downloading = true;
                    self.progress_done = done as usize;
                    self.progress_total = total as usize;
                }
                WorkerMsg::Progress(done, total) => {
                    self.downloading = false;
                    self.progress_done = done;
                    self.progress_total = total;
                }
                WorkerMsg::Finished(Ok(())) => {
                    self.screen = Screen::Done;
                    finished = true;
                }
                WorkerMsg::Finished(Err(err)) => {
                    self.screen = Screen::Failed;
                    self.error = Some(if err.contains("cancelled") {
                        "Installation cancelled. Any previous installation was restored."
                            .to_string()
                    } else {
                        err
                    });
                    finished = true;
                }
            }
        }
        if !finished {
            self.worker_rx = Some(rx);
        }
        changed
    }

    fn target_dir(&self, cx: &App) -> PathBuf {
        PathBuf::from(input_value(&self.dir_input, cx).trim())
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        let manifest_path = self.manifest_path.clone();
        if manifest_path.is_none() && !self.online_mode {
            self.screen = Screen::Failed;
            self.error = Some("No installer manifest found.".to_string());
            cx.notify();
            return;
        }
        let target = self.target_dir(cx);
        if target.as_os_str().is_empty() {
            self.error = Some("Choose an installation folder.".to_string());
            self.screen = Screen::Failed;
            cx.notify();
            return;
        }
        self.available = available_space(&target);
        if let Some(available) = self.available {
            if available < self.required_bytes {
                self.error = Some(format!(
                    "Not enough disk space: need {}, available {}.",
                    fmt_bytes(self.required_bytes),
                    fmt_bytes(available)
                ));
                self.screen = Screen::Failed;
                cx.notify();
                return;
            }
        }

        self.screen = Screen::Progress;
        self.error = None;
        self.progress_done = 0;
        self.progress_total = self.manifest.as_ref().map_or(0, |m| m.files.len());
        self.installed_dir = Some(target.clone());
        self.cancel.store(false, Ordering::SeqCst);

        let (tx, rx) = mpsc::channel::<WorkerMsg>();
        self.worker_rx = Some(rx);
        let cancel = self.cancel.clone();
        let payload = self.payload_dir.clone();
        let opts = installer_runtime::InstallOptions {
            overwrite: self.overwrite,
            shortcuts: true,
            desktop_shortcut: self.desktop_shortcut,
            register_uninstaller: self.register_uninstaller,
        };
        let online = self.online_mode;
        let version = env!("CARGO_PKG_VERSION").to_string();
        std::thread::spawn(move || {
            let result = if online {
                installer_runtime::install_online(
                    &version,
                    &target,
                    &opts,
                    &cancel,
                    &mut |done, total| {
                        if cancel.load(Ordering::SeqCst) {
                            return false;
                        }
                        let _ = tx.send(WorkerMsg::DownloadProgress(done, total));
                        true
                    },
                    &mut |done, total| {
                        if cancel.load(Ordering::SeqCst) {
                            return false;
                        }
                        let _ = tx.send(WorkerMsg::Progress(done, total));
                        true
                    },
                )
            } else {
                installer_runtime::install_from_manifest(
                    &manifest_path.unwrap_or_default(),
                    &payload,
                    &target,
                    &opts,
                    &mut |done, total| {
                        if cancel.load(Ordering::SeqCst) {
                            return false;
                        }
                        let _ = tx.send(WorkerMsg::Progress(done, total));
                        true
                    },
                )
            };
            let _ = tx.send(WorkerMsg::Finished(
                result.map(|_| ()).map_err(|err| err.to_string()),
            ));
        });
        cx.notify();
    }

    fn launch_app(&self) {
        if let Some(dir) = &self.installed_dir {
            let exe = if cfg!(windows) {
                dir.join("pdm.exe")
            } else {
                dir.join("pdm")
            };
            if exe.exists() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
    }

    fn header(&self, title: &str, subtitle: &str) -> AnyElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(self.palette.border)
            .bg(self.palette.sidebar)
            .child(
                div()
                    .size(px(40.0))
                    .rounded(px(10.0))
                    .flex_shrink_0()
                    .bg(self.palette.surface)
                    .border_1()
                    .border_color(self.palette.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_element(
                        AssetIcon::Download,
                        self.palette.primary,
                        px(22.0),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(text_el(
                        title,
                        self.palette.text,
                        px(15.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(text_el(
                        subtitle,
                        self.palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element()
    }

    fn option_row(
        &self,
        id: &'static str,
        label: &'static str,
        desc: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut InstallerApp) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(px(6.0))
            .border_1()
            .border_color(self.palette.border)
            .bg(self.palette.surface)
            .cursor_pointer()
            .hover(|s| s.bg(self.palette.hover))
            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                on_toggle(this);
                cx.notify();
            }))
            .child(checkbox_visual(&self.palette, checked))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(text_el(
                        label,
                        self.palette.text,
                        px(13.0),
                        FontWeight::MEDIUM,
                    ))
                    .child(text_el(
                        desc,
                        self.palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element()
    }

    fn screen_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let summary = match &self.manifest {
            Some(m) => format!(
                "{} {} · {} · {} files · {}",
                m.product,
                m.version,
                m.os,
                m.files.len(),
                fmt_bytes(m.total_bytes())
            ),
            None => {
                if self.online_mode {
                    format!(
                        "PDM {} · Internet required · downloads the app at install time",
                        env!("CARGO_PKG_VERSION")
                    )
                } else {
                    "No package manifest found.".to_string()
                }
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(div().size(px(72.0)).rounded(px(18.0)).bg(p.primary).flex().items_center().justify_center().child(
                icon_element(AssetIcon::Download, p.primary_fg, px(36.0)),
            ))
            .child(text_el("Install PDM", p.text, px(22.0), FontWeight::SEMIBOLD))
            .child(
                div()
                    .max_w(px(440.0))
                    .child(text_el(
                        "PDM is a fast, native download manager for Windows, Linux and macOS. Your downloads, settings and history stay untouched by the installer.",
                        p.faint,
                        px(13.0),
                        FontWeight::NORMAL,
                    )),
            )
            .child(mono_el(summary, p.muted, px(12.0), FontWeight::NORMAL))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .pt_2()
                    .child(
                        Button::new("welcome-continue")
                            .rounded(px(6.0))
                            .primary()
                            .label("Continue")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.screen = Screen::Directory;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("welcome-cancel")
                            .rounded(px(6.0))
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    ),
            )
            .into_any_element()
    }

    fn screen_directory(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let available = match self.available {
            Some(bytes) => format!("Available: {}", fmt_bytes(bytes)),
            None => "Available: unknown".to_string(),
        };
        let space_warn = matches!(self.available, Some(a) if a < self.required_bytes);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(text_el("Installation folder", p.text, px(16.0), FontWeight::SEMIBOLD))
            .child(text_el(
                "PDM will be installed into this folder. Your download history, settings and downloads are stored separately and are never touched.",
                p.faint,
                px(13.0),
                FontWeight::NORMAL,
            ))
            .child(Input::new(&self.dir_input.clone()).h(px(32.0)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(mono_el(
                        format!("Required: {}", fmt_bytes(self.required_bytes)),
                        p.muted,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(mono_el(
                        available,
                        if space_warn { p.danger } else { p.muted },
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .when(space_warn, |d| {
                d.child(text_el(
                    "Not enough free disk space in this folder.",
                    p.danger,
                    px(12.0),
                    FontWeight::MEDIUM,
                ))
            })
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(
                        Button::new("dir-back")
                            .rounded(px(6.0))
                            .ghost()
                            .label("Back")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.screen = Screen::Welcome;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("dir-continue")
                            .rounded(px(6.0))
                            .primary()
                            .label("Continue")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                let target = this.target_dir(cx);
                                this.available = available_space(&target);
                                if target.as_os_str().is_empty() {
                                    this.error = Some("Choose an installation folder.".into());
                                    this.screen = Screen::Failed;
                                } else if matches!(this.available, Some(a) if a < this.required_bytes) {
                                    this.error = Some(format!(
                                        "Not enough disk space: need {}, available {}.",
                                        fmt_bytes(this.required_bytes),
                                        fmt_bytes(this.available.unwrap_or(0))
                                    ));
                                    this.screen = Screen::Failed;
                                } else {
                                    this.screen = Screen::Options;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn screen_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .child(text_el("Installation options", p.text, px(16.0), FontWeight::SEMIBOLD))
            .child(text_el(
                "Shortcuts and registration only. Your PDM data (database, settings, downloads) is never modified by installing or uninstalling.",
                p.faint,
                px(13.0),
                FontWeight::NORMAL,
            ))
            .child(self.option_row(
                "opt-desktop",
                "Desktop shortcut",
                "Also create a PDM shortcut on the Desktop.",
                self.desktop_shortcut,
                cx,
                |this| this.desktop_shortcut = !this.desktop_shortcut,
            ))
            .child(self.option_row(
                "opt-register",
                "Register uninstaller",
                "Add PDM to Windows' installed apps list (no effect on other systems).",
                self.register_uninstaller,
                cx,
                |this| this.register_uninstaller = !this.register_uninstaller,
            ))
            .child(self.option_row(
                "opt-overwrite",
                "Overwrite existing installation",
                "Replace program files when PDM is already installed here (upgrade).",
                self.overwrite,
                cx,
                |this| this.overwrite = !this.overwrite,
            ))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(
                        Button::new("opt-back")
                            .rounded(px(6.0))
                            .ghost()
                            .label("Back")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.screen = Screen::Directory;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("opt-install")
                            .rounded(px(6.0))
                            .primary()
                            .label("Install")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.start_install(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn screen_progress(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let fraction = if self.progress_total > 0 {
            self.progress_done as f64 / self.progress_total as f64
        } else {
            0.0
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_center()
            .gap_4()
            .p_8()
            .child(text_el(
                "Installing PDM…",
                p.text,
                px(16.0),
                FontWeight::SEMIBOLD,
            ))
            .child(progress_bar(p, fraction, p.primary, px(8.0)))
            .child(mono_el(
                if self.downloading {
                    format!(
                        "Downloading… {} / {}",
                        fmt_bytes(self.progress_done as u64),
                        fmt_bytes(self.progress_total as u64)
                    )
                } else {
                    format!("{} of {} files", self.progress_done, self.progress_total)
                },
                p.muted,
                px(12.0),
                FontWeight::NORMAL,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(text_el("", p.faint, px(12.0), FontWeight::NORMAL))
                    .child(
                        Button::new("progress-cancel")
                            .rounded(px(6.0))
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.cancel.store(true, Ordering::SeqCst);
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn screen_done(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let dir = self
            .installed_dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(icon_element(AssetIcon::CircleCheck, p.primary, px(56.0)))
            .child(text_el(
                "PDM installed",
                p.text,
                px(20.0),
                FontWeight::SEMIBOLD,
            ))
            .child(mono_el(dir, p.muted, px(12.0), FontWeight::NORMAL))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .pt_2()
                    .child(
                        Button::new("done-launch")
                            .rounded(px(6.0))
                            .secondary()
                            .label("Launch PDM")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.launch_app();
                                cx.quit();
                            })),
                    )
                    .child(
                        Button::new("done-finish")
                            .rounded(px(6.0))
                            .primary()
                            .label("Finish")
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    ),
            )
            .into_any_element()
    }

    fn screen_failed(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(icon_element(AssetIcon::CircleAlert, p.danger, px(52.0)))
            .child(text_el(
                "Installation stopped",
                p.text,
                px(18.0),
                FontWeight::SEMIBOLD,
            ))
            .child(
                div().max_w(px(460.0)).child(text_el(
                    self.error
                        .clone()
                        .or_else(|| self.manifest_error.clone())
                        .unwrap_or_else(|| "Unknown error.".to_string()),
                    p.faint,
                    px(13.0),
                    FontWeight::NORMAL,
                )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .pt_2()
                    .child(
                        Button::new("failed-back")
                            .rounded(px(6.0))
                            .secondary()
                            .label("Back")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.error = None;
                                this.screen = Screen::Directory;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("failed-finish")
                            .rounded(px(6.0))
                            .ghost()
                            .label("Finish")
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    ),
            )
            .into_any_element()
    }
}

impl Render for InstallerApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let subtitle = match &self.manifest {
            Some(m) => format!("{} · {} · {}", m.version, m.os, m.arch),
            None => "Installer".to_string(),
        };
        let body: AnyElement = match self.screen {
            Screen::Welcome => self.screen_welcome(cx),
            Screen::Directory => self.screen_directory(cx),
            Screen::Options => self.screen_options(cx),
            Screen::Progress => self.screen_progress(cx),
            Screen::Done => self.screen_done(cx),
            Screen::Failed => self.screen_failed(cx),
        };
        div()
            .id("installer-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(self.palette.background)
            .text_color(self.palette.text)
            .child(self.header("PDM Installer", &subtitle))
            .child(body)
    }
}

fn main() {
    // Silent/CLI mode: any arguments go to the installer runtime
    // (install / uninstall / verify), never opening the wizard.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        // Embedded-payload setup driven silently (auto-updater): extract
        // the payload and install without opening the wizard.
        if args.first().map(String::as_str) == Some("install")
            && arg_flag(&args, "--manifest").is_none()
        {
            let entries = embedded_payload_entries();
            if !entries.is_empty() {
                let target = arg_flag(&args, "--dir")
                    .map(PathBuf::from)
                    .unwrap_or_else(default_install_dir);
                let opts = installer_runtime::InstallOptions {
                    overwrite: !arg_has(&args, "--no-overwrite"),
                    shortcuts: !arg_has(&args, "--no-shortcuts"),
                    desktop_shortcut: arg_has(&args, "--desktop"),
                    register_uninstaller: !arg_has(&args, "--no-register"),
                };
                let code = match extract_embedded_payload(&entries) {
                    Some((dir, manifest_path, _)) => {
                        let mut last = 0usize;
                        let result = installer_runtime::install_from_manifest(
                            &manifest_path,
                            &dir,
                            &target,
                            &opts,
                            &mut |done, total| {
                                if done != last {
                                    println!("progress {done}/{total}");
                                    last = done;
                                }
                                true
                            },
                        );
                        match result {
                            Ok(installed) => {
                                println!("installed to {}", target.display());
                                println!("uninstall record: {}", installed.record_file.display());
                                0
                            }
                            Err(err) => {
                                eprintln!("installation failed: {err}");
                                1
                            }
                        }
                    }
                    None => {
                        eprintln!("embedded payload could not be extracted");
                        1
                    }
                };
                std::process::exit(code);
            }
        }
        std::process::exit(installer_runtime::run_cli(&args));
    }

    gpui_kit::application()
        .with_assets(InstallerAssets)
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

            let mut options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("PDM Installer".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };
            options.window_bounds =
                Some(WindowBounds::centered(None, size(px(680.0), px(540.0)), cx));
            options.window_min_size = Some(size(px(600.0), px(460.0)));
            options.icon = load_window_icon();

            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(move |cx| InstallerApp::new(window, cx))
            });
            cx.spawn(async move |_| match opened.await {
                Ok(_) => tracing::info!("installer window opened"),
                Err(err) => tracing::error!(error = %err, "failed to open installer window"),
            })
            .detach();
        });
}
