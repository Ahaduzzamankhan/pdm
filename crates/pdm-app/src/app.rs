//! GPUI view: the whole PDM window.
//!
//! Raw `div` layout driven by a restrained semantic palette derived from the
//! active `gpui-component` theme (light/dark). Heavyweight controls (buttons,
//! text inputs) come from `gpui-component`; everything else is plain divs so
//! the layout stays predictable. State changes arrive over the service
//! channel (see `services::mod`) and are drained at the top of `render`, so
//! engine progress coalesces into at most one repaint per frame tick.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use download_engine::{EngineEvent, EnginePhase};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    theme::ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tray_icon::menu::MenuItem;

use crate::format;
use crate::models::{
    AppInfo, AppSettings, CategoryDto, DownloadDto, HistoryDto, ProbeDto, QueueInfo,
};
use crate::services::{AddRequest, Command, NoticeKind, PickTarget, UiEvent, UpdateUiEvent};

gpui_kit::actions!(
    pdm,
    [
        AddDownload,
        PauseSelected,
        ResumeSelected,
        CancelSelected,
        RemoveSelected,
        FocusSearch,
        OpenSettings,
        CloseTopDialog,
        RefreshDownloads,
        SelectAllVisible,
        ToggleDetails,
        ToggleSidebar,
    ]
);

const CONTEXT: &str = "PDM";

pub fn bind_keys(cx: &mut App) {
    // NOTE: `KeyBinding::new` parses with `Keystroke::parse` (no OS), so the
    // `secondary-` prefix is rejected and would panic at startup. Bind the
    // explicit ctrl/cmd variants instead.
    cx.bind_keys([
        KeyBinding::new("ctrl-n", AddDownload, Some(CONTEXT)),
        KeyBinding::new("cmd-n", AddDownload, Some(CONTEXT)),
        KeyBinding::new("ctrl-f", FocusSearch, Some(CONTEXT)),
        KeyBinding::new("cmd-f", FocusSearch, Some(CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, Some(CONTEXT)),
        KeyBinding::new("cmd-,", OpenSettings, Some(CONTEXT)),
        KeyBinding::new("escape", CloseTopDialog, Some(CONTEXT)),
        KeyBinding::new("ctrl-p", PauseSelected, Some(CONTEXT)),
        KeyBinding::new("delete", RemoveSelected, Some(CONTEXT)),
        KeyBinding::new("backspace", RemoveSelected, Some(CONTEXT)),
        KeyBinding::new("ctrl-a", SelectAllVisible, Some(CONTEXT)),
        KeyBinding::new("cmd-a", SelectAllVisible, Some(CONTEXT)),
        KeyBinding::new("ctrl-i", ToggleDetails, Some(CONTEXT)),
        KeyBinding::new("ctrl-b", ToggleSidebar, Some(CONTEXT)),
        KeyBinding::new("cmd-b", ToggleSidebar, Some(CONTEXT)),
        KeyBinding::new("f5", RefreshDownloads, Some(CONTEXT)),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Downloading,
    Queued,
    Paused,
    Completed,
    Failed,
}

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Filter::All => "All Downloads",
            Filter::Downloading => "Downloading",
            Filter::Queued => "Queues",
            Filter::Paused => "Paused",
            Filter::Completed => "Completed",
            Filter::Failed => "Failed",
        }
    }
    fn matches(self, item: &DownloadDto) -> bool {
        match self {
            Filter::All => true,
            Filter::Downloading => format::is_active(&item.status),
            Filter::Queued => item.status == "queued" || item.queued,
            Filter::Paused => matches!(item.status.as_str(), "paused" | "canceled"),
            Filter::Completed => item.status == "completed",
            Filter::Failed => item.status == "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Name,
    Size,
    Status,
    Progress,
    Speed,
    DateAdded,
}

impl SortKey {
    fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Status => "Status",
            SortKey::Progress => "Progress",
            SortKey::Speed => "Speed",
            SortKey::DateAdded => "Date added",
        }
    }
}

#[derive(Debug, Clone)]
struct Notice {
    kind: NoticeKind,
    message: String,
    at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    Ready,
    Installing,
    Failed,
}

pub struct PdmApp {
    cmd_tx: Sender<Command>,
    events_rx: Receiver<UiEvent>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    list_scroll_x: ScrollHandle,
    _subscriptions: Vec<Subscription>,

    downloads: Vec<DownloadDto>,
    settings: AppSettings,
    categories: Vec<CategoryDto>,
    queue: QueueInfo,
    info: Option<AppInfo>,
    history: Vec<HistoryDto>,
    loading: bool,
    loaded_once: bool,
    applied_theme: Option<String>,
    theme_dark: bool,

    filter: Filter,
    category_filter: Option<i64>,
    search_input: Entity<InputState>,
    search_query: String,
    sort_key: SortKey,
    sort_ascending: bool,

    selection: Vec<String>,
    focused_id: Option<String>,
    show_details: bool,
    show_sidebar: bool,

    search_focus_pending: bool,

    // Add-download dialog
    show_add: bool,
    add_url: Entity<InputState>,
    add_name: Entity<InputState>,
    add_dir: Entity<InputState>,
    add_connections: Entity<InputState>,
    add_schedule: Entity<InputState>,
    add_mirrors: Entity<InputState>,
    add_start_now: bool,
    add_speed: Entity<InputState>,
    video_probe: Option<crate::models::VideoProbeDto>,
    video_format: String,
    probing: bool,
    probe: Option<ProbeDto>,
    add_error: Option<String>,
    adding: bool,

    // Settings dialog
    show_settings: bool,
    set_dir: Entity<InputState>,
    set_max_concurrent: Entity<InputState>,
    set_max_connections: Entity<InputState>,
    set_max_total: Entity<InputState>,
    set_speed: Entity<InputState>,
    set_proxy: Entity<InputState>,
    set_pause_time: Entity<InputState>,
    set_resume_time: Entity<InputState>,
    settings_theme: String,
    settings_auto_start: bool,
    settings_notifications: bool,
    settings_auto_check: bool,
    settings_completion_action: String,
    settings_clipboard: bool,
    settings_auto_extract: bool,
    settings_scan: bool,
    update_state: UpdateUiState,
    update_latest_version: String,
    update_notes: String,
    update_asset_name: String,
    update_size: u64,
    update_downloaded: u64,
    update_total: u64,
    update_speed: i64,
    update_last_progress: Option<(u64, Instant)>,
    update_error: String,
    settings_error: Option<String>,
    saving_settings: bool,

    // History + confirm dialogs
    show_history: bool,
    show_confirm_delete: bool,
    delete_files: bool,

    notices: Vec<Notice>,
    logged_first_render: bool,
    tray_stats_item: Option<MenuItem>,
    tray_stats_last: String,
    close_to_tray: bool,
    /// True once the tray Quit item was used: the window may then really
    /// close (otherwise closing only hides PDM in the tray).
    quitting: Arc<AtomicBool>,
    context_menu: Option<(String, Point<Pixels>)>,
    deferred_events: Vec<UiEvent>,
    last_clipboard: String,
    pending_clipboard_url: Option<String>,
    last_completion_action_id: Option<String>,
    speed_history: VecDeque<u64>,
    speed_history_id: Option<String>,
    speed_tick: u64,
    ui_tx: Sender<UiEvent>,
    tray_popup: Option<(AnyWindowHandle, Entity<TrayPopup>)>,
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
    accent: Hsla,
    accent_fg: Hsla,
    hover: Hsla,
    selected: Hsla,
    success: Hsla,
    warning: Hsla,
    danger: Hsla,
    danger_fg: Hsla,
    info: Hsla,
    chart_1: Hsla,
    chart_2: Hsla,
}

impl Palette {
    fn from_theme(cx: &App) -> Self {
        let t = cx.theme();
        let c = &t.colors;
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
            accent: c.accent,
            accent_fg: c.accent_foreground,
            hover: c.list_hover,
            selected: c.list_active,
            success: c.success,
            warning: c.warning,
            danger: c.danger,
            danger_fg: c.danger_foreground,
            info: c.info,
            chart_1: c.chart_1,
            chart_2: c.chart_2,
        }
    }

    fn status_color(&self, status: &str) -> Hsla {
        match status {
            "downloading" => self.primary,
            "connecting" => self.warning,
            "queued" => self.faint,
            "paused" | "canceled" => self.warning,
            "completed" => self.success,
            "failed" => self.danger,
            _ => self.faint,
        }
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

fn overlay_color() -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.45,
    }
}

fn set_input(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<PdmApp>,
) {
    input.update(cx, |state, cx| {
        state.set_value(value.to_string(), window, cx);
    });
}

fn shutdown_pc() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("shutdown")
            .args(["/s", "/t", "60"])
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("shutdown")
            .args(["-h", "+1"])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("shutdown")
            .args(["-h", "+1"])
            .spawn();
    }
}

fn is_video_site(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    const VIDEO_HOSTS: &[&str] = &[
        "youtube.com",
        "www.youtube.com",
        "m.youtube.com",
        "music.youtube.com",
        "youtu.be",
        "youtube-nocookie.com",
        "www.youtube-nocookie.com",
        "vimeo.com",
        "tiktok.com",
        "www.tiktok.com",
        "instagram.com",
        "www.instagram.com",
        "twitter.com",
        "x.com",
        "twitch.tv",
        "www.twitch.tv",
        "dailymotion.com",
        "reddit.com",
        "www.reddit.com",
        "soundcloud.com",
    ];
    VIDEO_HOSTS.contains(&host.as_str())
}

fn input_value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

fn make_input(
    window: &mut Window,
    cx: &mut Context<PdmApp>,
    placeholder: &str,
    default: &str,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder.to_string())
            .default_value(default.to_string())
    })
}

impl PdmApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        cmd_tx: Sender<Command>,
        events_rx: Receiver<UiEvent>,
        ui_tx: Sender<UiEvent>,
        tray_stats_item: Option<MenuItem>,
        close_to_tray: bool,
        initial_theme: Option<String>,
    ) -> Self {
        let search_input = make_input(window, cx, "Search downloads…", "");
        let add_url = make_input(window, cx, "https://example.com/file.zip", "");
        let add_name = make_input(window, cx, "File name (optional)", "");
        let add_dir = make_input(window, cx, "Destination folder", "");
        let add_connections = make_input(window, cx, "32", "32");
        let add_schedule = make_input(window, cx, "Schedule (RFC 3339, optional)", "");
        let add_mirrors = make_input(window, cx, "Mirror URLs, comma-separated (optional)", "");
        let set_dir = make_input(window, cx, "Download folder", "");
        let set_max_concurrent = make_input(window, cx, "3", "3");
        let set_max_connections = make_input(window, cx, "32", "32");
        let set_max_total = make_input(window, cx, "64", "64");
        let set_speed = make_input(window, cx, "Unlimited", "");
        let add_speed = make_input(window, cx, "Speed limit KB/s (optional)", "");
        let set_proxy = make_input(
            window,
            cx,
            "http://127.0.0.1:7890 or socks5://127.0.0.1:1080",
            "",
        );
        let set_pause_time = make_input(window, cx, "07:00", "");
        let set_resume_time = make_input(window, cx, "23:00", "");

        let quitting = Arc::new(AtomicBool::new(false));
        let mut app = Self {
            cmd_tx,
            events_rx,
            ui_tx,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            list_scroll_x: ScrollHandle::new(),
            _subscriptions: Vec::new(),
            downloads: Vec::new(),
            settings: AppSettings::default(),
            categories: Vec::new(),
            queue: QueueInfo {
                pending: 0,
                active: 0,
                max_concurrent: 3,
                global_speed_limit: None,
            },
            info: None,
            history: Vec::new(),
            loading: true,
            loaded_once: false,
            applied_theme: None,
            theme_dark: false,
            filter: Filter::All,
            category_filter: None,
            search_input: search_input.clone(),
            search_query: String::new(),
            sort_key: SortKey::DateAdded,
            sort_ascending: false,
            selection: Vec::new(),
            focused_id: None,
            show_details: false,
            show_sidebar: true,
            search_focus_pending: false,
            show_add: false,
            add_url: add_url.clone(),
            add_name: add_name.clone(),
            add_dir: add_dir.clone(),
            add_connections: add_connections.clone(),
            add_schedule,
            add_mirrors,
            add_start_now: true,
            add_speed: add_speed.clone(),
            video_probe: None,
            video_format: "bv*+ba/best".to_string(),
            probing: false,
            probe: None,
            add_error: None,
            adding: false,
            show_settings: false,
            set_dir: set_dir.clone(),
            set_max_concurrent: set_max_concurrent.clone(),
            set_max_connections: set_max_connections.clone(),
            set_max_total: set_max_total.clone(),
            set_speed: set_speed.clone(),
            set_proxy: set_proxy.clone(),
            set_pause_time: set_pause_time.clone(),
            set_resume_time: set_resume_time.clone(),
            settings_theme: "system".to_string(),
            settings_auto_start: true,
            settings_notifications: true,
            settings_auto_check: true,
            settings_completion_action: "none".to_string(),
            settings_clipboard: false,
            settings_auto_extract: false,
            settings_scan: false,
            update_state: UpdateUiState::Idle,
            update_latest_version: String::new(),
            update_notes: String::new(),
            update_asset_name: String::new(),
            update_size: 0,
            update_downloaded: 0,
            update_total: 0,
            update_speed: 0,
            update_last_progress: None,
            update_error: String::new(),
            settings_error: None,
            saving_settings: false,
            show_history: false,
            show_confirm_delete: false,
            delete_files: false,
            notices: Vec::new(),
            logged_first_render: false,
            tray_stats_item,
            tray_stats_last: String::new(),
            close_to_tray,
            quitting: quitting.clone(),
            context_menu: None,
            deferred_events: Vec::new(),
            last_clipboard: String::new(),
            pending_clipboard_url: None,
            last_completion_action_id: None,
            speed_history: VecDeque::new(),
            speed_history_id: None,
            speed_tick: 0,
            tray_popup: None,
        };

        // Closing the window sends PDM to the tray (downloads keep running
        // in the background); only the tray Quit item exits the app. Without
        // a tray, default close behavior is always kept.
        if close_to_tray {
            let quitting = quitting.clone();
            window.on_window_should_close(cx, move |window, _cx| {
                if quitting.load(Ordering::SeqCst) {
                    // Quit from the tray: let the window close for real.
                    return true;
                }
                window.minimize_window();
                false
            });
        }

        // Search field: mirror text into view state on every change.
        let search_sub = cx.subscribe(&search_input, |this: &mut Self, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        app._subscriptions.push(search_sub);

        // Add-URL field: Enter probes the URL.
        let add_url_sub = cx.subscribe(&add_url, |this: &mut Self, input, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let url = input.read(cx).value().to_string();
                if !url.trim().is_empty() {
                    this.probing = true;
                    this.probe = None;
                    this.add_error = None;
                    this.send(Command::Probe(url));
                    cx.notify();
                }
            }
        });
        app._subscriptions.push(add_url_sub);

        // Event-driven repaint tick: poll the service channel and only
        // notify (repaint) when events actually arrived or a toast is due
        // to expire. Idle windows cost ~nothing instead of a full render
        // + deep-clone pass eight times a second. Events are applied in
        // `render` (which has the Window some handlers need).
        let _tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.poll_clipboard(cx);
                    if this.poll_events() || this.pending_clipboard_url.is_some() {
                        cx.notify();
                    }
                });
            }
        });
        // Detach so the loop lives for the window's lifetime.
        _tick.detach();

        // Paint the first frame in the saved theme instead of gpui-kit's
        // light default (no white flash while async settings load).
        if let Some(theme) = initial_theme {
            app.settings.theme = theme;
        }
        app.apply_theme(window, cx);

        app.send(Command::Load);
        app
    }

    fn send(&self, cmd: Command) {
        let _ = self.cmd_tx.send(cmd);
    }

    fn push_notice(&mut self, kind: NoticeKind, message: impl Into<String>) {
        if kind != NoticeKind::Error && !self.settings.notifications_enabled {
            return;
        }
        self.notices.push(Notice {
            kind,
            message: message.into(),
            at: Instant::now(),
        });
        if self.notices.len() > 4 {
            self.notices.remove(0);
        }
    }

    // ---------------------------------------------------------------- events

    /// Drain the service channel into the deferred queue without touching
    /// the window. Returns true when a repaint is worthwhile.
    fn poll_clipboard(&mut self, cx: &mut Context<Self>) {
        if !self.settings.clipboard_capture {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let trimmed = text.trim();
        if trimmed == self.last_clipboard {
            return;
        }
        self.last_clipboard = trimmed.to_string();
        let is_url = (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
            && trimmed.len() > 10
            && !trimmed.contains(char::is_whitespace);
        if is_url && !self.show_add && self.pending_clipboard_url.is_none() {
            self.pending_clipboard_url = Some(trimmed.to_string());
        }
    }

    fn poll_events(&mut self) -> bool {
        while let Ok(event) = self.events_rx.try_recv() {
            self.deferred_events.push(event);
        }
        // Bandwidth-graph sampling (every ~1s of ticks).
        self.speed_tick += 1;
        if self.speed_tick.is_multiple_of(8)
            && let Some(focused) = self.focused_id.clone()
        {
            if self.speed_history_id.as_deref() != Some(focused.as_str()) {
                self.speed_history_id = Some(focused.clone());
                self.speed_history.clear();
            }
            if let Some(item) = self.downloads.iter().find(|d| d.id == focused) {
                self.speed_history.push_back(item.speed.max(0) as u64);
                while self.speed_history.len() > 90 {
                    self.speed_history.pop_front();
                }
            }
        }
        !self.deferred_events.is_empty()
            || self
                .notices
                .first()
                .is_some_and(|notice| notice.at.elapsed() >= Duration::from_secs(6))
    }

    fn drain_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notices
            .retain(|notice| notice.at.elapsed() < Duration::from_secs(6));
        let queued = std::mem::take(&mut self.deferred_events);
        for event in queued {
            self.apply_event(event, window, cx);
        }
        while let Ok(event) = self.events_rx.try_recv() {
            self.apply_event(event, window, cx);
        }
        self.update_tray_stats();
    }

    fn apply_event(&mut self, event: UiEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            UiEvent::Loaded {
                downloads,
                settings,
                categories,
                queue,
                info,
            } => {
                self.downloads = downloads;
                self.settings = settings;
                self.settings_theme = self.settings.theme.clone();
                self.categories = categories;
                self.queue = queue;
                self.info = Some(info);
                self.loading = false;
                self.loaded_once = true;
                self.prune_selection();
                self.apply_theme(window, cx);
            }
            UiEvent::Engine(event) => self.apply_engine_event(&event),
            UiEvent::Queue(queue) => self.queue = queue,
            UiEvent::VideoProbe(result) => {
                self.probing = false;
                match result {
                    Ok(probe) => {
                        self.video_probe = Some(probe);
                        self.add_error = None;
                    }
                    Err(err) => {
                        self.video_probe = None;
                        self.add_error = Some(err);
                    }
                }
            }
            UiEvent::ProbeResult(result) => {
                self.probing = false;
                match result {
                    Ok(probe) => {
                        let name = probe.file_name.clone();
                        self.probe = Some(probe);
                        self.add_error = None;
                        set_input(&self.add_name.clone(), &name, window, cx);
                    }
                    Err(err) => {
                        self.probe = None;
                        self.add_error = Some(err);
                    }
                }
            }
            UiEvent::AddResult(result) => {
                self.adding = false;
                match result {
                    Ok(dto) => {
                        self.show_add = false;
                        self.add_error = None;
                        self.probe = None;
                        set_input(&self.add_url.clone(), "", window, cx);
                        set_input(&self.add_name.clone(), "", window, cx);
                        set_input(&self.add_schedule.clone(), "", window, cx);
                        set_input(&self.add_mirrors.clone(), "", window, cx);
                        let id = dto.id.clone();
                        self.push_notice(NoticeKind::Success, format!("Added {}", dto.file_name));
                        self.merge_download(dto);
                        self.selection = vec![id.clone()];
                        self.focused_id = Some(id);
                    }
                    Err(err) => {
                        self.add_error = Some(err);
                    }
                }
            }
            UiEvent::SettingsSaved(result) => {
                let was_open = self.show_settings;
                self.saving_settings = false;
                match result {
                    Ok(settings) => {
                        self.settings = settings;
                        self.show_settings = false;
                        self.settings_error = None;
                        self.sync_settings_inputs(window, cx);
                        self.apply_theme(window, cx);
                        if was_open {
                            self.push_notice(NoticeKind::Success, "Settings saved");
                        }
                        self.send(Command::Load);
                    }
                    Err(err) => {
                        self.settings_error = Some(err);
                    }
                }
            }
            UiEvent::History(rows) => {
                self.history = rows;
            }
            UiEvent::DirectoryPicked { target, path } => {
                if let Some(path) = path {
                    match target {
                        PickTarget::AddDirectory => {
                            set_input(&self.add_dir.clone(), &path, window, cx)
                        }
                        PickTarget::SettingsDirectory => {
                            set_input(&self.set_dir.clone(), &path, window, cx)
                        }
                    }
                }
            }
            UiEvent::Notice(notice) => {
                self.push_notice(notice.kind, notice.message);
            }
            UiEvent::Update(event) => match event {
                UpdateUiEvent::Checking => {
                    self.update_state = UpdateUiState::Checking;
                }
                UpdateUiEvent::UpToDate { latest } => {
                    self.update_latest_version = latest;
                    self.update_state = UpdateUiState::UpToDate;
                }
                UpdateUiEvent::Available {
                    version,
                    notes,
                    asset_name,
                    size,
                } => {
                    self.update_latest_version = version;
                    self.update_notes = notes.chars().take(600).collect();
                    self.update_asset_name = asset_name;
                    self.update_size = size;
                    self.update_downloaded = 0;
                    self.update_total = size;
                    self.update_speed = 0;
                    self.update_last_progress = None;
                    self.update_error.clear();
                    self.update_state = UpdateUiState::Available;
                }
                UpdateUiEvent::Progress { downloaded, total } => {
                    if let Some((previous, at)) = self.update_last_progress {
                        let elapsed_ms = at.elapsed().as_millis() as i64;
                        if elapsed_ms >= 100 && downloaded >= previous {
                            self.update_speed = (downloaded - previous) as i64 * 1000 / elapsed_ms;
                        }
                    }
                    self.update_last_progress = Some((downloaded, Instant::now()));
                    self.update_downloaded = downloaded;
                    if total > 0 {
                        self.update_total = total;
                    }
                    self.update_state = UpdateUiState::Downloading;
                }
                UpdateUiEvent::Verifying => {
                    self.update_state = UpdateUiState::Verifying;
                }
                UpdateUiEvent::ReadyToInstall {
                    version,
                    asset_name,
                } => {
                    self.update_latest_version = version;
                    self.update_asset_name = asset_name;
                    self.update_state = UpdateUiState::Ready;
                }
                UpdateUiEvent::DownloadCancelled => {
                    self.update_speed = 0;
                    self.update_last_progress = None;
                    self.update_downloaded = 0;
                    self.update_state = UpdateUiState::Available;
                }
                UpdateUiEvent::RestartRequired => {
                    self.update_state = UpdateUiState::Installing;
                    cx.quit();
                }
                UpdateUiEvent::Failed { message } => {
                    self.update_error = message;
                    self.update_speed = 0;
                    self.update_state = UpdateUiState::Failed;
                }
            },
            UiEvent::NativeHostResult(result) => match result {
                Ok(message) => self.push_notice(NoticeKind::Success, message),
                Err(message) => self.push_notice(NoticeKind::Error, message),
            },
            UiEvent::TrayPopupToggle => {
                self.toggle_tray_popup(cx);
            }
            UiEvent::ShowWindow => {
                // Restores the window when it is minimized (hidden in the
                // tray), then brings it to the foreground.
                window.activate_window();
            }
            UiEvent::QuitApp => {
                // Allow the window to close and remove the tray icon, so
                // quitting from the tray really ends the app.
                self.quitting.store(true, Ordering::SeqCst);
                crate::services::tray::shutdown_tray();
                cx.quit();
            }
        }
    }

    fn tray_summary(&self) -> (String, String) {
        let active = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .count();
        let total_speed: i64 = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .map(|d| d.speed)
            .sum();
        let queued = self.queue.pending.max(0) as usize;
        let paused = self
            .downloads
            .iter()
            .filter(|d| d.status == "paused")
            .count();
        let speed_text = if active > 0 {
            format::format_speed(total_speed)
        } else {
            "Idle".to_string()
        };
        let summary = if active > 0 {
            format!("{active} active · {queued} queued · {paused} paused")
        } else if queued > 0 {
            format!("{queued} queued · {paused} paused")
        } else if paused > 0 {
            format!("{paused} paused")
        } else {
            "No active downloads".to_string()
        };
        (speed_text, summary)
    }

    fn toggle_tray_popup(&mut self, cx: &mut Context<Self>) {
        if let Some((handle, _entity)) = self.tray_popup.take() {
            let _ = handle.update(cx, |_handle, window, _cx| {
                window.remove_window();
            });
            return;
        }
        let palette = Palette::from_theme(cx);
        let (speed_text, summary) = self.tray_summary();
        let cmd_tx = self.cmd_tx.clone();
        let ui_tx = self.ui_tx.clone();
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let popup_size = size(px(300.0), px(232.0));
        let origin = match cx.primary_display() {
            Some(display) => {
                let bounds = display.bounds();
                point(
                    bounds.origin.x + bounds.size.width - px(312.0),
                    bounds.origin.y + bounds.size.height - px(284.0),
                )
            }
            None => point(px(0.0), px(0.0)),
        };
        let mut options = WindowOptions {
            titlebar: None,
            kind: WindowKind::PopUp,
            window_decorations: Some(WindowDecorations::Client),
            focus: true,
            show: true,
            ..Default::default()
        };
        options.window_bounds = Some(WindowBounds::Windowed(Bounds {
            origin,
            size: popup_size,
        }));
        let opened = gpui_kit::open_window(options, cx, move |_window, cx| {
            cx.new(move |_cx| TrayPopup::new(palette, cmd_tx, ui_tx, version, speed_text, summary))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = opened.await {
                let _ = this.update(cx, |this, _cx| {
                    this.tray_popup = Some(handle);
                });
            }
        })
        .detach();
    }

    fn update_tray_stats(&mut self) {
        let Some(item) = &self.tray_stats_item else {
            return;
        };
        let active_count = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .count();
        let total_speed: i64 = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .map(|d| d.speed)
            .sum();
        let queued = self.queue.pending.max(0) as usize;
        let text = if active_count > 0 {
            format!(
                "{active_count} active · {} · {queued} queued",
                format::format_speed(total_speed)
            )
        } else if queued > 0 {
            format!("{queued} queued")
        } else {
            "Idle — no active downloads".to_string()
        };
        if text != self.tray_stats_last {
            self.tray_stats_last = text.clone();
            item.set_text(text);
        }
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = match self.settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        self.theme_dark = dark;
        let key = format!("{}:{}", self.settings.theme, dark);
        if self.applied_theme.as_deref() == Some(key.as_str()) {
            return;
        }
        self.applied_theme = Some(key);
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        gpui_kit::component::theme::Theme::change(mode, None, cx);
        gpui_kit::component::theme::Theme::update(cx, |theme| {
            theme.radius = px(6.0);
            theme.radius_lg = px(8.0);
            theme.shadow = true;
            theme.mono_font_family = "Space Mono".into();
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
                c.button_danger = hex_color(0xd96a57);
                c.button_danger_hover = hex_color(0xe07d6b);
                c.button_danger_active = hex_color(0xc45845);
                c.button_danger_foreground = hex_color(0xf5ece8);
                c.accent = hex_color(0x31465c);
                c.accent_foreground = hex_color(0xece5d8);
                c.secondary = hex_color(0x3a363a);
                c.success = hex_color(0x8fae7c);
                c.warning = hex_color(0xd9a441);
                c.danger = hex_color(0xd96a57);
                c.danger_foreground = hex_color(0xf5ece8);
                c.info = hex_color(0x8aa5b8);
                c.chart_1 = hex_color(0x6ea8d8);
                c.chart_2 = hex_color(0x8fae7c);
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
                c.button_secondary = hex_color(0xdcd1b4);
                c.button_secondary_hover = hex_color(0xd2c5a4);
                c.button_secondary_active = hex_color(0xc9bb96);
                c.button_secondary_foreground = hex_color(0x2e2a23);
                c.button_danger = hex_color(0xb3402e);
                c.button_danger_hover = hex_color(0xc04a38);
                c.button_danger_active = hex_color(0x9c3727);
                c.button_danger_foreground = hex_color(0xf5efe0);
                c.accent = hex_color(0xc3d3e2);
                c.accent_foreground = hex_color(0x2e2a23);
                c.secondary = hex_color(0xdcd1b4);
                c.success = hex_color(0x4e7a3a);
                c.warning = hex_color(0xa96e14);
                c.danger = hex_color(0xb3402e);
                c.danger_foreground = hex_color(0xf5efe0);
                c.info = hex_color(0x4a6b84);
                c.chart_1 = hex_color(0x2f6db3);
                c.chart_2 = hex_color(0x4e7a3a);
            }
        });
    }

    fn run_completion_action(&mut self, snapshot: &download_engine::DownloadSnapshot) {
        if self.last_completion_action_id.as_deref() == Some(snapshot.id.as_str()) {
            return;
        }
        self.last_completion_action_id = Some(snapshot.id.clone());
        match self.settings.completion_action.as_str() {
            "open_folder" => self.send(Command::Reveal(snapshot.id.clone())),
            "open_file" => {
                let _ = crate::services::system::open_download_file(std::path::Path::new(
                    &snapshot.destination,
                ));
            }
            "shutdown" => shutdown_pc(),
            _ => {}
        }
    }

    fn apply_engine_event(&mut self, event: &EngineEvent) {
        let snapshot = &event.snapshot;
        if let Some(item) = self.downloads.iter_mut().find(|d| d.id == snapshot.id) {
            item.status = snapshot.status.as_str().to_string();
            item.total_bytes = snapshot.total_bytes.map(|v| v as i64);
            item.downloaded_bytes = snapshot.downloaded_bytes as i64;
            item.speed = snapshot.speed as i64;
            item.eta_secs = snapshot.eta_secs.map(|v| v as i64);
            item.error = snapshot.error.clone();
            item.supports_ranges = snapshot.supports_ranges;
            item.connections = snapshot.connections as i64;
            item.active_connections = snapshot.active_connections as i64;
            item.segments = snapshot
                .segments
                .iter()
                .map(|s| crate::models::SegmentDto {
                    index: s.index as i64,
                    start: s.start as i64,
                    end: s.end as i64,
                    downloaded: s.downloaded as i64,
                })
                .collect();
            item.queued = snapshot.status.as_str() == "queued";
            if snapshot.status.as_str() == "completed" {
                item.completed_at = item
                    .completed_at
                    .clone()
                    .or_else(|| Some(crate::services::session::now_iso()));
            }
        } else if matches!(event.phase, EnginePhase::Started | EnginePhase::Finished) {
            self.send(Command::Load);
        }

        if matches!(event.phase, EnginePhase::Finished) {
            match snapshot.status.as_str() {
                "completed" => {
                    self.run_completion_action(snapshot);
                    self.push_notice(
                        NoticeKind::Success,
                        format!("Completed {}", snapshot.file_name),
                    );
                }
                "failed" => self.push_notice(
                    NoticeKind::Error,
                    format!(
                        "{} failed{}",
                        snapshot.file_name,
                        snapshot
                            .error
                            .as_deref()
                            .map(|err| format!(": {err}"))
                            .unwrap_or_default()
                    ),
                ),
                _ => {}
            }
            self.send(Command::Load);
        }
    }

    fn merge_download(&mut self, dto: DownloadDto) {
        if let Some(existing) = self.downloads.iter_mut().find(|d| d.id == dto.id) {
            *existing = dto;
        } else {
            self.downloads.insert(0, dto);
        }
    }

    fn prune_selection(&mut self) {
        let ids: HashSet<&str> = self.downloads.iter().map(|d| d.id.as_str()).collect();
        self.selection.retain(|id| ids.contains(id.as_str()));
        if let Some(focused) = &self.focused_id
            && !ids.contains(focused.as_str())
        {
            self.focused_id = None;
            self.show_details = false;
        }
        if self.focused_id.is_none() {
            self.focused_id = self.selection.first().cloned();
        }
    }

    // ---------------------------------------------------------------- queries

    /// Indices into `self.downloads` after filter/search/sort. Indices
    /// (not cloned DTOs) keep per-frame rendering allocation-free.
    fn visible_indices(&self) -> Vec<usize> {
        let needle = self.search_query.trim().to_lowercase();
        let mut indices: Vec<usize> = self
            .downloads
            .iter()
            .enumerate()
            .filter(|(_, item)| self.filter.matches(item))
            .filter(|(_, item)| {
                self.category_filter
                    .map(|id| item.category_id == Some(id))
                    .unwrap_or(true)
            })
            .filter(|(_, item)| format::matches_search(item, &needle))
            .map(|(index, _)| index)
            .collect();

        let direction = if self.sort_ascending { 1 } else { -1 };
        let key = self.sort_key;
        let downloads = &self.downloads;
        indices.sort_by(|&a, &b| {
            let (x, y) = (&downloads[a], &downloads[b]);
            let ord = match key {
                SortKey::Name => x.file_name.to_lowercase().cmp(&y.file_name.to_lowercase()),
                SortKey::Size => (x.total_bytes.unwrap_or(-1)).cmp(&y.total_bytes.unwrap_or(-1)),
                SortKey::Status => status_rank(&x.status).cmp(&status_rank(&y.status)),
                SortKey::Progress => format::progress_of(x.downloaded_bytes, x.total_bytes)
                    .partial_cmp(&format::progress_of(y.downloaded_bytes, y.total_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Speed => x.speed.cmp(&y.speed),
                SortKey::DateAdded => x.created_at.cmp(&y.created_at),
            };
            let ord = ord.then_with(|| x.id.cmp(&y.id));
            if direction < 0 { ord.reverse() } else { ord }
        });
        indices
    }

    fn counts(&self) -> (usize, usize, usize, usize, usize, usize) {
        let mut downloading = 0;
        let mut queued = 0;
        let mut paused = 0;
        let mut completed = 0;
        let mut failed = 0;
        for item in &self.downloads {
            if format::is_active(&item.status) {
                downloading += 1;
            } else if item.status == "queued" || item.queued {
                queued += 1;
            } else if matches!(item.status.as_str(), "paused" | "canceled") {
                paused += 1;
            } else if item.status == "completed" {
                completed += 1;
            } else if item.status == "failed" {
                failed += 1;
            }
        }
        (
            self.downloads.len(),
            downloading,
            queued,
            paused,
            completed,
            failed,
        )
    }

    fn category_count(&self, id: i64) -> usize {
        self.downloads
            .iter()
            .filter(|item| item.category_id == Some(id))
            .count()
    }

    fn category_color(&self, palette: &Palette, category_id: Option<i64>) -> Hsla {
        let colors = [
            palette.primary,
            palette.success,
            palette.warning,
            palette.danger,
            palette.info,
            palette.chart_1,
            palette.chart_2,
            palette.faint,
        ];
        let slot = category_id
            .map(|id| (id.max(0) as usize) % colors.len())
            .unwrap_or(colors.len() - 1);
        colors[slot]
    }

    fn focused_download(&self) -> Option<&DownloadDto> {
        let id = self.focused_id.as_ref()?;
        self.downloads.iter().find(|d| &d.id == id)
    }

    fn effective_selection(&self) -> Vec<String> {
        if !self.selection.is_empty() {
            self.selection.clone()
        } else if let Some(id) = &self.focused_id {
            vec![id.clone()]
        } else {
            Vec::new()
        }
    }

    fn selection_can_pause(&self) -> bool {
        let ids = self.effective_selection();
        self.downloads
            .iter()
            .any(|d| ids.contains(&d.id) && format::is_active(&d.status))
    }

    fn selection_can_resume(&self) -> bool {
        let ids = self.effective_selection();
        self.downloads
            .iter()
            .any(|d| ids.contains(&d.id) && format::can_resume(&d.status))
    }

    fn selection_can_cancel(&self) -> bool {
        let ids = self.effective_selection();
        self.downloads.iter().any(|d| {
            ids.contains(&d.id)
                && (format::is_active(&d.status) || d.status == "queued" || d.queued)
        })
    }

    // ---------------------------------------------------------------- actions

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_add = true;
        self.add_error = None;
        self.add_start_now = true;
        let dir = self.settings.download_directory.clone();
        set_input(&self.add_dir.clone(), &dir, window, cx);
        let conns = self.settings.max_connections.to_string();
        set_input(&self.add_connections.clone(), &conns, window, cx);
        let url = self.add_url.clone();
        url.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_theme = self.settings.theme.clone();
        self.settings_auto_start = self.settings.start_queued_automatically;
        self.settings_error = None;
        self.sync_settings_inputs(window, cx);
        self.show_settings = true;
        cx.notify();
    }

    fn sync_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.settings.clone();
        set_input(&self.set_dir.clone(), &s.download_directory, window, cx);
        set_input(
            &self.set_max_concurrent.clone(),
            &s.max_concurrent.to_string(),
            window,
            cx,
        );
        set_input(
            &self.set_max_connections.clone(),
            &s.max_connections.to_string(),
            window,
            cx,
        );
        set_input(
            &self.set_max_total.clone(),
            &s.max_total_connections.to_string(),
            window,
            cx,
        );
        set_input(
            &self.set_speed.clone(),
            &s.global_speed_limit
                .map(|v| v.to_string())
                .unwrap_or_default(),
            window,
            cx,
        );
        set_input(&self.set_proxy.clone(), &s.proxy, window, cx);
        set_input(
            &self.set_pause_time.clone(),
            &s.schedule_pause_time,
            window,
            cx,
        );
        set_input(
            &self.set_resume_time.clone(),
            &s.schedule_resume_time,
            window,
            cx,
        );
        self.settings_theme = s.theme.clone();
        self.settings_auto_start = s.start_queued_automatically;
        self.settings_notifications = s.notifications_enabled;
        self.settings_auto_check = s.auto_check_updates;
        self.settings_completion_action = s.completion_action.clone();
        self.settings_clipboard = s.clipboard_capture;
        self.settings_auto_extract = s.auto_extract;
        self.settings_scan = s.scan_after_download;
    }

    fn close_top(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.is_some() {
            self.context_menu = None;
        } else if self.show_confirm_delete {
            self.show_confirm_delete = false;
        } else if self.show_history {
            self.show_history = false;
        } else if self.show_settings {
            self.show_settings = false;
        } else if self.show_add {
            self.show_add = false;
        } else if self.show_details {
            self.show_details = false;
        } else {
            return;
        }
        cx.notify();
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_focus_pending = true;
        let input = self.search_input.clone();
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn pause_selection(&mut self, cx: &mut Context<Self>) {
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Pause(ids));
            cx.notify();
        }
    }

    fn resume_selection(&mut self, cx: &mut Context<Self>) {
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Start(ids));
            cx.notify();
        }
    }

    fn cancel_selection(&mut self, cx: &mut Context<Self>) {
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Cancel(ids));
            cx.notify();
        }
    }

    fn request_remove(&mut self, cx: &mut Context<Self>) {
        if !self.effective_selection().is_empty() {
            self.show_confirm_delete = true;
            cx.notify();
        }
    }

    fn confirm_remove(&mut self, cx: &mut Context<Self>) {
        let ids = self.effective_selection();
        self.show_confirm_delete = false;
        if !ids.is_empty() {
            self.send(Command::Remove {
                ids,
                delete_files: self.delete_files,
            });
            self.delete_files = false;
            cx.notify();
        }
    }

    fn submit_add(&mut self, cx: &mut Context<Self>) {
        let url = input_value(&self.add_url, cx).trim().to_string();
        if url.is_empty() {
            self.add_error = Some("Enter a URL to download".to_string());
            cx.notify();
            return;
        }
        if is_video_site(&url)
            && let Some(probe) = self.video_probe.clone()
        {
            self.send(Command::DownloadVideo {
                url: url.clone(),
                format: self.video_format.clone(),
                title: probe.title.clone(),
            });
            self.adding = false;
            self.show_add = false;
            self.push_notice(
                NoticeKind::Success,
                format!("Video download started: {}", probe.title),
            );
            cx.notify();
            return;
        }
        let speed_limit = input_value(&self.add_speed, cx)
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|kb| kb * 1024);
        let name = input_value(&self.add_name, cx);
        let dir = input_value(&self.add_dir, cx);
        let schedule = input_value(&self.add_schedule, cx);
        let mirrors_raw = input_value(&self.add_mirrors, cx);
        let mirrors: Vec<String> = mirrors_raw
            .split(',')
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .collect();
        let connections: Option<u32> = input_value(&self.add_connections, cx).trim().parse().ok();
        self.adding = true;
        self.add_error = None;
        self.send(Command::Add(AddRequest {
            url,
            file_name: (!name.trim().is_empty()).then_some(name.trim().to_string()),
            directory: (!dir.trim().is_empty()).then_some(dir.trim().to_string()),
            category_id: None,
            connections,
            scheduled_at: (!schedule.trim().is_empty()).then_some(schedule.trim().to_string()),
            start_immediately: Some(self.add_start_now),
            mirrors: (!mirrors.is_empty()).then_some(mirrors),
            headers: None,
            speed_limit,
        }));
        cx.notify();
    }

    fn submit_probe(&mut self, cx: &mut Context<Self>) {
        let url = input_value(&self.add_url, cx);
        if url.trim().is_empty() {
            self.add_error = Some("Enter a URL first".to_string());
            cx.notify();
            return;
        }
        self.probing = true;
        self.add_error = None;
        if is_video_site(&url) {
            self.video_probe = None;
            self.send(Command::ProbeVideo(url));
        } else {
            self.send(Command::Probe(url));
        }
        cx.notify();
    }

    fn submit_settings(&mut self, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.download_directory = input_value(&self.set_dir, cx).trim().to_string();
        if let Ok(value) = input_value(&self.set_max_concurrent, cx).trim().parse() {
            next.max_concurrent = value;
        }
        if let Ok(value) = input_value(&self.set_max_connections, cx).trim().parse() {
            next.max_connections = value;
        }
        if let Ok(value) = input_value(&self.set_max_total, cx).trim().parse() {
            next.max_total_connections = value;
        }
        let speed = input_value(&self.set_speed, cx);
        next.global_speed_limit = speed.trim().parse::<u64>().ok().filter(|v| *v > 0);
        next.theme = self.settings_theme.clone();
        next.start_queued_automatically = self.settings_auto_start;
        next.notifications_enabled = self.settings_notifications;
        next.auto_check_updates = self.settings_auto_check;
        next.completion_action = self.settings_completion_action.clone();
        next.clipboard_capture = self.settings_clipboard;
        next.auto_extract = self.settings_auto_extract;
        next.scan_after_download = self.settings_scan;
        let proxy = input_value(&self.set_proxy, cx).trim().to_string();
        if !proxy.is_empty()
            && !proxy.starts_with("http://")
            && !proxy.starts_with("https://")
            && !proxy.starts_with("socks5://")
            && !proxy.starts_with("socks5h://")
        {
            self.settings_error = Some(
                "Proxy must start with http://, https://, socks5:// or socks5h://".to_string(),
            );
            cx.notify();
            return;
        }
        next.proxy = proxy;
        for (input, target) in [
            (&self.set_pause_time, &mut next.schedule_pause_time),
            (&self.set_resume_time, &mut next.schedule_resume_time),
        ] {
            let raw = input_value(input, cx).trim().to_string();
            if raw.is_empty() {
                *target = String::new();
            } else if let Some(normalized) = crate::models::valid_hhmm(&raw) {
                *target = normalized;
            } else {
                self.settings_error = Some("Schedule times must be HH:MM (e.g. 23:00)".to_string());
                cx.notify();
                return;
            }
        }
        if next.download_directory.is_empty() {
            self.settings_error = Some("Choose a download folder".to_string());
            cx.notify();
            return;
        }
        self.saving_settings = true;
        self.settings_error = None;
        self.send(Command::SaveSettings(next));
        cx.notify();
    }

    fn row_clicked(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<Self>) {
        let secondary = if cfg!(target_os = "macos") {
            modifiers.platform
        } else {
            modifiers.control
        };
        if modifiers.shift {
            let visible = self.visible_indices();
            let ids: Vec<String> = visible
                .iter()
                .map(|index| self.downloads[*index].id.clone())
                .collect();
            if let (Some(clicked), Some(anchor)) = (
                ids.iter().position(|x| x == id),
                self.focused_id
                    .as_ref()
                    .and_then(|anchor| ids.iter().position(|x| x == anchor)),
            ) {
                let (lo, hi) = if clicked < anchor {
                    (clicked, anchor)
                } else {
                    (anchor, clicked)
                };
                self.selection = ids[lo..=hi].to_vec();
            } else {
                self.selection = vec![id.to_string()];
            }
        } else if secondary {
            if let Some(pos) = self.selection.iter().position(|x| x == id) {
                self.selection.remove(pos);
            } else {
                self.selection.push(id.to_string());
            }
        } else {
            self.selection = vec![id.to_string()];
        }
        self.focused_id = Some(id.to_string());
        self.show_details = true;
        cx.notify();
    }
}

fn status_rank(status: &str) -> i32 {
    match status {
        "downloading" => 0,
        "connecting" => 1,
        "queued" => 2,
        "paused" => 3,
        "failed" => 4,
        "canceled" => 5,
        "completed" => 6,
        _ => 7,
    }
}

fn file_icon(name: &str) -> AssetIcon {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" => AssetIcon::FileImage,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" | "mpg" | "mpeg" | "ts" => {
            AssetIcon::Film
        }
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => AssetIcon::FileMusic,
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" => AssetIcon::FileArchive,
        "doc" | "docx" | "pdf" | "txt" | "rtf" | "odt" | "xls" | "xlsx" | "csv" | "ppt"
        | "pptx" | "epub" => AssetIcon::FileText,
        "exe" | "msi" | "msix" | "appx" | "iso" | "apk" | "dmg" | "pkg" | "deb" | "rpm" => {
            AssetIcon::FileCog
        }
        "html" | "htm" | "json" | "xml" | "css" | "js" | "rs" | "py" => AssetIcon::FileCode,
        _ => AssetIcon::File,
    }
}

fn icon_element(icon: AssetIcon, color: Hsla, size: Pixels) -> AnyElement {
    gpui_kit::component::Icon::new(icon)
        .text_color(color)
        .w(size)
        .h(size)
        .into_any_element()
}

fn text_element(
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

/// Space Mono for technical/numeric values (tabular by construction).
fn mono_element(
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

fn field_row(palette: &Palette, label: &str, value: &str) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .w_full()
        .gap_3()
        .py(px(5.0))
        .child(
            div()
                .w(px(108.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(palette.faint)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family("Space Mono")
                .text_sm()
                .text_color(palette.text)
                .child(value.to_string()),
        )
        .into_any_element()
}

/// Best-effort: open the extensions page of an installed Chromium browser
/// (or Firefox's add-ons page) so the bundled extension can be loaded
/// unpacked right away. Windows only; a no-op elsewhere.
fn open_extensions_page() {
    #[cfg(windows)]
    {
        use std::path::PathBuf;
        let mut candidates: Vec<(PathBuf, &str)> = Vec::new();
        let mut push = |base: PathBuf, parts: &[&str], url: &'static str| {
            let mut path = base;
            for part in parts {
                path.push(part);
            }
            candidates.push((path, url));
        };
        // Chrome first (every install location), then Edge, Brave, Firefox —
        // opening the wrong browser makes the extension look missing.
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            push(
                PathBuf::from(&pf),
                &["Google", "Chrome", "Application", "chrome.exe"],
                "chrome://extensions",
            );
        }
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            push(
                PathBuf::from(&pf86),
                &["Google", "Chrome", "Application", "chrome.exe"],
                "chrome://extensions",
            );
        }
        if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
            push(
                PathBuf::from(&lad),
                &["Google", "Chrome", "Application", "chrome.exe"],
                "chrome://extensions",
            );
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            push(
                PathBuf::from(&pf),
                &["Microsoft", "Edge", "Application", "msedge.exe"],
                "edge://extensions",
            );
            push(
                PathBuf::from(&pf),
                &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                "brave://extensions",
            );
            push(
                PathBuf::from(&pf),
                &["Mozilla Firefox", "firefox.exe"],
                "about:addons",
            );
        }
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            push(
                PathBuf::from(&pf86),
                &["Microsoft", "Edge", "Application", "msedge.exe"],
                "edge://extensions",
            );
            push(
                PathBuf::from(&pf86),
                &["Mozilla Firefox", "firefox.exe"],
                "about:addons",
            );
        }
        if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
            push(
                PathBuf::from(&lad),
                &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                "brave://extensions",
            );
        }
        for (exe, url) in candidates {
            if exe.exists() {
                let _ = std::process::Command::new(&exe).arg(url).spawn();
                return;
            }
        }
    }
    #[cfg(not(windows))]
    {}
}

/// Custom tray popup: a small frameless window styled with the app palette
/// (the native tray menu remains as the right-click fallback).
struct TrayPopup {
    palette: Palette,
    cmd_tx: Sender<Command>,
    ui_tx: Sender<UiEvent>,
    version: String,
    speed_text: String,
    summary: String,
}

impl TrayPopup {
    fn new(
        palette: Palette,
        cmd_tx: Sender<Command>,
        ui_tx: Sender<UiEvent>,
        version: String,
        speed_text: String,
        summary: String,
    ) -> Self {
        Self {
            palette,
            cmd_tx,
            ui_tx,
            version,
            speed_text,
            summary,
        }
    }
}

impl Render for TrayPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.palette;
        let pause_tx = self.cmd_tx.clone();
        let resume_tx = self.cmd_tx.clone();
        let show_tx = self.ui_tx.clone();
        let quit_tx = self.ui_tx.clone();
        div()
            .id("tray-popup")
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(34.0))
                            .rounded(px(8.0))
                            .flex_shrink_0()
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_element(AssetIcon::Download, p.primary, px(18.0))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(text_element("PDM", p.text, px(14.0), FontWeight::SEMIBOLD))
                            .child(mono_element(
                                self.version.clone(),
                                p.faint,
                                px(11.0),
                                FontWeight::NORMAL,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(mono_element(
                        self.speed_text.clone(),
                        p.text,
                        px(20.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(text_element(
                        self.summary.clone(),
                        p.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Button::new("tray-pause-all")
                                .rounded(px(6.0))
                                .secondary()
                                .small()
                                .label("Pause all")
                                .on_click(cx.listener(move |_, _, window, _cx| {
                                    let _ = pause_tx.send(Command::PauseAll);
                                    window.remove_window();
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            Button::new("tray-resume-all")
                                .rounded(px(6.0))
                                .secondary()
                                .small()
                                .label("Resume all")
                                .on_click(cx.listener(move |_, _, window, _cx| {
                                    let _ = resume_tx.send(Command::ResumeAll);
                                    window.remove_window();
                                })),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Button::new("tray-show")
                                .rounded(px(6.0))
                                .primary()
                                .small()
                                .label("Show PDM")
                                .on_click(cx.listener(move |_, _, window, _cx| {
                                    let _ = show_tx.send(UiEvent::ShowWindow);
                                    window.remove_window();
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            Button::new("tray-quit")
                                .rounded(px(6.0))
                                .ghost()
                                .small()
                                .label("Quit PDM")
                                .on_click(cx.listener(move |_, _, window, _cx| {
                                    let _ = quit_tx.send(UiEvent::QuitApp);
                                    window.remove_window();
                                })),
                        ),
                    ),
            )
            .child(text_element(
                "Downloads keep running in the tray.",
                p.faint,
                px(11.0),
                FontWeight::NORMAL,
            ))
    }
}

impl Render for PdmApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.logged_first_render {
            self.logged_first_render = true;
            tracing::info!("first frame rendered");
        }
        self.drain_events(window, cx);
        if self.search_focus_pending {
            self.search_focus_pending = false;
            let input = self.search_input.clone();
            input.update(cx, |state, cx| state.focus(window, cx));
        }
        if let Some(url) = self.pending_clipboard_url.take() {
            self.open_add(window, cx);
            set_input(&self.add_url.clone(), &url, window, cx);
            self.push_notice(NoticeKind::Info, "Link copied — review the download");
        }
        let palette = Palette::from_theme(cx);
        let visible = self.visible_indices();
        let (all, downloading, queued, paused, completed, failed) = self.counts();

        let root = div()
            .id("pdm-root")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle.clone())
            .on_action(cx.listener(|this: &mut Self, _: &AddDownload, window, cx| {
                this.open_add(window, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &PauseSelected, _, cx| {
                this.pause_selection(cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &ResumeSelected, _, cx| {
                this.resume_selection(cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &CancelSelected, _, cx| {
                this.cancel_selection(cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &RemoveSelected, _, cx| {
                this.request_remove(cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx);
            }))
            .on_action(
                cx.listener(|this: &mut Self, _: &OpenSettings, window, cx| {
                    this.open_settings(window, cx);
                }),
            )
            .on_action(cx.listener(|this: &mut Self, _: &CloseTopDialog, _, cx| {
                this.close_top(cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &RefreshDownloads, _, cx| {
                this.send(Command::Load);
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &SelectAllVisible, _, cx| {
                let visible = this.visible_indices();
                this.selection = visible
                    .iter()
                    .map(|index| this.downloads[*index].id.clone())
                    .collect();
                if let Some(&first) = visible.first() {
                    this.focused_id = Some(this.downloads[first].id.clone());
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &ToggleDetails, _, cx| {
                this.show_details = !this.show_details;
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &ToggleSidebar, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(palette.background)
            .text_color(palette.text);

        let root = root
            .child(self.render_titlebar(&palette, window, cx))
            .child(self.render_toolbar(&palette, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.show_sidebar, |this| {
                        this.child(self.render_sidebar(
                            &palette,
                            all,
                            downloading,
                            queued,
                            paused,
                            completed,
                            failed,
                            cx,
                        ))
                    })
                    .child(
                        div()
                            .id("list-scroll-x")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_scroll()
                            .lock_scroll_axis()
                            .track_scroll(&self.list_scroll_x)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w(px(820.0))
                                    .h_full()
                                    .min_h_0()
                                    .child(self.render_list_header(&palette, visible.len(), cx))
                                    .child(self.render_list(&palette, &visible, cx)),
                            ),
                    )
                    .when(self.show_details, |this| {
                        this.child(self.render_details(&palette, cx))
                    }),
            )
            .child(self.render_status_bar(&palette));

        root.when(self.show_add, |this| {
            this.child(self.render_add_dialog(&palette, cx))
        })
        .when(self.show_settings, |this| {
            this.child(self.render_settings_dialog(&palette, cx))
        })
        .when(self.show_history, |this| {
            this.child(self.render_history_dialog(&palette, cx))
        })
        .when(self.show_confirm_delete, |this| {
            this.child(self.render_confirm_delete(&palette, cx))
        })
        .when(!self.notices.is_empty(), |this| {
            this.child(self.render_notices(&palette, cx))
        })
        .when(self.context_menu.is_some(), |this| {
            this.child(self.render_context_menu(&palette, window, cx))
        })
    }
}

impl PdmApp {
    fn render_titlebar(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let maximized = window.is_maximized();

        let drag_zone = |id: &'static str, this: Div| {
            this.id(id)
                .on_mouse_down(MouseButton::Left, |_, window, _cx| {
                    window.start_window_move();
                })
                .on_double_click(|_, window, _cx| {
                    window.zoom_window();
                })
        };

        let window_control =
            |id: &'static str, icon: AssetIcon, is_close: bool, cx: &mut Context<Self>| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(44.0))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(palette.text)
                    .hover(|s| {
                        if is_close {
                            s.bg(palette.danger).text_color(palette.danger_fg)
                        } else {
                            s.bg(palette.hover)
                        }
                    })
                    .active(|s| {
                        if is_close {
                            s.bg(palette.danger)
                        } else {
                            s.bg(palette.selected)
                        }
                    })
                    .child(icon_element(icon, palette.text, px(15.0)))
                    // On Windows the platform hit-test must classify these
                    // as caption buttons; unmarked areas become drag regions
                    // and swallow the click (the maximize button then looks
                    // stuck once maximized). The OS handles the action there,
                    // so no click handler is registered on Windows.
                    .when(cfg!(target_os = "windows"), |this| {
                        this.window_control_area(match id {
                            "win-min" => WindowControlArea::Min,
                            "win-max" => WindowControlArea::Max,
                            _ => WindowControlArea::Close,
                        })
                    })
                    .when(!cfg!(target_os = "windows"), |this| {
                        this.on_click(cx.listener(move |this, _, window, _cx| match id {
                            "win-min" => window.minimize_window(),
                            "win-max" => window.zoom_window(),
                            "win-close" => {
                                if this.close_to_tray {
                                    window.minimize_window();
                                } else {
                                    window.remove_window();
                                }
                            }
                            _ => window.remove_window(),
                        }))
                    })
            };

        div()
            .id("titlebar")
            .flex()
            .flex_row()
            .items_center()
            .h(px(44.0))
            .flex_shrink_0()
            .when(cfg!(target_os = "macos"), |this| this.pl(px(84.0)))
            .border_b_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .child(drag_zone(
                "titlebar-drag-start",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h_full()
                    .px_3()
                    .flex_shrink_0()
                    .child(
                        img("icons/icon.png")
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(5.0))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text)
                            .child("PDM"),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(palette.faint)
                            .child("Public Download Manager"),
                    ),
            ))
            .child(drag_zone("titlebar-drag-fill", div().flex_1().h_full()))
            .when(!cfg!(target_os = "macos"), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_row()
                        .h_full()
                        .flex_shrink_0()
                        .ml_2()
                        .child(window_control("win-min", AssetIcon::Minus, false, cx))
                        .child(window_control(
                            "win-max",
                            if maximized {
                                AssetIcon::Copy
                            } else {
                                AssetIcon::Square
                            },
                            false,
                            cx,
                        ))
                        .child(window_control("win-close", AssetIcon::X, true, cx)),
                )
            })
            .into_any_element()
    }

    fn render_toolbar(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let has_selection = !self.effective_selection().is_empty();
        let search = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .w(px(320.0))
            .max_w(px(420.0))
            .child(icon_element(AssetIcon::Search, palette.faint, px(15.0)))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search_input.clone())
                        .appearance(false)
                        .bordered(true)
                        .cleanable(true)
                        .h(px(28.0)),
                ),
            );

        let action = |id: &'static str,
                      icon: AssetIcon,
                      label: &'static str,
                      disabled: bool,
                      danger: bool,
                      _this: &Self,
                      cx: &mut Context<Self>| {
            let mut button = Button::new(id)
                .rounded(px(6.0))
                .ghost()
                .small()
                .icon(icon)
                .label(label)
                .disabled(disabled);
            if danger {
                button = button.danger();
            }
            button.on_click(cx.listener(move |this: &mut Self, _, _, cx| match id {
                "act-pause" => this.pause_selection(cx),
                "act-resume" => this.resume_selection(cx),
                "act-cancel" => this.cancel_selection(cx),
                "act-remove" => this.request_remove(cx),
                _ => {}
            }))
        };

        div()
            .id("toolbar")
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(48.0))
            .flex_shrink_0()
            .px_3()
            .border_b_1()
            .border_color(palette.border)
            .bg(palette.background)
            .child(search)
            .child(
                div().px_1().child(
                    Button::new("tb-add")
                        .rounded(px(6.0))
                        .primary()
                        .small()
                        .icon(AssetIcon::Plus)
                        .label("Add download")
                        .tooltip("Add download (Ctrl+N)")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_add(window, cx);
                        })),
                ),
            )
            .child(
                Button::new("act-refresh")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .icon(AssetIcon::RefreshCw)
                    .tooltip("Refresh (F5)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(Command::Load);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("act-details")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .selected(self.show_details)
                    .icon(AssetIcon::Info)
                    .tooltip("Toggle details (Ctrl+I)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_details = !this.show_details;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(action(
                "act-pause",
                AssetIcon::Pause,
                "Pause",
                !self.selection_can_pause(),
                false,
                self,
                cx,
            ))
            .child(action(
                "act-resume",
                AssetIcon::Play,
                "Resume",
                !self.selection_can_resume(),
                false,
                self,
                cx,
            ))
            .child(action(
                "act-cancel",
                AssetIcon::Square,
                "Cancel",
                !self.selection_can_cancel(),
                false,
                self,
                cx,
            ))
            .child(div().w(px(1.0)).h(px(20.0)).bg(palette.border))
            .child(action(
                "act-remove",
                AssetIcon::Trash,
                "Remove",
                !has_selection,
                true,
                self,
                cx,
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_item(
        &self,
        palette: &Palette,
        id: impl Into<SharedString>,
        icon: AssetIcon,
        label: &str,
        count: Option<usize>,
        active: bool,
        filter: Option<Filter>,
        category_id: Option<Option<i64>>,
        color_override: Option<Hsla>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = color_override.unwrap_or(if active {
            palette.accent_fg
        } else {
            palette.faint
        });
        let mut item = div()
            .id(SharedString::from(format!("nav-{}", id.into())))
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .when(active, |this| this.bg(palette.accent))
            .when(!active, |this| this.hover(|s| s.bg(palette.hover)))
            .when(active, |this| {
                this.child(
                    div()
                        .w(px(3.0))
                        .h(px(16.0))
                        .rounded_full()
                        .bg(palette.primary)
                        .flex_shrink_0(),
                )
            })
            .child(icon_element(icon, color, px(16.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .when(active, |this| this.font_weight(FontWeight::MEDIUM))
                    .text_color(if active {
                        palette.accent_fg
                    } else {
                        palette.text
                    })
                    .child(label.to_string()),
            );
        if let Some(count) = count.filter(|value| *value > 0) {
            item = item.child(
                div()
                    .flex_shrink_0()
                    .min_w(px(20.0))
                    .h(px(18.0))
                    .px_1()
                    .rounded_full()
                    .bg(if active {
                        palette.primary_fg.opacity(0.18)
                    } else {
                        palette.muted
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Space Mono")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        palette.accent_fg
                    } else {
                        palette.faint
                    })
                    .child(count.to_string()),
            );
        }
        item.on_click(cx.listener(move |this: &mut Self, _, _, cx| {
            if let Some(filter) = filter {
                this.filter = filter;
                this.category_filter = None;
                this.selection.clear();
            }
            if let Some(category) = category_id {
                this.category_filter = category;
                this.selection.clear();
            }
            cx.notify();
        }))
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_sidebar(
        &self,
        palette: &Palette,
        all: usize,
        downloading: usize,
        queued: usize,
        paused: usize,
        completed: usize,
        failed: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut col = div()
            .id("sidebar")
            .flex()
            .flex_col()
            .w(px(212.0))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .p_2()
            .gap_1()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .pt_1()
                    .pb_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.faint)
                            .child("LIBRARY"),
                    )
                    .child(
                        Button::new("collapse-sidebar")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::PanelLeftClose)
                            .tooltip("Collapse sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_sidebar = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.nav_item(
                palette,
                "all",
                AssetIcon::Inbox,
                "All Downloads",
                Some(all),
                self.filter == Filter::All && self.category_filter.is_none(),
                Some(Filter::All),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "downloading",
                AssetIcon::Download,
                "Downloading",
                Some(downloading),
                self.filter == Filter::Downloading && self.category_filter.is_none(),
                Some(Filter::Downloading),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "queued",
                AssetIcon::ListChecks,
                "Queues",
                Some(queued),
                self.filter == Filter::Queued && self.category_filter.is_none(),
                Some(Filter::Queued),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "paused",
                AssetIcon::CirclePause,
                "Paused",
                Some(paused),
                self.filter == Filter::Paused && self.category_filter.is_none(),
                Some(Filter::Paused),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "completed",
                AssetIcon::CircleCheck,
                "Completed",
                Some(completed),
                self.filter == Filter::Completed && self.category_filter.is_none(),
                Some(Filter::Completed),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "failed",
                AssetIcon::CircleAlert,
                "Failed",
                Some(failed),
                self.filter == Filter::Failed && self.category_filter.is_none(),
                Some(Filter::Failed),
                Some(None),
                None,
                cx,
            ))
            .child(div().h(px(10.0)))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.faint)
                    .px_2()
                    .pb_1()
                    .child("CATEGORIES"),
            )
            .child(self.nav_item(
                palette,
                "cat-all",
                AssetIcon::Tag,
                "All categories",
                None,
                self.category_filter.is_none(),
                None,
                Some(None),
                None,
                cx,
            ));

        for category in &self.categories {
            let count = self.category_count(category.id);
            let color = self.category_color(palette, Some(category.id));
            col = col.child(self.nav_item(
                palette,
                format!("cat-{}", category.id),
                AssetIcon::Tag,
                &category.name,
                Some(count),
                self.category_filter == Some(category.id),
                None,
                Some(Some(category.id)),
                Some(color),
                cx,
            ));
        }

        col.child(div().flex_1())
            .child(
                div()
                    .id("nav-history")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover))
                    .child(icon_element(AssetIcon::Clock, palette.faint, px(16.0)))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(palette.text)
                            .child("History"),
                    )
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.show_history = true;
                        this.send(Command::LoadHistory);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("nav-settings")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover))
                    .child(icon_element(AssetIcon::Settings, palette.faint, px(16.0)))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(palette.text)
                            .child("Settings"),
                    )
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.open_settings(window, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_list_header(
        &self,
        palette: &Palette,
        visible_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self
            .category_filter
            .and_then(|id| {
                self.categories
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| self.filter.label().to_string());
        let mut row = div()
            .id("list-header")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .border_b_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .child(
                        Button::new("toggle-sidebar")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(if self.show_sidebar {
                                AssetIcon::PanelLeftClose
                            } else {
                                AssetIcon::PanelLeftOpen
                            })
                            .tooltip("Toggle sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_sidebar = !this.show_sidebar;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.text)
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(palette.faint).child(format!(
                                "{} of {} download{}",
                                visible_count,
                                self.downloads.len(),
                                if self.downloads.len() == 1 { "" } else { "s" }
                            ))),
                    )
                    .child(div().flex_1()),
            );

        let keys = [
            SortKey::Name,
            SortKey::Size,
            SortKey::Status,
            SortKey::Progress,
            SortKey::Speed,
            SortKey::DateAdded,
        ];
        let mut sort_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_3()
            .pb_2()
            .child(div().text_xs().text_color(palette.faint).child("Sort:"));
        for key in keys {
            let active = self.sort_key == key;
            let label = if active {
                format!(
                    "{} {}",
                    key.label(),
                    if self.sort_ascending { "↑" } else { "↓" }
                )
            } else {
                key.label().to_string()
            };
            sort_row = sort_row.child(
                Button::new(SharedString::from(format!("sort-{}", key.label())))
                    .rounded(px(6.0))
                    .xsmall()
                    .compact()
                    .when(active, |b| b.secondary())
                    .when(!active, |b| b.ghost())
                    .label(label)
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        if this.sort_key == key {
                            this.sort_ascending = !this.sort_ascending;
                        } else {
                            this.sort_key = key;
                            this.sort_ascending = key == SortKey::Name;
                        }
                        cx.notify();
                    })),
            );
        }
        row = row.child(sort_row);

        // Column captions
        row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(palette.border)
                .bg(palette.surface)
                .child(div().w(px(20.0)).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w(px(150.0))
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Name"),
                )
                .child(
                    div()
                        .w(px(118.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Status"),
                )
                .child(
                    div()
                        .w(px(172.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Progress"),
                )
                .child(
                    div()
                        .w(px(92.0))
                        .flex_shrink_0()
                        .text_right()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Speed"),
                )
                .child(
                    div()
                        .w(px(96.0))
                        .flex_shrink_0()
                        .text_right()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Size"),
                )
                .when(!self.show_details, |this| {
                    this.child(
                        div()
                            .w(px(148.0))
                            .flex_shrink_0()
                            .text_right()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.faint)
                            .child("Added"),
                    )
                }),
        )
        .into_any_element()
    }

    fn render_list(
        &self,
        palette: &Palette,
        visible: &[usize],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.loading && !self.loaded_once {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(icon_element(
                    AssetIcon::LoaderCircle,
                    palette.faint,
                    px(28.0),
                ))
                .child(text_element(
                    "Loading downloads…",
                    palette.faint,
                    px(13.0),
                    FontWeight::NORMAL,
                ))
                .into_any_element();
        }
        if visible.is_empty() {
            let (title, body) = if self.downloads.is_empty() {
                (
                    "No downloads yet",
                    "Add a URL to start your first download.",
                )
            } else if !self.search_query.trim().is_empty() {
                ("No matches", "Nothing matches the current search.")
            } else {
                ("Nothing here", "No downloads match this view.")
            };
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .p_6()
                .child(
                    div()
                        .size(px(56.0))
                        .rounded_lg()
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_element(AssetIcon::Download, palette.primary, px(26.0))),
                )
                .child(text_element(
                    title,
                    palette.text,
                    px(15.0),
                    FontWeight::SEMIBOLD,
                ))
                .child(text_element(
                    body,
                    palette.faint,
                    px(13.0),
                    FontWeight::NORMAL,
                ))
                .when(self.downloads.is_empty(), |this| {
                    this.child(
                        Button::new("empty-add")
                            .rounded(px(6.0))
                            .primary()
                            .small()
                            .icon(AssetIcon::Plus)
                            .label("Add download")
                            .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                                this.open_add(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .mt_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(palette.border)
                            .child(mono_element(
                                "Ctrl+N",
                                palette.faint,
                                px(11.0),
                                FontWeight::NORMAL,
                            )),
                    )
                })
                .into_any_element();
        }

        let mut list = div()
            .id("download-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        for &index in visible {
            list = list.child(self.render_row(palette, &self.downloads[index], cx));
        }
        list.into_any_element()
    }

    fn render_row(
        &self,
        palette: &Palette,
        item: &DownloadDto,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_selected = self.selection.contains(&item.id);
        let is_focused = self.focused_id.as_deref() == Some(item.id.as_str());
        let fraction = format::progress_of(item.downloaded_bytes, item.total_bytes);
        let status_color = palette.status_color(&item.status);
        let category_color = self.category_color(palette, item.category_id);
        let id = item.id.clone();
        let checkbox_id = id.clone();
        let menu_id = id.clone();

        let checkbox = div()
            .id(SharedString::from(format!("check-{}", item.id)))
            .size(px(18.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(if is_selected {
                palette.primary
            } else {
                palette.border
            })
            .bg(if is_selected {
                palette.primary
            } else {
                palette.background
            })
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .when(is_selected, |this| {
                this.child(icon_element(AssetIcon::Check, palette.primary_fg, px(12.0)))
            })
            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                cx.stop_propagation();
                if let Some(pos) = this.selection.iter().position(|x| x == &checkbox_id) {
                    this.selection.remove(pos);
                } else {
                    this.selection.push(checkbox_id.clone());
                }
                this.focused_id = Some(checkbox_id.clone());
                cx.notify();
            }));

        let mut row_actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_shrink_0();
        if format::is_active(&item.status) {
            let pause_id = item.id.clone();
            row_actions = row_actions.child(
                Button::new(SharedString::from(format!("row-pause-{}", item.id)))
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::Pause)
                    .tooltip("Pause")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.focused_id = Some(pause_id.clone());
                        this.selection = vec![pause_id.clone()];
                        this.pause_selection(cx);
                    })),
            );
        } else if format::can_resume(&item.status) {
            let resume_id = item.id.clone();
            row_actions = row_actions.child(
                Button::new(SharedString::from(format!("row-resume-{}", item.id)))
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::Play)
                    .tooltip("Resume")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.focused_id = Some(resume_id.clone());
                        this.selection = vec![resume_id.clone()];
                        this.resume_selection(cx);
                    })),
            );
        }
        if item.status == "completed" {
            let open_id = item.id.clone();
            row_actions = row_actions.child(
                Button::new(SharedString::from(format!("row-open-{}", item.id)))
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::FolderOpen)
                    .tooltip("Show in folder")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.send(Command::Reveal(open_id.clone()));
                    })),
            );
        }

        div()
            .id(SharedString::from(format!("row-{}", item.id)))
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .min_h(px(62.0))
            .border_b_1()
            .border_color(palette.border)
            .when(is_focused, |this| this.bg(palette.selected))
            .when(!is_focused, |this| this.hover(|s| s.bg(palette.hover)))
            .cursor_pointer()
            .on_click(
                cx.listener(move |this: &mut Self, event: &ClickEvent, window, cx| {
                    window.focus(&this.focus_handle.clone(), cx);
                    this.row_clicked(&id, event.modifiers(), cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(
                    move |this: &mut Self, event: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.focused_id = Some(menu_id.clone());
                        this.selection = vec![menu_id.clone()];
                        this.context_menu = Some((menu_id.clone(), event.position));
                        cx.notify();
                    },
                ),
            )
            .child(checkbox)
            .child(
                div()
                    .size(px(36.0))
                    .rounded_md()
                    .flex_shrink_0()
                    .bg(palette.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_element(
                        file_icon(&item.file_name),
                        category_color,
                        px(20.0),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.0))
                    .flex()
                    .flex_col()
                    .gap_0()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child(item.file_name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(if item.status == "failed" {
                                palette.danger
                            } else {
                                palette.faint
                            })
                            .child(if item.status == "failed" {
                                item.error
                                    .clone()
                                    .unwrap_or_else(|| "Download failed".to_string())
                            } else if item.queued || item.status == "queued" {
                                item.scheduled_at
                                    .as_ref()
                                    .map(|at| format!("Scheduled for {}", format::format_date(at)))
                                    .unwrap_or_else(|| "Waiting in queue".to_string())
                            } else {
                                format::short_path(&item.destination, 64)
                            }),
                    ),
            )
            .child(
                div()
                    .w(px(118.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(status_color),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(palette.text)
                            .child(format::status_label(&item.status)),
                    ),
            )
            .child(
                div()
                    .w(px(172.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(progress_bar(palette, fraction, status_color, px(6.0)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(mono_element(
                                format::progress_label(
                                    &item.status,
                                    item.downloaded_bytes,
                                    item.total_bytes,
                                ),
                                palette.faint,
                                px(11.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(mono_element(
                                format!(
                                    "{} / {}",
                                    format::format_bytes(Some(item.downloaded_bytes)),
                                    format::format_bytes(item.total_bytes)
                                ),
                                palette.faint,
                                px(11.0),
                                FontWeight::NORMAL,
                            )),
                    ),
            )
            .child(
                div()
                    .w(px(92.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_0()
                    .child(mono_element(
                        format::format_speed(item.speed),
                        palette.text,
                        px(13.0),
                        if format::is_active(&item.status) {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        },
                    ))
                    .child(mono_element(
                        match item.eta_secs {
                            Some(eta) if format::is_active(&item.status) => {
                                format!("{} left", format::format_eta(Some(eta)))
                            }
                            _ => "—".to_string(),
                        },
                        palette.faint,
                        px(11.0),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_right()
                    .truncate()
                    .font_family("Space Mono")
                    .text_sm()
                    .text_color(palette.text)
                    .child(format::format_bytes(item.total_bytes)),
            )
            .when(!self.show_details, |this| {
                this.child(
                    div()
                        .w(px(148.0))
                        .flex_shrink_0()
                        .text_right()
                        .truncate()
                        .text_sm()
                        .text_color(palette.faint)
                        .child(format::format_date(&item.created_at)),
                )
            })
            .child(row_actions)
            .into_any_element()
    }

    fn render_status_bar(&self, palette: &Palette) -> AnyElement {
        let active = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .count();
        let total_speed: i64 = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .map(|d| d.speed)
            .sum();
        let limit = self
            .queue
            .global_speed_limit
            .map(format::format_speed)
            .unwrap_or_else(|| "unlimited".to_string());
        let selected = self.effective_selection().len();
        let left = format!(
            "{} active · {} · queue {} pending / {} running (max {}) · limit {}",
            active,
            format::format_speed(total_speed),
            self.queue.pending,
            self.queue.active,
            self.queue.max_concurrent,
            limit
        );
        let right = if selected > 0 {
            format!("{selected} selected")
        } else {
            "Ready".to_string()
        };
        div()
            .id("status-bar")
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .h(px(30.0))
            .flex_shrink_0()
            .px_3()
            .border_t_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .child(
                div()
                    .size(px(8.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(if active > 0 {
                        palette.success
                    } else {
                        palette.faint
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.faint)
                    .child(left),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.faint)
                    .child(right),
            )
            .into_any_element()
    }

    /// Stacked label/value block for long text (paths, URLs): the value gets
    /// the full panel width instead of the narrow column beside a label, and
    /// a copy button puts the full text on the clipboard. `single_line`
    /// ellipsizes instead of wrapping (used for URLs, which can be huge
    /// signed links).
    fn detail_text_block(
        &self,
        palette: &Palette,
        label: &str,
        value: &str,
        single_line: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy_value = value.to_string();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.faint)
                            .child(label.to_string()),
                    )
                    .child(
                        div().flex_shrink_0().child(
                            Button::new(SharedString::from(format!(
                                "copy-{}",
                                label.to_ascii_lowercase()
                            )))
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::Copy)
                            .tooltip("Copy")
                            .on_click(cx.listener(
                                move |this: &mut Self, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_value.clone(),
                                    ));
                                    this.push_notice(NoticeKind::Success, "Copied to clipboard");
                                },
                            )),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.text)
                    .when(single_line, |d| d.truncate())
                    .child(value.to_string()),
            )
            .into_any_element()
    }

    fn render_details(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.focused_download().cloned() else {
            return div().w(px(0.0)).into_any_element();
        };
        let status_color = palette.status_color(&item.status);
        let fraction = format::progress_of(item.downloaded_bytes, item.total_bytes);
        let category_color = self.category_color(palette, item.category_id);
        let detail_id = item.id.clone();

        let mut panel = div()
            .id("details-panel")
            .flex()
            .flex_col()
            .w(px(320.0))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .border_l_1()
            .border_color(palette.border)
            .bg(palette.background)
            .overflow_y_scroll()
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .size(px(40.0))
                            .rounded_md()
                            .flex_shrink_0()
                            .bg(palette.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_element(
                                file_icon(&item.file_name),
                                category_color,
                                px(20.0),
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.text)
                                    .child(item.file_name.clone()),
                            )
                            .child(
                                div().text_xs().text_color(palette.faint).child(
                                    item.category
                                        .clone()
                                        .unwrap_or_else(|| "Uncategorized".to_string()),
                                ),
                            ),
                    )
                    .child(
                        Button::new("details-close")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::X)
                            .tooltip("Close details")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_details = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(8.0)).rounded_full().bg(status_color))
                    .child(text_element(
                        format::status_label(&item.status),
                        palette.text,
                        px(13.0),
                        FontWeight::MEDIUM,
                    )),
            )
            .child(progress_bar(palette, fraction, status_color, px(8.0)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(text_element(
                        format!(
                            "{} of {} downloaded",
                            format::format_bytes(Some(item.downloaded_bytes)),
                            format::format_bytes(item.total_bytes)
                        ),
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(text_element(
                        format::progress_label(
                            &item.status,
                            item.downloaded_bytes,
                            item.total_bytes,
                        ),
                        palette.text,
                        px(12.0),
                        FontWeight::SEMIBOLD,
                    )),
            );

        if self.speed_history.len() > 1
            && self.speed_history_id.as_deref() == Some(item.id.as_str())
        {
            let max = self.speed_history.iter().copied().max().unwrap_or(1).max(1) as f64;
            panel = panel.child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap_0()
                    .h(px(28.0))
                    .children(self.speed_history.iter().map(|value| {
                        let frac = *value as f64 / max;
                        div()
                            .w(px(3.0))
                            .h(px((2.0 + frac * 24.0) as f32))
                            .bg(palette.primary.opacity(0.35 + 0.65 * frac as f32))
                    })),
            );
        }

        if item.status == "failed"
            && let Some(error) = &item.error
        {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(palette.danger)
                    .bg(palette.danger.opacity(0.08))
                    .child(text_element(
                        "Error",
                        palette.danger,
                        px(12.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(text_element(
                        error.clone(),
                        palette.text,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            );
        }

        panel = panel
            .child(field_row(
                palette,
                "Size",
                &format::format_bytes(item.total_bytes),
            ))
            .child(field_row(
                palette,
                "Downloaded",
                &format::format_bytes(Some(item.downloaded_bytes)),
            ))
            .child(field_row(
                palette,
                "Speed",
                &format::format_speed(item.speed),
            ))
            .child(field_row(
                palette,
                "Average speed",
                &format::average_speed(
                    item.downloaded_bytes,
                    item.started_at.as_deref(),
                    item.completed_at.as_deref(),
                ),
            ))
            .child(field_row(
                palette,
                "ETA",
                &format::format_eta(item.eta_secs),
            ))
            .child(field_row(
                palette,
                "Connections",
                &format!("{} active of {}", item.active_connections, item.connections),
            ))
            .child(field_row(
                palette,
                "Ranges",
                if item.supports_ranges {
                    "Supported"
                } else {
                    "Single stream"
                },
            ))
            .child(field_row(
                palette,
                "Added",
                &format::format_date(&item.created_at),
            ));

        if let Some(started) = &item.started_at {
            panel = panel.child(field_row(palette, "Started", &format::format_date(started)));
        }
        if let Some(completed) = &item.completed_at {
            panel = panel.child(field_row(
                palette,
                "Completed",
                &format::format_date(completed),
            ));
        }
        if let Some(scheduled) = &item.scheduled_at {
            panel = panel.child(field_row(
                palette,
                "Scheduled",
                &format::format_date(scheduled),
            ));
        }

        panel = panel
            .child(self.detail_text_block(palette, "Destination", &item.destination, false, cx))
            .child(self.detail_text_block(
                palette,
                "URL",
                item.final_url.as_deref().unwrap_or(&item.url),
                true,
                cx,
            ));

        if !item.segments.is_empty() {
            panel = panel.child(
                div()
                    .pt_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.faint)
                    .child("SEGMENTS"),
            );
            for segment in &item.segments {
                let seg_total = (segment.end - segment.start + 1).max(1);
                let seg_fraction = (segment.downloaded as f64 / seg_total as f64).clamp(0.0, 1.0);
                panel = panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(text_element(
                                    format!("Part {}", segment.index + 1),
                                    palette.faint,
                                    px(11.0),
                                    FontWeight::NORMAL,
                                ))
                                .child(text_element(
                                    format!(
                                        "{} / {}",
                                        format::format_bytes(Some(segment.downloaded)),
                                        format::format_bytes(Some(seg_total))
                                    ),
                                    palette.faint,
                                    px(11.0),
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(progress_bar(
                            palette,
                            seg_fraction,
                            palette.primary,
                            px(5.0),
                        )),
                );
            }
        }

        let open_file_id = detail_id.clone();
        let reveal_id = detail_id.clone();
        let pause_id = detail_id.clone();
        let resume_id = detail_id.clone();
        let cancel_id = detail_id.clone();
        let remove_id = detail_id.clone();
        let mut actions = div().flex().flex_row().flex_wrap().gap_2().pt_2();
        actions = actions.child(
            Button::new("detail-open-folder")
                .rounded(px(6.0))
                .secondary()
                .small()
                .icon(AssetIcon::FolderOpen)
                .label("Open folder")
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    cx.stop_propagation();
                    this.send(Command::Reveal(reveal_id.clone()));
                })),
        );
        actions = actions.child(
            Button::new("detail-open-file")
                .rounded(px(6.0))
                .secondary()
                .small()
                .icon(AssetIcon::ExternalLink)
                .label("Open file")
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    cx.stop_propagation();
                    this.send(Command::OpenFile(open_file_id.clone()));
                })),
        );
        if format::is_active(&item.status) {
            actions = actions.child(
                Button::new("detail-pause")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::Pause)
                    .label("Pause")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.send(Command::Pause(vec![pause_id.clone()]));
                    })),
            );
        }
        if format::can_resume(&item.status) {
            actions = actions.child(
                Button::new("detail-resume")
                    .rounded(px(6.0))
                    .primary()
                    .small()
                    .icon(AssetIcon::Play)
                    .label("Resume")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.send(Command::Start(vec![resume_id.clone()]));
                    })),
            );
        }
        if format::is_active(&item.status) || item.status == "queued" {
            actions = actions.child(
                Button::new("detail-cancel")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::Square)
                    .label("Cancel")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.send(Command::Cancel(vec![cancel_id.clone()]));
                    })),
            );
        }
        actions = actions.child(
            Button::new("detail-remove")
                .rounded(px(6.0))
                .danger()
                .small()
                .icon(AssetIcon::Trash)
                .label("Remove")
                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                    cx.stop_propagation();
                    this.selection = vec![remove_id.clone()];
                    this.request_remove(cx);
                })),
        );
        panel.child(actions).into_any_element()
    }

    fn dialog_shell(
        &self,
        palette: &Palette,
        title: &str,
        subtitle: &str,
        width: Pixels,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("dialog-overlay")
            .absolute()
            .inset_0()
            .bg(overlay_color())
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                this.close_top(cx);
            }))
            .child(
                div()
                    .id("dialog-card")
                    .flex()
                    .flex_col()
                    .w(width)
                    .max_w_full()
                    .max_h_full()
                    .rounded_lg()
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.background)
                    .shadow_lg()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_2()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(palette.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(palette.text)
                                            .child(title.to_string()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(palette.faint)
                                            .child(subtitle.to_string()),
                                    ),
                            )
                            .child(
                                Button::new("dialog-close")
                                    .rounded(px(6.0))
                                    .ghost()
                                    .xsmall()
                                    .compact()
                                    .icon(AssetIcon::X)
                                    .tooltip("Close (Esc)")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.close_top(cx);
                                    })),
                            ),
                    )
                    .child(content)
                    .with_animation(
                        "dialog-card-enter",
                        Animation::new(Duration::from_millis(160))
                            .with_easing(|t| 1.0 - (1.0 - t).powi(3)),
                        |this, delta| this.opacity(delta).relative().top(px((1.0 - delta) * -8.0)),
                    ),
            )
            .into_any_element()
    }

    fn section_label(palette: &Palette, label: &str) -> AnyElement {
        div()
            .pt_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.faint)
            .child(label.to_string())
            .into_any_element()
    }

    fn form_field(
        &self,
        palette: &Palette,
        label: &str,
        hint: Option<&str>,
        input: AnyElement,
    ) -> AnyElement {
        let mut col = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child(label.to_string()),
            )
            .child(input);
        if let Some(hint) = hint {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(palette.faint)
                    .child(hint.to_string()),
            );
        }
        col.into_any_element()
    }

    fn render_add_dialog(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let probe_box = self.probe.as_ref().map(|probe| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(palette.border)
                .bg(palette.surface)
                .child(text_element(
                    "Remote file",
                    palette.text,
                    px(12.0),
                    FontWeight::SEMIBOLD,
                ))
                .child(field_row(palette, "File name", &probe.file_name))
                .child(field_row(
                    palette,
                    "Size",
                    &format::format_bytes(probe.total_bytes),
                ))
                .child(field_row(
                    palette,
                    "Ranges",
                    if probe.supports_ranges {
                        "Supported"
                    } else {
                        "Single stream"
                    },
                ))
                .child(field_row(
                    palette,
                    "Type",
                    probe.content_type.as_deref().unwrap_or("—"),
                ))
                .child(field_row(palette, "Final URL", &probe.final_url))
                .into_any_element()
        });

        let video_box = self.video_probe.as_ref().map(|probe| {
            let chip = |cx: &mut Context<Self>,
                        id: &'static str,
                        label: &'static str,
                        selector: &'static str,
                        selected: bool| {
                let selector = selector.to_string();
                Button::new(id)
                    .rounded(px(6.0))
                    .xsmall()
                    .compact()
                    .when(selected, |b| b.secondary())
                    .when(!selected, |b| b.ghost())
                    .label(label)
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.video_format = selector.clone();
                        cx.notify();
                    }))
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(palette.border)
                .bg(palette.surface)
                .child(text_element(
                    "Video",
                    palette.text,
                    px(12.0),
                    FontWeight::SEMIBOLD,
                ))
                .child(text_element(
                    probe.title.clone(),
                    palette.text,
                    px(13.0),
                    FontWeight::MEDIUM,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_1()
                        .child(chip(
                            cx,
                            "fmt-best",
                            "Best",
                            "bv*+ba/best",
                            self.video_format == "bv*+ba/best",
                        ))
                        .child(chip(
                            cx,
                            "fmt-720",
                            "720p",
                            "bv*[height<=720]+ba/best[height<=720]/best",
                            self.video_format == "bv*[height<=720]+ba/best[height<=720]/best",
                        ))
                        .child(chip(
                            cx,
                            "fmt-360",
                            "360p",
                            "bv*[height<=360]+ba/best[height<=360]/best",
                            self.video_format == "bv*[height<=360]+ba/best[height<=360]/best",
                        ))
                        .child(chip(
                            cx,
                            "fmt-audio",
                            "Audio MP3",
                            "ba/bestaudio/best",
                            self.video_format == "ba/bestaudio/best",
                        )),
                )
                .child(field_row(
                    palette,
                    "Duration",
                    &format::format_eta(probe.duration),
                ))
                .into_any_element()
        });

        let dir_row = div()
            .flex()
            .flex_row()
            .gap_2()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.add_dir.clone()).h(px(32.0))),
            )
            .child(
                Button::new("add-browse")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::FolderOpen)
                    .label("Browse…")
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        let current = input_value(&this.add_dir, cx);
                        this.send(Command::PickDirectory {
                            target: PickTarget::AddDirectory,
                            default: Some(current),
                        });
                    })),
            );

        let mut body = div()
            .id("add-dialog-body")
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .overflow_y_scroll()
            .child(
                self.form_field(
                    palette,
                    "Download URL",
                    Some("HTTP or HTTPS. Press Enter to inspect the remote file."),
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.add_url.clone()).h(px(32.0))),
                        )
                        .child(
                            Button::new("add-probe")
                                .rounded(px(6.0))
                                .secondary()
                                .small()
                                .loading(self.probing)
                                .label("Probe")
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.submit_probe(cx);
                                })),
                        )
                        .into_any_element(),
                ),
            )
            .child(
                self.form_field(
                    palette,
                    "File name (optional)",
                    None,
                    Input::new(&self.add_name.clone())
                        .h(px(32.0))
                        .into_any_element(),
                ),
            )
            .child(self.form_field(palette, "Save to folder", None, dir_row.into_any_element()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div().flex_1().child(
                            self.form_field(
                                palette,
                                "Connections",
                                Some("1 to the per-file maximum"),
                                Input::new(&self.add_connections.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            self.form_field(
                                palette,
                                "Schedule (optional)",
                                Some("e.g. 2026-12-24T18:30:00Z"),
                                Input::new(&self.add_schedule.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ),
                        ),
                    ),
            )
            .child(
                self.form_field(
                    palette,
                    "Speed limit KB/s (optional)",
                    Some("Per-download cap in kilobytes per second. Empty = no per-download limit."),
                    Input::new(&self.add_speed.clone())
                        .h(px(32.0))
                        .into_any_element(),
                ),
            )
            .child(self.form_field(
                palette,
                "Mirror URLs (optional)",
                Some("Other servers hosting the same file, comma-separated. Segments rotate across mirrors."),
                Input::new(&self.add_mirrors.clone())
                    .h(px(32.0))
                    .into_any_element(),
            ))
            .child(
                div()
                    .id("add-start-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.add_start_now = !this.add_start_now;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Start immediately",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                if self.add_start_now {
                                    "The download enters the queue right away."
                                } else {
                                    "The download is added paused."
                                },
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.add_start_now)),
            );

        if let Some(probe_box) = probe_box {
            body = body.child(probe_box);
        }
        if let Some(video_box) = video_box {
            body = body.child(video_box);
        }
        if let Some(error) = &self.add_error.clone() {
            body = body.child(
                div()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(palette.danger)
                    .bg(palette.danger.opacity(0.08))
                    .child(text_element(
                        error.clone(),
                        palette.danger,
                        px(12.0),
                        FontWeight::MEDIUM,
                    )),
            );
        }

        body = body.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .pt_1()
                .child(
                    Button::new("add-cancel")
                        .rounded(px(6.0))
                        .ghost()
                        .small()
                        .label("Cancel")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.show_add = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("add-submit")
                        .rounded(px(6.0))
                        .primary()
                        .small()
                        .loading(self.adding)
                        .icon(AssetIcon::Download)
                        .label("Add download")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.submit_add(cx);
                        })),
                ),
        );

        self.dialog_shell(
            palette,
            "Add download",
            "PDM probes the server, then downloads over multiple connections when ranges are supported.",
            px(560.0),
            body.into_any_element(),
            cx,
        )
    }

    fn render_settings_dialog(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let theme_choice = self.settings_theme.clone();
        // Segmented control with an unmistakable selected state: filled
        // primary + primary foreground vs. plain muted text.
        let theme_segment =
            |label: &'static str, value: &'static str, cx: &mut Context<Self>, this: &Self| {
                let selected = this.settings_theme == value;
                div()
                    .id(SharedString::from(format!("theme-{value}")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(26.0))
                    .px_3()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .when(selected, |el| el.bg(palette.primary))
                    .when(!selected, |el| el.hover(|s| s.bg(palette.hover)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if selected {
                                palette.primary_fg
                            } else {
                                palette.muted
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_theme = value.to_string();
                        cx.notify();
                    }))
            };

        let dir_row = div()
            .flex()
            .flex_row()
            .gap_2()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.set_dir.clone()).h(px(32.0))),
            )
            .child(
                Button::new("set-browse")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::FolderOpen)
                    .label("Browse…")
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        let current = input_value(&this.set_dir, cx);
                        this.send(Command::PickDirectory {
                            target: PickTarget::SettingsDirectory,
                            default: Some(current),
                        });
                    })),
            );

        let info = self.info.clone();
        let mut body = div()
            .id("settings-dialog-body")
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .overflow_y_scroll()
            .child(Self::section_label(palette, "GENERAL"))
            .child(self.form_field(
                palette,
                "Default download folder",
                None,
                dir_row.into_any_element(),
            ))
            .child(
                div()
                    .id("set-auto-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.settings_auto_start = !this.settings_auto_start;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Start queued downloads automatically",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "When a slot frees up, the next queued download starts.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.settings_auto_start)),
            )
            .child(Self::section_label(palette, "DOWNLOADS"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div().flex_1().child(
                            self.form_field(
                                palette,
                                "Max concurrent downloads",
                                Some("Queued downloads running at once (1–16)"),
                                Input::new(&self.set_max_concurrent.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            self.form_field(
                                palette,
                                "Connections per file",
                                Some("Per-download socket ceiling"),
                                Input::new(&self.set_max_connections.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            self.form_field(
                                palette,
                                "Total connection budget",
                                Some("Shared across running downloads"),
                                Input::new(&self.set_max_total.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ),
                        ),
                    ),
            )
            .child(Self::section_label(palette, "NETWORK"))
            .child(
                self.form_field(
                    palette,
                    "Global speed limit (bytes/second)",
                    Some("Leave empty for unlimited, e.g. 1048576 for 1 MB/s."),
                    Input::new(&self.set_speed.clone())
                        .h(px(32.0))
                        .into_any_element(),
                ),
            )
            .child(Self::section_label(palette, "APPEARANCE"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .border_1()
                            .border_color(palette.border)
                            .rounded_md()
                            .p_1()
                            .bg(palette.surface)
                            .child(theme_segment("System", "system", cx, self))
                            .child(theme_segment("Light", "light", cx, self))
                            .child(theme_segment("Dark", "dark", cx, self)),
                    ),
            )
            .child(Self::section_label(palette, "NOTIFICATIONS"))
            .child(
                div()
                    .id("set-notifications-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.settings_notifications = !this.settings_notifications;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Show notifications",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "Toasts for completed and paused downloads. Errors are always shown.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.settings_notifications)),
            )
            .child(Self::section_label(palette, "AUTOMATION"))
            .child(
                div()
                    .id("set-clipboard-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.settings_clipboard = !this.settings_clipboard;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Capture copied links",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "When you copy a download link, the add dialog opens prefilled.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.settings_clipboard)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(text_element(
                        "When a download completes",
                        palette.text,
                        px(13.0),
                        FontWeight::MEDIUM,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("comp-none")
                                    .rounded(px(6.0))
                                    .small()
                                    .when(self.settings_completion_action == "none", |b| {
                                        b.secondary()
                                    })
                                    .when(self.settings_completion_action != "none", |b| b.ghost())
                                    .label("None")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.settings_completion_action = "none".to_string();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("comp-folder")
                                    .rounded(px(6.0))
                                    .small()
                                    .when(self.settings_completion_action == "open_folder", |b| {
                                        b.secondary()
                                    })
                                    .when(self.settings_completion_action != "open_folder", |b| {
                                        b.ghost()
                                    })
                                    .label("Open folder")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.settings_completion_action =
                                            "open_folder".to_string();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("comp-file")
                                    .rounded(px(6.0))
                                    .small()
                                    .when(self.settings_completion_action == "open_file", |b| {
                                        b.secondary()
                                    })
                                    .when(self.settings_completion_action != "open_file", |b| {
                                        b.ghost()
                                    })
                                    .label("Open file")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.settings_completion_action =
                                            "open_file".to_string();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("comp-shutdown")
                                    .rounded(px(6.0))
                                    .small()
                                    .when(self.settings_completion_action == "shutdown", |b| {
                                        b.secondary()
                                    })
                                    .when(self.settings_completion_action != "shutdown", |b| {
                                        b.ghost()
                                    })
                                    .label("Shut down")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.settings_completion_action =
                                            "shutdown".to_string();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("set-extract-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.settings_auto_extract = !this.settings_auto_extract;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Auto-extract archives",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "Unzip downloaded archives after completion.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.settings_auto_extract)),
            )
            .child(
                div()
                    .id("set-scan-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.settings_scan = !this.settings_scan;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Scan with Windows Defender",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "Windows only; flagged downloads are marked failed.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.settings_scan)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(text_element(
                        "Proxy (optional)",
                        palette.text,
                        px(13.0),
                        FontWeight::MEDIUM,
                    ))
                    .child(Input::new(&self.set_proxy.clone()).h(px(32.0)))
                    .child(text_element(
                        "Applies to all downloads. Restart PDM after changing.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div()
                            .w(px(150.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(text_element(
                                "Auto-pause at",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(Input::new(&self.set_pause_time.clone()).h(px(32.0))),
                    )
                    .child(
                        div()
                            .w(px(150.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(text_element(
                                "Auto-resume at",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(Input::new(&self.set_resume_time.clone()).h(px(32.0))),
                    ),
            )
            .child(text_element(
                "Daily schedule in HH:MM format. Leave empty to disable.",
                palette.faint,
                px(12.0),
                FontWeight::NORMAL,
            ))
            .child(Self::section_label(palette, "BROWSER"))
            .child(text_element(
                "Browser extension",
                palette.text,
                px(13.0),
                FontWeight::MEDIUM,
            ))
            .child(text_element(
                "Capture downloads from Chrome, Edge or Firefox straight into PDM. The extension is bundled with PDM: click Install, then load it unpacked in your browser (its folder path is copied and the extensions page opens for you). If PDM ever fails to take a download, your browser keeps it instead. Firefox: about:debugging → Load Temporary Add-on → choose manifest.json in that folder.",
                palette.faint,
                px(12.0),
                FontWeight::NORMAL,
            ))
            .child(
                div().child(
                    Button::new("set-native-host")
                        .rounded(px(6.0))
                        .secondary()
                        .small()
                        .icon(AssetIcon::Puzzle)
                        .label("Install extension + host")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            if let Some(dir) = crate::services::native_host::extension_dir() {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    dir.display().to_string(),
                                ));
                            }
                            open_extensions_page();
                            this.push_notice(
                                NoticeKind::Info,
                                "Extension folder copied — in your browser: Developer mode → Load unpacked",
                            );
                            this.send(Command::InstallNativeHost);
                            cx.notify();
                        })),
                ),
            );

        if let Some(error) = &self.settings_error.clone() {
            body = body.child(
                div()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(palette.danger)
                    .bg(palette.danger.opacity(0.08))
                    .child(text_element(
                        error.clone(),
                        palette.danger,
                        px(12.0),
                        FontWeight::MEDIUM,
                    )),
            );
        }

        if let Some(info) = &info {
            body = body
                .child(
                    div()
                        .pt_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.faint)
                        .child("ABOUT"),
                )
                .child(field_row(palette, "Version", &info.version))
                .child(field_row(palette, "Operating system", &info.os))
                .child(field_row(palette, "Database", &info.database_path))
                .child(field_row(palette, "Logs", &info.log_directory));
        }
        // Updates section (About).
        body = body.child(Self::section_label(palette, "UPDATES"));
        let current_version = self
            .info
            .as_ref()
            .map(|info| info.version.clone())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        body = body.child(field_row(palette, "Current version", &current_version));
        if !self.update_latest_version.is_empty() {
            body = body.child(field_row(
                palette,
                "Latest version",
                &self.update_latest_version.clone(),
            ));
        }
        match self.update_state {
            UpdateUiState::Idle => {
                body = body.child(
                    div().pt_1().child(
                        Button::new("update-check")
                            .rounded(px(6.0))
                            .secondary()
                            .small()
                            .icon(AssetIcon::RefreshCw)
                            .label("Check for updates")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.update_state = UpdateUiState::Checking;
                                this.send(Command::CheckUpdate);
                                cx.notify();
                            })),
                    ),
                );
            }
            UpdateUiState::Checking => {
                body = body.child(
                    div().pt_1().child(
                        Button::new("update-checking")
                            .rounded(px(6.0))
                            .secondary()
                            .small()
                            .loading(true)
                            .label("Checking for updates…"),
                    ),
                );
            }
            UpdateUiState::UpToDate => {
                body = body
                    .child(text_element(
                        format!(
                            "You're using the latest version ({}).",
                            self.update_latest_version
                        ),
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div().pt_1().child(
                            Button::new("update-check-again")
                                .rounded(px(6.0))
                                .ghost()
                                .small()
                                .label("Check again")
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.update_state = UpdateUiState::Checking;
                                    this.send(Command::CheckUpdate);
                                    cx.notify();
                                })),
                        ),
                    );
            }
            UpdateUiState::Available => {
                let fraction = if self.update_size > 0 {
                    self.update_downloaded as f64 / self.update_size as f64
                } else {
                    0.0
                };
                body = body
                    .child(text_element(
                        format!("Version {} is available.", self.update_latest_version),
                        palette.text,
                        px(13.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(mono_element(
                        self.update_asset_name.clone(),
                        palette.faint,
                        px(11.0),
                        FontWeight::NORMAL,
                    ));
                if !self.update_notes.is_empty() {
                    body = body.child(
                        div()
                            .max_h(px(96.0))
                            .overflow_hidden()
                            .text_xs()
                            .text_color(palette.faint)
                            .child(self.update_notes.clone()),
                    );
                }
                if self.update_downloaded > 0 {
                    body = body
                        .child(progress_bar(palette, fraction, palette.primary, px(6.0)))
                        .child(mono_element(
                            format!(
                                "{}% · {} / {} · {}",
                                (fraction * 100.0) as i64,
                                format::format_bytes(Some(
                                    self.update_downloaded.min(i64::MAX as u64) as i64,
                                )),
                                format::format_bytes(Some(
                                    self.update_total.min(i64::MAX as u64) as i64,
                                )),
                                format::format_speed(self.update_speed)
                            ),
                            palette.faint,
                            px(11.0),
                            FontWeight::NORMAL,
                        ));
                }
                body = body.child(
                    div().pt_1().flex().flex_row().gap_2().child(
                        Button::new("update-download")
                            .rounded(px(6.0))
                            .primary()
                            .small()
                            .icon(AssetIcon::Download)
                            .label("Download update")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.update_state = UpdateUiState::Downloading;
                                this.send(Command::DownloadUpdate);
                                cx.notify();
                            })),
                    ),
                );
            }
            UpdateUiState::Downloading => {
                let fraction = if self.update_total > 0 {
                    self.update_downloaded as f64 / self.update_total as f64
                } else {
                    0.0
                };
                body = body
                    .child(progress_bar(palette, fraction, palette.primary, px(6.0)))
                    .child(mono_element(
                        format!(
                            "{}% · {} / {} · {}",
                            (fraction * 100.0) as i64,
                            format::format_bytes(Some(
                                self.update_downloaded.min(i64::MAX as u64) as i64,
                            )),
                            format::format_bytes(Some(
                                self.update_total.min(i64::MAX as u64) as i64,
                            )),
                            format::format_speed(self.update_speed)
                        ),
                        palette.faint,
                        px(11.0),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div().pt_1().child(
                            Button::new("update-cancel")
                                .rounded(px(6.0))
                                .ghost()
                                .small()
                                .label("Cancel download")
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.send(Command::CancelUpdate);
                                    cx.notify();
                                })),
                        ),
                    );
            }
            UpdateUiState::Verifying => {
                body = body.child(text_element(
                    "Verifying download…",
                    palette.faint,
                    px(12.0),
                    FontWeight::NORMAL,
                ));
            }
            UpdateUiState::Ready => {
                body = body
                    .child(text_element(
                        "Update downloaded and verified.",
                        palette.text,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div().pt_1().child(
                            Button::new("update-install")
                                .rounded(px(6.0))
                                .primary()
                                .small()
                                .icon(AssetIcon::RefreshCw)
                                .label("Install and restart")
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.update_state = UpdateUiState::Installing;
                                    this.send(Command::InstallUpdate);
                                    cx.notify();
                                })),
                        ),
                    );
            }
            UpdateUiState::Installing => {
                body = body.child(text_element(
                    "Installing update…",
                    palette.faint,
                    px(12.0),
                    FontWeight::NORMAL,
                ));
            }
            UpdateUiState::Failed => {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(palette.danger)
                        .bg(palette.danger.opacity(0.08))
                        .child(text_element(
                            "Something went wrong",
                            palette.danger,
                            px(12.0),
                            FontWeight::SEMIBOLD,
                        ))
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.text)
                                .child(self.update_error.clone()),
                        )
                        .child(
                            div().child(
                                Button::new("update-retry")
                                    .rounded(px(6.0))
                                    .secondary()
                                    .small()
                                    .icon(AssetIcon::RefreshCw)
                                    .label("Retry")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.update_state = UpdateUiState::Checking;
                                        this.send(Command::CheckUpdate);
                                        cx.notify();
                                    })),
                            ),
                        ),
                );
            }
        }
        body = body.child(
            div()
                .id("set-autoupdate-toggle")
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                    this.settings_auto_check = !this.settings_auto_check;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(text_element(
                            "Check for updates automatically",
                            palette.text,
                            px(13.0),
                            FontWeight::MEDIUM,
                        ))
                        .child(text_element(
                            "Checked shortly after startup, at most once a day. Updates never install without confirmation.",
                            palette.faint,
                            px(12.0),
                            FontWeight::NORMAL,
                        )),
                )
                .child(checkbox_visual(palette, self.settings_auto_check)),
        );
        let _ = theme_choice;

        body = body.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .pt_1()
                .child(
                    Button::new("set-cancel")
                        .rounded(px(6.0))
                        .secondary()
                        .small()
                        .label("Cancel")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.show_settings = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("set-save")
                        .rounded(px(6.0))
                        .primary()
                        .small()
                        .loading(self.saving_settings)
                        .label("Save settings")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.submit_settings(cx);
                        })),
                ),
        );

        self.dialog_shell(
            palette,
            "Settings",
            "Changes apply immediately and are stored in the local database.",
            px(600.0),
            body.into_any_element(),
            cx,
        )
    }

    fn render_history_dialog(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div()
            .id("history-body")
            .flex()
            .flex_col()
            .px_4()
            .py_3()
            .gap_1()
            .overflow_y_scroll()
            .max_h(px(480.0));

        if self.history.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .py_6()
                    .child(icon_element(AssetIcon::Clock, palette.faint, px(30.0)))
                    .child(text_element(
                        "No history yet",
                        palette.faint,
                        px(13.0),
                        FontWeight::NORMAL,
                    )),
            );
        } else {
            for row in self.history.clone() {
                let color = palette.status_color(&row.status);
                body = body.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .py_2()
                        .border_b_1()
                        .border_color(palette.border)
                        .child(
                            div()
                                .size(px(34.0))
                                .rounded_md()
                                .flex_shrink_0()
                                .bg(palette.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_element(file_icon(&row.file_name), color, px(18.0))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.text)
                                        .child(row.file_name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(palette.faint)
                                        .child(format::short_path(&row.destination, 72)),
                                ),
                        )
                        .child(text_element(
                            format::status_label(&row.status),
                            color,
                            px(12.0),
                            FontWeight::MEDIUM,
                        ))
                        .child(text_element(
                            format::format_bytes(row.total_bytes),
                            palette.faint,
                            px(12.0),
                            FontWeight::NORMAL,
                        ))
                        .child(text_element(
                            format::format_date(&row.occurred_at),
                            palette.faint,
                            px(12.0),
                            FontWeight::NORMAL,
                        )),
                );
            }
        }

        body = body.child(
            div().flex().flex_row().justify_end().pt_3().child(
                Button::new("history-close")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .label("Close")
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.show_history = false;
                        cx.notify();
                    })),
            ),
        );

        self.dialog_shell(
            palette,
            "History",
            "Finished downloads recorded by PDM.",
            px(640.0),
            body.into_any_element(),
            cx,
        )
    }

    fn render_confirm_delete(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let count = self.effective_selection().len();
        let body = div()
            .id("confirm-body")
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .child(text_element(
                format!(
                    "Remove {} download{} from PDM?",
                    count,
                    if count == 1 { "" } else { "s" }
                ),
                palette.text,
                px(13.0),
                FontWeight::NORMAL,
            ))
            .child(
                div()
                    .id("confirm-delete-files")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.delete_files = !this.delete_files;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(text_element(
                                "Also delete files from disk",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            ))
                            .child(text_element(
                                "Removes the finished file and any partial data.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(checkbox_visual(palette, self.delete_files)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(
                        Button::new("confirm-cancel")
                            .rounded(px(6.0))
                            .ghost()
                            .small()
                            .label("Cancel")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_confirm_delete = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("confirm-remove")
                            .rounded(px(6.0))
                            .danger()
                            .small()
                            .icon(AssetIcon::Trash)
                            .label("Remove")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.confirm_remove(cx);
                            })),
                    ),
            );

        self.dialog_shell(
            palette,
            "Remove downloads",
            "This cannot be undone.",
            px(440.0),
            body.into_any_element(),
            cx,
        )
    }

    fn render_context_menu(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((id, position)) = self.context_menu.clone() else {
            return div().into_any_element();
        };
        let Some(item) = self.downloads.iter().find(|d| d.id == id).cloned() else {
            return div().into_any_element();
        };

        let viewport = window.viewport_size();
        let left = position.x.min((viewport.width - px(236.0)).max(px(0.0)));
        let top = position.y.min((viewport.height - px(280.0)).max(px(0.0)));

        let ctx_id = item.id.clone();
        let ctx_url = item.url.clone();

        let mut menu = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(228.0))
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(palette.border)
            .bg(palette.background)
            .shadow_lg();

        let item_row = |menu: Div,
                        label: &'static str,
                        icon: AssetIcon,
                        danger: bool,
                        cx: &mut Context<Self>,
                        handler: &'static str| {
            let ctx_id = ctx_id.clone();
            let ctx_url = ctx_url.clone();
            let color = if danger { palette.danger } else { palette.text };
            menu.child(
                div()
                    .id(SharedString::from(format!("ctx-{label}")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(30.0))
                    .px_2()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover))
                    .child(icon_element(
                        icon,
                        if danger {
                            palette.danger
                        } else {
                            palette.faint
                        },
                        px(15.0),
                    ))
                    .child(div().text_sm().text_color(color).child(label))
                    .on_click(cx.listener(move |this: &mut Self, _, _window, cx| {
                        cx.stop_propagation();
                        this.context_menu = None;
                        let id = ctx_id.clone();
                        match handler {
                            "pause" => this.send(Command::Pause(vec![id])),
                            "resume" => this.send(Command::Start(vec![id])),
                            "cancel" => this.send(Command::Cancel(vec![id])),
                            "open-file" => this.send(Command::OpenFile(id)),
                            "open-folder" => this.send(Command::Reveal(id)),
                            "copy-url" => {
                                cx.write_to_clipboard(ClipboardItem::new_string(ctx_url.clone()));
                                this.push_notice(NoticeKind::Success, "URL copied to clipboard");
                            }
                            "details" => {
                                this.focused_id = Some(id);
                                this.show_details = true;
                            }
                            "move-top" => this.send(Command::MoveToTop(vec![id])),
                            "remove" => {
                                this.selection = vec![id];
                                this.request_remove(cx);
                                return;
                            }
                            _ => {}
                        }
                        cx.notify();
                    })),
            )
        };

        if format::is_active(&item.status) {
            menu = item_row(menu, "Pause", AssetIcon::Pause, false, cx, "pause");
        } else if format::can_resume(&item.status) {
            menu = item_row(menu, "Resume", AssetIcon::Play, false, cx, "resume");
        }
        if format::is_active(&item.status) || item.status == "queued" || item.queued {
            menu = item_row(menu, "Cancel", AssetIcon::Square, false, cx, "cancel");
        }
        if item.status == "queued" || item.queued {
            menu = item_row(
                menu,
                "Move to top",
                AssetIcon::ArrowUp,
                false,
                cx,
                "move-top",
            );
        }
        menu = item_row(
            menu,
            "Open file",
            AssetIcon::ExternalLink,
            false,
            cx,
            "open-file",
        );
        menu = item_row(
            menu,
            "Open folder",
            AssetIcon::FolderOpen,
            false,
            cx,
            "open-folder",
        );
        menu = item_row(menu, "Copy URL", AssetIcon::Copy, false, cx, "copy-url");
        menu = item_row(menu, "Details", AssetIcon::Info, false, cx, "details");
        menu = menu.child(div().h(px(1.0)).my_1().bg(palette.border));
        menu = item_row(menu, "Remove", AssetIcon::Trash, true, cx, "remove");

        div()
            .id("context-menu-overlay")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("context-menu-card")
                    .absolute()
                    .left(left)
                    .top(top)
                    .child(menu)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    })),
            )
            .into_any_element()
    }

    fn render_notices(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut stack = div()
            .id("notices")
            .absolute()
            .bottom_4()
            .right_4()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(360.0))
            .max_w_full();

        for (index, notice) in self.notices.clone().iter().enumerate() {
            let (color, icon) = match notice.kind {
                NoticeKind::Success => (palette.success, AssetIcon::CircleCheck),
                NoticeKind::Error => (palette.danger, AssetIcon::CircleAlert),
                NoticeKind::Info => (palette.info, AssetIcon::Info),
            };
            let message = notice.message.clone();
            stack = stack.child(
                div()
                    .id(SharedString::from(format!("notice-{index}")))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.background)
                    .shadow_lg()
                    .child(icon_element(icon, color, px(17.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(palette.text)
                            .child(message),
                    )
                    .child(
                        Button::new(SharedString::from(format!("notice-close-{index}")))
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::X)
                            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                if index < this.notices.len() {
                                    this.notices.remove(index);
                                }
                                cx.notify();
                            })),
                    )
                    .with_animation(
                        SharedString::from(format!("notice-enter-{index}")),
                        Animation::new(Duration::from_millis(180))
                            .with_easing(|t| 1.0 - (1.0 - t).powi(3)),
                        |this, delta| this.opacity(delta).relative().top(px((1.0 - delta) * 10.0)),
                    ),
            );
        }
        stack.into_any_element()
    }
}

fn checkbox_visual(palette: &Palette, checked: bool) -> AnyElement {
    div()
        .size(px(19.0))
        .rounded(px(5.0))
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
        .when(checked, |this| {
            this.child(icon_element(AssetIcon::Check, palette.primary_fg, px(13.0)))
        })
        .into_any_element()
}
