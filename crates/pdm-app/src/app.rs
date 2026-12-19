//! GPUI view for the whole PDM window; service events drain in
//! `render`, coalescing progress into one repaint per tick.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use download_engine::{EngineEvent, EnginePhase};
use gpui::prelude::*;
use gpui::*;
use pdm_ui::{Button, IconName as AssetIcon, Input, InputEvent, InputState, motion};

use crate::format;
use crate::models::{
    AppInfo, AppSettings, CategoryDto, DownloadDto, HistoryDto, ProbeDto, QueueInfo,
};
use crate::services::{AddRequest, Command, NoticeKind, PickTarget, UiEvent, UpdateUiEvent};

mod ui;

use self::ui::palette::{Palette, overlay_color};
use self::ui::widgets::{
    IndeterminateBarView, PulseDotView, domain_of, field_row, file_icon, icon_element, input_value,
    make_input, mono_element, progress_bar, set_input, status_rank, text_element,
};

gpui::actions!(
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
        FocusPrevRow,
        FocusNextRow,
        ToggleFocusedRow,
        GoDashboard,
        GoAllDownloads,
        GoDownloading,
        GoQueued,
        GoPaused,
        GoCompleted,
        GoFailed,
    ]
);

const CONTEXT: &str = "PDM";

pub fn bind_keys(cx: &mut App) {
    // NOTE: `secondary-` keybindings panic at startup; bind explicit
    // ctrl/cmd variants instead.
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
        KeyBinding::new("ctrl-1", GoDashboard, Some(CONTEXT)),
        KeyBinding::new("cmd-1", GoDashboard, Some(CONTEXT)),
        KeyBinding::new("ctrl-2", GoAllDownloads, Some(CONTEXT)),
        KeyBinding::new("cmd-2", GoAllDownloads, Some(CONTEXT)),
        KeyBinding::new("ctrl-3", GoDownloading, Some(CONTEXT)),
        KeyBinding::new("cmd-3", GoDownloading, Some(CONTEXT)),
        KeyBinding::new("ctrl-4", GoQueued, Some(CONTEXT)),
        KeyBinding::new("cmd-4", GoQueued, Some(CONTEXT)),
        KeyBinding::new("ctrl-5", GoPaused, Some(CONTEXT)),
        KeyBinding::new("cmd-5", GoPaused, Some(CONTEXT)),
        KeyBinding::new("ctrl-6", GoCompleted, Some(CONTEXT)),
        KeyBinding::new("cmd-6", GoCompleted, Some(CONTEXT)),
        KeyBinding::new("ctrl-7", GoFailed, Some(CONTEXT)),
        KeyBinding::new("cmd-7", GoFailed, Some(CONTEXT)),
        KeyBinding::new("up", FocusPrevRow, Some(CONTEXT)),
        KeyBinding::new("down", FocusNextRow, Some(CONTEXT)),
        KeyBinding::new("space", ToggleFocusedRow, Some(CONTEXT)),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    Dashboard,
    All,
    Downloading,
    Queued,
    Paused,
    Completed,
    Failed,
}

impl Filter {
    fn label(self, strings: &crate::i18n::Strings) -> &'static str {
        match self {
            Filter::Dashboard => strings.nav_dashboard,
            Filter::All => strings.nav_all,
            Filter::Downloading => strings.nav_downloading,
            Filter::Queued => strings.nav_queued,
            Filter::Paused => strings.nav_paused,
            Filter::Completed => strings.nav_completed,
            Filter::Failed => strings.nav_failed,
        }
    }
    fn matches(self, item: &DownloadDto) -> bool {
        match self {
            Filter::Dashboard | Filter::All => true,
            Filter::Downloading => format::is_active(&item.status),
            Filter::Queued => item.status == "queued" || item.queued,
            Filter::Paused => matches!(item.status.as_str(), "paused" | "canceled"),
            Filter::Completed => item.status == "completed",
            Filter::Failed => item.status == "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortKey {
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
    /// Stable identity for entrance/exit animation keys.
    id: u64,
    kind: NoticeKind,
    message: String,
    at: Instant,
    /// Set when dismissal/expiry begins; the notice renders its exit
    /// animation for one transition duration, then is removed.
    exiting_since: Option<Instant>,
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
    sidebar_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    add_scroll: ScrollHandle,
    batch_scroll: ScrollHandle,
    history_scroll: ScrollHandle,
    details_scroll: ScrollHandle,
    dashboard_scroll: ScrollHandle,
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
    /// Mirrors `settings.reduce_motion` for the current frame.
    reduce_motion: bool,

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
    sidebar_collapsed: bool,
    show_telemetry: bool,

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
    /// Profile picked for the next add; `None` = match by host.
    add_profile: Option<String>,
    probing: bool,
    probe_seq: u64,
    probe: Option<ProbeDto>,
    add_error: Option<String>,
    adding: bool,

    // Batch add dialog
    show_batch: bool,
    batch_entries: Vec<crate::batch::BatchEntry>,
    batch_selected: Vec<usize>,
    batch_dir: Entity<InputState>,
    batch_busy: bool,
    batch_progress: Option<(usize, usize)>,

    // Settings dialog
    show_settings: bool,
    set_dir: Entity<InputState>,
    set_max_concurrent: Entity<InputState>,
    set_max_connections: Entity<InputState>,
    set_max_total: Entity<InputState>,
    set_speed: Entity<InputState>,
    set_proxy: Entity<InputState>,
    set_pause_time: Entity<InputState>,
    set_bandwidth: Entity<InputState>,
    set_resume_time: Entity<InputState>,
    set_clipboard_hosts: Entity<InputState>,
    set_clipboard_ext: Entity<InputState>,
    settings_theme: String,
    settings_reduce_motion: bool,
    settings_scroll_smooth: bool,
    settings_section: String,
    browser_statuses: Vec<crate::services::browsers::BrowserStatus>,
    settings_auto_start: bool,
    settings_notifications: bool,
    settings_auto_check: bool,
    settings_update_channel: String,
    settings_download_overlay: bool,
    settings_overlay_mode: String,
    settings_overlay_corner: String,
    settings_overlay_frost: String,
    overlay_collapsed: bool,
    overlay_detailed: bool,
    overlay_float_dismissed: bool,
    overlay_handle: Option<WindowHandle<ui::overlay::OverlayPopup>>,
    settings_completion_action: String,
    settings_clipboard: bool,
    settings_auto_extract: bool,
    settings_scan: bool,
    settings_minimize_to_tray: bool,
    settings_start_minimized: bool,
    settings_tray_notifications: bool,
    settings_tray_progress: bool,
    settings_start_with_windows: bool,
    // Profiles settings draft (saved only on Save)
    profile_draft: Vec<crate::profiles::Profile>,
    profile_error: Option<String>,
    profile_name: Entity<InputState>,
    profile_hosts: Entity<InputState>,
    profile_connections: Entity<InputState>,
    profile_speed: Entity<InputState>,
    profile_dir: Entity<InputState>,
    profile_category: Entity<InputState>,
    // Reliability settings
    settings_auto_retry: bool,
    set_retry_attempts: Entity<InputState>,
    set_stall_secs: Entity<InputState>,
    // Rules settings draft (saved only on Save)
    rule_draft: Vec<crate::rules::Rule>,
    rule_error: Option<String>,
    rule_field: crate::rules::RuleField,
    rule_pattern: Entity<InputState>,
    rule_folder: Entity<InputState>,
    rule_rename: Entity<InputState>,
    rule_category: Entity<InputState>,
    start_hidden_pending: bool,
    exit_sent: bool,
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
    prev_maximized: bool,
    checksums: HashMap<String, String>,
    checksum_pending: Option<String>,
    context_menu: Option<(String, Point<Pixels>)>,
    deferred_events: Vec<UiEvent>,
    last_clipboard: String,
    pending_clipboard_url: Option<String>,
    /// Comparison keys of links already offered from the clipboard. Bounded
    /// and in-memory only: it exists to avoid repeated suggestions.
    suggested_urls: HashSet<String>,
    last_completion_action_id: Option<String>,
    speed_history: VecDeque<u64>,
    speed_history_id: Option<String>,
    speed_tick: u64,
    /// Entity-isolated looping animations. Each animated view can request its
    /// own next frame without forcing the whole app view to re-render.
    pulse_views: RefCell<HashMap<String, Entity<PulseDotView>>>,
    bar_views: RefCell<HashMap<String, Entity<IndeterminateBarView>>>,
    /// Central animation state (smooth scroll, download smoothing, updater).
    anims: ui::animation::AppAnimations,
    next_notice_id: u64,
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
    // Streams (HLS/DASH) and known video pages use the yt-dlp pipeline.
    crate::media::classify(url).uses_media_pipeline()
}

impl PdmApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        cmd_tx: Sender<Command>,
        events_rx: Receiver<UiEvent>,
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
        let set_bandwidth = make_input(window, cx, "22:00-06:00=2048", "");
        let set_resume_time = make_input(window, cx, "23:00", "");
        let batch_dir = make_input(window, cx, "Folder for these downloads", "");
        let set_clipboard_hosts = make_input(
            window,
            cx,
            "example.com, cdn.example.org (empty = any host)",
            "",
        );
        let set_clipboard_ext = make_input(window, cx, "zip, mkv, iso (empty = any)", "");
        let profile_name = make_input(window, cx, "Profile name", "");
        let profile_hosts = make_input(window, cx, "Hosts (empty = every host)", "");
        let profile_connections = make_input(window, cx, "Connections", "");
        let profile_speed = make_input(window, cx, "Limit in KB/s (empty = none)", "");
        let profile_dir = make_input(window, cx, "Folder (optional)", "");
        let profile_category = make_input(window, cx, "Category (optional)", "");
        let set_retry_attempts = make_input(window, cx, "3", "");
        let set_stall_secs = make_input(window, cx, "45", "");
        let rule_pattern = make_input(window, cx, "Pattern (example.com, zip, /release/)", "");
        let rule_folder = make_input(window, cx, "Folder or subfolder (optional)", "");
        let rule_rename = make_input(window, cx, "Name template, e.g. {name}-{date}", "");
        let rule_category = make_input(window, cx, "Category name (optional)", "");

        let mut app = Self {
            cmd_tx,
            events_rx,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            list_scroll_x: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            add_scroll: ScrollHandle::new(),
            batch_scroll: ScrollHandle::new(),
            history_scroll: ScrollHandle::new(),
            details_scroll: ScrollHandle::new(),
            dashboard_scroll: ScrollHandle::new(),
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
            reduce_motion: false,
            filter: Filter::Dashboard,
            category_filter: None,
            search_input: search_input.clone(),
            search_query: String::new(),
            sort_key: SortKey::DateAdded,
            sort_ascending: false,
            selection: Vec::new(),
            focused_id: None,
            show_details: false,
            show_sidebar: true,
            sidebar_collapsed: false,
            show_telemetry: false,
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
            video_format: crate::media::DEFAULT_FORMAT.to_string(),
            add_profile: None,
            probing: false,
            probe_seq: 0,
            probe: None,
            add_error: None,
            adding: false,
            show_batch: false,
            batch_entries: Vec::new(),
            batch_selected: Vec::new(),
            batch_dir: batch_dir.clone(),
            batch_busy: false,
            batch_progress: None,
            show_settings: false,
            set_dir: set_dir.clone(),
            set_max_concurrent: set_max_concurrent.clone(),
            set_max_connections: set_max_connections.clone(),
            set_max_total: set_max_total.clone(),
            set_speed: set_speed.clone(),
            set_proxy: set_proxy.clone(),
            set_pause_time: set_pause_time.clone(),
            set_bandwidth: set_bandwidth.clone(),
            set_resume_time: set_resume_time.clone(),
            set_clipboard_hosts: set_clipboard_hosts.clone(),
            set_clipboard_ext: set_clipboard_ext.clone(),
            settings_theme: "system".to_string(),
            settings_reduce_motion: false,
            settings_scroll_smooth: true,
            settings_section: "general".to_string(),
            browser_statuses: Vec::new(),
            settings_auto_start: true,
            settings_notifications: true,
            settings_auto_check: true,
            settings_update_channel: "release".to_string(),
            settings_download_overlay: true,
            settings_overlay_mode: "docked".to_string(),
            settings_overlay_corner: "bottom_right".to_string(),
            settings_overlay_frost: "heavy".to_string(),
            overlay_collapsed: false,
            overlay_detailed: true,
            overlay_float_dismissed: false,
            overlay_handle: None,
            settings_completion_action: "none".to_string(),
            settings_clipboard: false,
            settings_auto_extract: false,
            settings_scan: false,
            settings_minimize_to_tray: true,
            settings_start_minimized: false,
            settings_tray_notifications: true,
            settings_tray_progress: false,
            settings_start_with_windows: false,
            profile_draft: Vec::new(),
            profile_error: None,
            profile_name: profile_name.clone(),
            profile_hosts: profile_hosts.clone(),
            profile_connections: profile_connections.clone(),
            profile_speed: profile_speed.clone(),
            profile_dir: profile_dir.clone(),
            profile_category: profile_category.clone(),
            settings_auto_retry: true,
            set_retry_attempts: set_retry_attempts.clone(),
            set_stall_secs: set_stall_secs.clone(),
            rule_draft: Vec::new(),
            rule_error: None,
            rule_field: crate::rules::RuleField::Domain,
            rule_pattern: rule_pattern.clone(),
            rule_folder: rule_folder.clone(),
            rule_rename: rule_rename.clone(),
            rule_category: rule_category.clone(),
            start_hidden_pending: false,
            exit_sent: false,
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
            prev_maximized: false,
            checksums: HashMap::new(),
            checksum_pending: None,
            context_menu: None,
            deferred_events: Vec::new(),
            last_clipboard: String::new(),
            pending_clipboard_url: None,
            suggested_urls: HashSet::new(),
            last_completion_action_id: None,
            speed_history: VecDeque::new(),
            speed_history_id: None,
            speed_tick: 0,
            pulse_views: RefCell::new(HashMap::new()),
            bar_views: RefCell::new(HashMap::new()),
            anims: ui::animation::AppAnimations::new(),
            next_notice_id: 1,
        };

        // OS closes use the same hide-or-exit decision as the caption
        // button; returning false prevents teardown before engine flush.
        window.on_window_should_close(cx, move |_window, _cx| {
            crate::services::tray::handle_close_request();
            false
        });

        // Tray controller owns one process-wide icon; it needs only the
        // window handle and command channel.
        #[cfg(windows)]
        if let Some(hwnd) = ui::titlebar::window_hwnd(window) {
            crate::services::tray::init(hwnd as isize, app.cmd_tx.clone());
        }
        crate::services::tray::set_close_hides(app.settings.minimize_to_tray);

        // A restored placement from another/larger display can leave the
        // caption buttons off-screen; clamp it back into the work area.
        #[cfg(windows)]
        ui::titlebar::clamp_window_to_work_area(window);

        // Search field: mirror text into view state on every change.
        let search_sub = cx.subscribe(&search_input, |this: &mut Self, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        app._subscriptions.push(search_sub);

        // Add-URL field: Enter probes the URL (video-aware via submit_probe).
        let add_url_sub = cx.subscribe(&add_url, |this: &mut Self, _input, event, cx| {
            if matches!(event, InputEvent::PressEnter) {
                this.submit_probe(cx);
            }
        });
        app._subscriptions.push(add_url_sub);

        // Repaint tick: poll service events; notify only on new events,
        // due toasts, or active animations. Idle windows cost ~nothing.
        let _tick = cx.spawn(async move |this, cx| {
            let mut delay_ms = 120u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.poll_clipboard(cx);
                    // Start-minimized is applied after settings load so the
                    // window has a real size to restore to later.
                    if this.start_hidden_pending && this.loaded_once {
                        this.start_hidden_pending = false;
                        crate::services::tray::hide_main();
                        if this.settings.notifications_enabled {
                            this.push_notice(NoticeKind::Info, "PDM is running in the system tray");
                        }
                    }
                    // The tray Exit action (or a close with tray hiding off)
                    // asks for an orderly shutdown through the service thread.
                    if crate::services::tray::exit_requested() && !this.exit_sent {
                        this.exit_sent = true;
                        let _ = this.cmd_tx.send(Command::Exit);
                    }
                    let events_pending = this.poll_events() || this.pending_clipboard_url.is_some();
                    if events_pending {
                        cx.notify();
                    }
                    delay_ms = if events_pending || this.tick_fast_needed() {
                        120
                    } else {
                        500
                    };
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

    /// Get or create the cached pulse-dot entity; caching preserves
    /// animation phase across re-renders.
    fn pulse_view(
        &self,
        cx: &mut Context<Self>,
        key: SharedString,
        color: Hsla,
        size: Pixels,
        animate: bool,
    ) -> Entity<PulseDotView> {
        let map_key = key.to_string();
        let existing = self.pulse_views.borrow().get(&map_key).cloned();
        if let Some(entity) = existing {
            entity.update(cx, |view, _| {
                view.color = color;
                view.size = size;
                view.animate = animate;
            });
            return entity;
        }
        let entity = cx.new(|_| PulseDotView {
            color,
            size,
            animate,
            key,
        });
        let mut map = self.pulse_views.borrow_mut();
        if map.len() > 512 {
            map.clear();
        }
        map.insert(map_key, entity.clone());
        entity
    }

    /// Get (or create) the entity that draws an indeterminate progress sweep.
    fn bar_view(
        &self,
        cx: &mut Context<Self>,
        key: SharedString,
        track: Hsla,
        color: Hsla,
        height: Pixels,
        animate: bool,
    ) -> Entity<IndeterminateBarView> {
        let map_key = key.to_string();
        let existing = self.bar_views.borrow().get(&map_key).cloned();
        if let Some(entity) = existing {
            entity.update(cx, |view, _| {
                view.track = track;
                view.color = color;
                view.height = height;
                view.animate = animate;
            });
            return entity;
        }
        let entity = cx.new(|_| IndeterminateBarView {
            track,
            color,
            height,
            animate,
            key,
        });
        let mut map = self.bar_views.borrow_mut();
        if map.len() > 512 {
            map.clear();
        }
        map.insert(map_key, entity.clone());
        entity
    }

    fn push_notice(&mut self, kind: NoticeKind, message: impl Into<String>) {
        if kind != NoticeKind::Error && !self.settings.notifications_enabled {
            return;
        }
        let id = self.next_notice_id;
        self.next_notice_id = self.next_notice_id.wrapping_add(1).max(1);
        self.notices.push(Notice {
            id,
            kind,
            message: message.into(),
            at: Instant::now(),
            exiting_since: None,
        });
        if self.notices.len() > 4 {
            // Fade the oldest notice out instead of vanishing it instantly.
            if let Some(oldest) = self.notices.iter_mut().find(|n| n.exiting_since.is_none()) {
                oldest.exiting_since = Some(Instant::now());
            }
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
        if self.show_add || self.pending_clipboard_url.is_some() {
            // A suggestion is already waiting, or the user is adding one.
            return;
        }
        let rules = crate::detect::ClipboardRules::new(
            &self.settings.clipboard_capture_hosts,
            &self.settings.clipboard_capture_extensions,
        );
        if let crate::detect::ClipboardHit::Offer { url, key } =
            crate::detect::classify(trimmed, &rules, &self.suggested_urls)
        {
            // Never offer a link the list already holds.
            let listed = self
                .downloads
                .iter()
                .any(|item| crate::detect::key_for(&item.url).as_deref() == Some(key.as_str()));
            if listed {
                return;
            }
            if self.suggested_urls.len() > 500 {
                self.suggested_urls.clear();
            }
            self.suggested_urls.insert(key);
            self.pending_clipboard_url = Some(url);
        }
    }

    /// True when fast 120ms ticking is needed (active or visible motion).
    fn tick_fast_needed(&self) -> bool {
        self.anims.scroll_loop_running
            || !self.notices.is_empty()
            || self.downloads.iter().any(|d| format::is_active(&d.status))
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
        let animating = self.tick_animations();
        !self.deferred_events.is_empty()
            || animating
            || self.notices.iter().any(|notice| {
                notice.exiting_since.is_some()
                    || notice.at.elapsed() >= ui::animations::notification::NOTICE_LIFETIME
            })
    }

    fn drain_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let exit_dur = motion::duration(motion::BASE_MS, self.settings.reduce_motion);
        self.notices.retain(|notice| match notice.exiting_since {
            Some(since) => since.elapsed() < exit_dur,
            None => notice.at.elapsed() < ui::animations::notification::NOTICE_LIFETIME,
        });
        for notice in &mut self.notices {
            if notice.exiting_since.is_none()
                && notice.at.elapsed() >= ui::animations::notification::NOTICE_LIFETIME
            {
                notice.exiting_since = Some(Instant::now());
            }
        }
        let queued = std::mem::take(&mut self.deferred_events);
        for event in queued {
            self.apply_event(event, window, cx);
        }
        while let Ok(event) = self.events_rx.try_recv() {
            self.apply_event(event, window, cx);
        }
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
                let first_load = !self.loaded_once;
                self.downloads = downloads;
                self.settings = *settings;
                self.settings_theme = self.settings.theme.clone();
                self.categories = categories;
                self.queue = queue;
                self.info = Some(info);
                self.loading = false;
                self.loaded_once = true;
                self.sync_tray_settings();
                if first_load {
                    self.start_hidden_pending = self.settings.start_minimized_to_tray;
                    match self.settings.overlay_mode.as_str() {
                        "pill" => self.overlay_collapsed = true,
                        "floating" => {
                            self.overlay_collapsed = false;
                            self.overlay_float_dismissed = false;
                        }
                        _ => {}
                    }
                }
                self.prune_selection();
                self.apply_theme(window, cx);
            }
            UiEvent::Engine(event) => self.apply_engine_event(&event),
            UiEvent::Queue(queue) => self.queue = queue,
            UiEvent::VideoProbe(seq, result) => {
                if seq != self.probe_seq {
                    return; // stale (cancelled or superseded probe)
                }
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
            UiEvent::ProbeResult(seq, result) => {
                if seq != self.probe_seq {
                    return; // stale (cancelled or superseded probe)
                }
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
                        self.apply_overlay_mode(cx);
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
            UiEvent::BatchFileText(result) => match result {
                Ok(text) => self.load_batch_text(&text),
                Err(message) => self.push_notice(NoticeKind::Error, message),
            },
            UiEvent::BatchProgress { done, total } => {
                self.batch_progress = Some((done, total));
            }
            UiEvent::BatchFinished {
                added,
                failed,
                first_error,
            } => {
                self.batch_busy = false;
                self.batch_progress = None;
                self.show_batch = false;
                self.batch_entries.clear();
                self.batch_selected.clear();
                if added > 0 {
                    self.push_notice(
                        NoticeKind::Success,
                        format!(
                            "Added {added} download{}",
                            if added == 1 { "" } else { "s" }
                        ),
                    );
                }
                if failed > 0 {
                    let detail = first_error
                        .map(|message| format!(". First error: {message}"))
                        .unwrap_or_default();
                    self.push_notice(
                        NoticeKind::Error,
                        format!(
                            "{failed} link{} could not be added{detail}",
                            if failed == 1 { "" } else { "s" }
                        ),
                    );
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
                        PickTarget::BatchDirectory => {
                            set_input(&self.batch_dir.clone(), &path, window, cx)
                        }
                    }
                }
            }
            UiEvent::TorrentFilePicked(path) => {
                if let Some(path) = path {
                    let path = path.replace('\\', "/");
                    let url = if path.starts_with('/') {
                        format!("file://{path}")
                    } else {
                        format!("file:///{path}")
                    };
                    set_input(&self.add_url.clone(), &url, window, cx);
                    self.add_error = None;
                    self.probe = None;
                }
                cx.notify();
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
                Ok(message) => {
                    // Registration was just rewritten; show the new state
                    // without asking the user to reopen Settings.
                    self.browser_statuses = crate::services::browsers::statuses();
                    self.push_notice(NoticeKind::Success, message);
                }
                Err(message) => self.push_notice(NoticeKind::Error, message),
            },
            UiEvent::ExitRequested => {
                // Workers already stopped and flushed; capture placement,
                // drop icon, close windows.
                self.capture_window_bounds(window);
                crate::services::tray::shutdown();
                // Explicit Quit must leave no background copy keeping
                // the process alive after window loop ends.
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    std::process::exit(0);
                });
                cx.quit();
            }
        }
    }

    /// Push window/tray preferences into the native layer.
    fn sync_tray_settings(&mut self) {
        crate::services::tray::set_close_hides(self.settings.minimize_to_tray);
        self.settings_minimize_to_tray = self.settings.minimize_to_tray;
        self.settings_start_minimized = self.settings.start_minimized_to_tray;
        self.settings_tray_notifications = self.settings.tray_notifications;
        self.settings_tray_progress = self.settings.tray_progress;
        self.settings_start_with_windows = self.settings.start_with_windows;
    }

    /// Close request from the custom caption button.
    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capture_window_bounds(window);
        crate::services::tray::handle_close_request();
        if self.settings.minimize_to_tray {
            self.push_notice(NoticeKind::Info, "PDM is still running in the system tray");
        }
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.theme = if self.theme_dark {
            "light".to_string()
        } else {
            "dark".to_string()
        };
        self.settings = next.clone();
        self.send(Command::SaveSettings(Box::new(next)));
        self.apply_theme(window, cx);
        cx.notify();
    }

    fn cycle_speed_limit(&mut self, cx: &mut Context<Self>) {
        const MB: u64 = 1024 * 1024;
        let next_limit = match self.settings.global_speed_limit {
            None => Some(25 * MB),
            Some(v) if v >= 25 * MB => Some(10 * MB),
            Some(v) if v >= 10 * MB => Some(2 * MB),
            _ => None,
        };
        let mut next = self.settings.clone();
        next.global_speed_limit = next_limit;
        self.settings = next.clone();
        self.send(Command::SaveSettings(Box::new(next)));
        cx.notify();
    }

    fn capture_window_bounds(&mut self, window: &Window) {
        // Persisted bounds are restore size; while maximized, substitute
        // true normal rect instead of monitor-sized rect.
        let bounds = match window.window_bounds() {
            WindowBounds::Maximized(bounds) => {
                let previous = match (
                    self.settings.window_x,
                    self.settings.window_y,
                    self.settings.window_width,
                    self.settings.window_height,
                ) {
                    (Some(x), Some(y), Some(w), Some(h)) => Some(Bounds {
                        origin: point(px(x as f32), px(y as f32)),
                        size: size(px(w as f32), px(h as f32)),
                    }),
                    _ => None,
                };
                #[cfg(windows)]
                {
                    ui::titlebar::normal_window_bounds(window)
                        .or(previous)
                        .unwrap_or(bounds)
                }
                #[cfg(not(windows))]
                {
                    previous.unwrap_or(bounds)
                }
            }
            WindowBounds::Fullscreen(bounds) | WindowBounds::Windowed(bounds) => bounds,
        };
        let mut next = self.settings.clone();
        next.window_x = Some(f32::from(bounds.origin.x) as i64);
        next.window_y = Some(f32::from(bounds.origin.y) as i64);
        next.window_width = Some(f32::from(bounds.size.width) as i64);
        next.window_height = Some(f32::from(bounds.size.height) as i64);
        self.settings = next.clone();
        self.send(Command::SaveSettings(Box::new(next)));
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
        cx.set_global(if dark {
            pdm_ui::Theme::dark()
        } else {
            pdm_ui::Theme::light()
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
            let new_status = snapshot.status.as_str();
            if item.status != new_status {
                item.status = new_status.to_string();
            }
            item.total_bytes = snapshot.total_bytes.map(|v| v as i64);
            item.downloaded_bytes = snapshot.downloaded_bytes as i64;
            item.speed = snapshot.speed as i64;
            item.eta_secs = snapshot.eta_secs.map(|v| v as i64);
            if item.error != snapshot.error {
                item.error = snapshot.error.clone();
            }
            item.supports_ranges = snapshot.supports_ranges;
            item.connections = snapshot.connections as i64;
            item.active_connections = snapshot.active_connections as i64;
            // Segment details render only in details panel; skip per-event
            // Vec allocation while closed.
            if self.show_details
                && self.focused_id.as_deref() == Some(snapshot.id.as_str())
                && !snapshot.segments.is_empty()
            {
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
            }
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
                    if self.settings_tray_notifications {
                        let detail = if self.settings_tray_progress {
                            format!("{} — 100%", snapshot.file_name)
                        } else {
                            snapshot.file_name.clone()
                        };
                        crate::services::tray::notify("Download complete", &detail);
                    }
                }
                "failed" => {
                    self.push_notice(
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
                    );
                    if self.settings_tray_notifications {
                        let detail = if self.settings_tray_progress {
                            format!(
                                "{} — {}%",
                                snapshot.file_name,
                                (snapshot.progress() * 100.0) as u64
                            )
                        } else {
                            snapshot.file_name.clone()
                        };
                        crate::services::tray::notify("Download failed", &detail);
                    }
                }
                _ => {}
            }
            self.send(Command::Load);
        }

        let active = self
            .downloads
            .iter()
            .filter(|item| format::is_active(&item.status))
            .count();
        let speed: i64 = self.downloads.iter().map(|item| item.speed.max(0)).sum();
        let tooltip = if active > 0 {
            format!("PDM — {} active · {}", active, format::format_speed(speed))
        } else {
            "PDM — idle".to_string()
        };
        crate::services::tray::set_tooltip(&tooltip);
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
        // Lowercase searchable fields once per item; precompute sort keys
        // so comparator never allocates.
        let search_keys: Vec<(String, String, String)> = if needle.is_empty() {
            Vec::new()
        } else {
            self.downloads
                .iter()
                .map(|item| {
                    (
                        item.file_name.to_lowercase(),
                        item.url.to_lowercase(),
                        item.destination.to_lowercase(),
                    )
                })
                .collect()
        };
        let mut indices: Vec<usize> = Vec::with_capacity(self.downloads.len());
        for (index, item) in self.downloads.iter().enumerate() {
            if !self.filter.matches(item) {
                continue;
            }
            if let Some(category) = self.category_filter
                && item.category_id != Some(category)
            {
                continue;
            }
            if !needle.is_empty() {
                let keys = &search_keys[index];
                if !(keys.0.contains(&needle)
                    || keys.1.contains(&needle)
                    || keys.2.contains(&needle))
                {
                    continue;
                }
            }
            indices.push(index);
        }

        let direction = if self.sort_ascending { 1 } else { -1 };
        let key = self.sort_key;
        let downloads = &self.downloads;
        let names: Vec<String> = if key == SortKey::Name {
            downloads
                .iter()
                .map(|item| item.file_name.to_lowercase())
                .collect()
        } else {
            Vec::new()
        };
        let fractions: Vec<f64> = if key == SortKey::Progress {
            downloads
                .iter()
                .map(|item| format::progress_of(item.downloaded_bytes, item.total_bytes))
                .collect()
        } else {
            Vec::new()
        };
        let ranks: Vec<i32> = if key == SortKey::Status {
            downloads
                .iter()
                .map(|item| status_rank(&item.status))
                .collect()
        } else {
            Vec::new()
        };
        indices.sort_by(|&a, &b| {
            let (x, y) = (&downloads[a], &downloads[b]);
            let ord = match key {
                SortKey::Name => names[a].cmp(&names[b]),
                SortKey::Size => x
                    .total_bytes
                    .unwrap_or(-1)
                    .cmp(&y.total_bytes.unwrap_or(-1)),
                SortKey::Status => ranks[a].cmp(&ranks[b]),
                SortKey::Progress => fractions[a]
                    .partial_cmp(&fractions[b])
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

    fn category_color(&self, palette: &Palette, category_id: Option<i64>) -> Hsla {
        let colors = [
            palette.primary,
            palette.success,
            palette.warning,
            palette.danger,
            palette.info,
            palette.chart_1,
            palette.chart_2,
            palette.violet,
            palette.indigo,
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

    fn checked_count(&self) -> usize {
        // Count-only: no temporary Vec<String> clone on every toolbar/header
        // render, which used to run several times per frame.
        self.selection
            .iter()
            .filter(|id| self.downloads.iter().any(|d| &d.id == *id))
            .count()
    }

    /// Clear every checked row and the focused row, and close the details
    /// panel if it was open for that row.
    fn clear_selection(&mut self) {
        self.selection.clear();
        self.focused_id = None;
        self.show_details = false;
        self.context_menu = None;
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
        self.downloads
            .iter()
            .any(|d| self.selection.contains(&d.id) && format::is_active(&d.status))
    }

    fn selection_can_resume(&self) -> bool {
        self.downloads
            .iter()
            .any(|d| self.selection.contains(&d.id) && format::can_resume(&d.status))
    }

    fn selection_can_cancel(&self) -> bool {
        self.downloads.iter().any(|d| {
            self.selection.contains(&d.id)
                && (format::is_active(&d.status) || d.status == "queued" || d.queued)
        })
    }

    // ---------------------------------------------------------------- actions

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.show_add = true;
        self.add_error = None;
        self.add_start_now = true;
        self.add_profile = None;
        let dir = self.settings.download_directory.clone();
        set_input(&self.add_dir.clone(), &dir, window, cx);
        let conns = self.settings.max_connections.to_string();
        set_input(&self.add_connections.clone(), &conns, window, cx);
        let url = self.add_url.clone();
        url.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn open_batch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.show_batch = true;
        self.batch_busy = false;
        self.batch_progress = None;
        self.batch_entries.clear();
        self.batch_selected.clear();
        let dir = self.settings.download_directory.clone();
        set_input(&self.batch_dir.clone(), &dir, window, cx);
        // Start Batch from clipboard text when present (common path); user
        // still reviews every entry before adding.
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.load_batch_text(&text);
        }
        let dir_input = self.batch_dir.clone();
        dir_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Parse imported text into preview list. Pure and local; parsing
    /// never blocks service or engine.
    fn load_batch_text(&mut self, text: &str) {
        self.batch_entries = crate::batch::parse(text);
        self.batch_selected = self
            .batch_entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_selectable())
            .map(|(index, _)| index)
            .collect();
        self.batch_progress = None;
    }

    fn submit_batch(&mut self, cx: &mut Context<Self>) {
        let urls = crate::batch::selected_urls(&self.batch_entries, &self.batch_selected);
        if urls.is_empty() || self.batch_busy {
            return;
        }
        let directory = input_value(&self.batch_dir, cx).trim().to_string();
        self.batch_busy = true;
        self.batch_progress = Some((0, urls.len()));
        self.send(Command::AddBatch {
            urls,
            directory: if directory.is_empty() {
                None
            } else {
                Some(directory)
            },
        });
        cx.notify();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.settings_theme = self.settings.theme.clone();
        self.settings_auto_start = self.settings.start_queued_automatically;
        self.settings_section = "general".to_string();
        // Rescan on every open: the user may have installed or removed a
        // browser since the last visit.
        self.browser_statuses = crate::services::browsers::statuses();
        self.settings_error = None;
        self.sync_settings_inputs(window, cx);
        self.show_settings = true;
        let dir_input = self.set_dir.clone();
        dir_input.update(cx, |state, cx| state.focus(window, cx));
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
        set_input(
            &self.set_bandwidth.clone(),
            &s.bandwidth_schedule,
            window,
            cx,
        );
        set_input(
            &self.set_clipboard_hosts.clone(),
            &s.clipboard_capture_hosts,
            window,
            cx,
        );
        set_input(
            &self.set_clipboard_ext.clone(),
            &s.clipboard_capture_extensions,
            window,
            cx,
        );
        self.settings_auto_retry = s.auto_retry;
        set_input(
            &self.set_retry_attempts.clone(),
            &s.retry_max_attempts.to_string(),
            window,
            cx,
        );
        set_input(
            &self.set_stall_secs.clone(),
            &s.stall_timeout_secs.to_string(),
            window,
            cx,
        );
        match crate::profiles::ProfileBook::parse(&s.download_profiles) {
            Ok(book) => {
                self.profile_draft = book.profiles;
                self.profile_error = None;
            }
            Err(err) => {
                self.profile_draft.clear();
                self.profile_error = Some(err);
            }
        }
        for input in [
            &self.profile_name,
            &self.profile_hosts,
            &self.profile_connections,
            &self.profile_speed,
            &self.profile_dir,
            &self.profile_category,
        ] {
            set_input(input, "", window, cx);
        }
        match crate::rules::RuleSet::parse(&s.download_rules) {
            Ok(set) => {
                self.rule_draft = set.rules;
                self.rule_error = None;
            }
            Err(err) => {
                self.rule_draft.clear();
                self.rule_error = Some(err);
            }
        }
        for input in [
            &self.rule_pattern,
            &self.rule_folder,
            &self.rule_rename,
            &self.rule_category,
        ] {
            set_input(input, "", window, cx);
        }
        self.settings_theme = s.theme.clone();
        self.settings_reduce_motion = s.reduce_motion;
        self.settings_scroll_smooth = s.scroll_smoothing;
        self.settings_auto_start = s.start_queued_automatically;
        self.settings_notifications = s.notifications_enabled;
        self.settings_auto_check = s.auto_check_updates;
        self.settings_update_channel = s.update_channel.clone();
        self.settings_download_overlay = s.download_overlay;
        self.settings_overlay_mode = s.overlay_mode.clone();
        self.settings_overlay_corner = s.overlay_corner.clone();
        self.settings_overlay_frost = s.overlay_frost.clone();
        self.settings_completion_action = s.completion_action.clone();
        self.settings_clipboard = s.clipboard_capture;
        self.settings_auto_extract = s.auto_extract;
        self.settings_scan = s.scan_after_download;
        self.settings_minimize_to_tray = s.minimize_to_tray;
        self.settings_start_minimized = s.start_minimized_to_tray;
        self.settings_tray_notifications = s.tray_notifications;
        self.settings_tray_progress = s.tray_progress;
        self.settings_start_with_windows = s.start_with_windows;
    }

    fn close_top(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.is_some() {
            self.context_menu = None;
        } else if self.show_batch {
            self.show_batch = false;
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
        if self.modal_dialog_open() {
            return;
        }
        self.search_focus_pending = true;
        let input = self.search_input.clone();
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn pause_selection(&mut self, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Pause(ids));
            cx.notify();
        }
    }

    fn resume_selection(&mut self, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Start(ids));
            cx.notify();
        }
    }

    fn cancel_selection(&mut self, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        let ids = self.effective_selection();
        if !ids.is_empty() {
            self.send(Command::Cancel(ids));
            cx.notify();
        }
    }

    fn request_remove(&mut self, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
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
            profile: self.add_profile.clone(),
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
        self.probe_seq += 1;
        let seq = self.probe_seq;
        if is_video_site(&url) {
            self.video_probe = None;
            self.send(Command::ProbeVideo(url, seq));
        } else {
            self.probe = None;
            self.send(Command::Probe(url, seq));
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
        next.reduce_motion = self.settings_reduce_motion;
        next.scroll_smoothing = self.settings_scroll_smooth;
        next.start_queued_automatically = self.settings_auto_start;
        next.notifications_enabled = self.settings_notifications;
        next.auto_check_updates = self.settings_auto_check;
        next.update_channel = self.settings_update_channel.clone();
        next.download_overlay = self.settings_download_overlay;
        next.overlay_mode = self.settings_overlay_mode.clone();
        next.overlay_corner = self.settings_overlay_corner.clone();
        next.overlay_frost = self.settings_overlay_frost.clone();
        if next.overlay_corner != self.settings.overlay_corner {
            next.overlay_x = None;
            next.overlay_y = None;
        }
        next.completion_action = self.settings_completion_action.clone();
        next.clipboard_capture = self.settings_clipboard;
        next.clipboard_capture_hosts = input_value(&self.set_clipboard_hosts, cx)
            .trim()
            .to_string();
        next.clipboard_capture_extensions =
            input_value(&self.set_clipboard_ext, cx).trim().to_string();
        next.auto_extract = self.settings_auto_extract;
        next.scan_after_download = self.settings_scan;
        next.minimize_to_tray = self.settings_minimize_to_tray;
        next.start_minimized_to_tray = self.settings_start_minimized;
        next.tray_notifications = self.settings_tray_notifications;
        next.tray_progress = self.settings_tray_progress;
        next.start_with_windows = self.settings_start_with_windows;
        crate::services::tray::set_close_hides(next.minimize_to_tray);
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
        next.download_rules = crate::rules::RuleSet {
            rules: self.rule_draft.clone(),
        }
        .to_json();
        next.download_profiles = crate::profiles::ProfileBook {
            profiles: self.profile_draft.clone(),
        }
        .to_json();
        next.auto_retry = self.settings_auto_retry;
        if let Ok(value) = input_value(&self.set_retry_attempts, cx).trim().parse() {
            next.retry_max_attempts = value;
        }
        if let Ok(value) = input_value(&self.set_stall_secs, cx).trim().parse() {
            next.stall_timeout_secs = value;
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
        next.bandwidth_schedule = input_value(&self.set_bandwidth, cx).trim().to_string();
        if !next.bandwidth_schedule.is_empty()
            && let Err(err) = crate::schedule::BandwidthSchedule::parse(&next.bandwidth_schedule)
        {
            self.settings_error = Some(err);
            cx.notify();
            return;
        }
        if next.download_directory.is_empty() {
            self.settings_error = Some("Choose a download folder".to_string());
            cx.notify();
            return;
        }
        self.saving_settings = true;
        self.settings_error = None;
        self.send(Command::SaveSettings(Box::new(next)));
        cx.notify();
    }

    fn row_clicked(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<Self>) {
        let was_focused = self.focused_id.as_deref() == Some(id);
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
        // Clicking a row opens the inspector; clicking the already-focused
        // row toggles it closed.
        self.show_details = if was_focused {
            !self.show_details
        } else {
            true
        };
        cx.notify();
    }

    /// Switch main page; ignored while a modal dialog is open.
    fn goto_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        self.filter = filter;
        self.category_filter = None;
        self.selection.clear();
        cx.notify();
    }

    /// True while any modal dialog covers the main window.
    fn modal_dialog_open(&self) -> bool {
        self.show_add
            || self.show_batch
            || self.show_settings
            || self.show_history
            || self.show_confirm_delete
    }

    /// True when a text input owns keyboard focus (arrow/space/delete must
    /// edit text, not drive the table).
    fn text_input_focused(&self, window: &Window, cx: &App) -> bool {
        let inputs: [&Entity<InputState>; 16] = [
            &self.search_input,
            &self.add_url,
            &self.add_name,
            &self.add_dir,
            &self.add_connections,
            &self.add_schedule,
            &self.add_mirrors,
            &self.add_speed,
            &self.set_dir,
            &self.set_max_concurrent,
            &self.set_max_connections,
            &self.set_max_total,
            &self.set_speed,
            &self.set_proxy,
            &self.set_pause_time,
            &self.set_resume_time,
        ];
        inputs
            .iter()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn move_focus(&mut self, delta: i32, window: &Window, cx: &mut Context<Self>) {
        if self.text_input_focused(window, cx) || self.modal_dialog_open() {
            return;
        }
        let visible = self.visible_indices();
        if visible.is_empty() {
            return;
        }
        let current = self.focused_id.as_ref().and_then(|focused| {
            visible
                .iter()
                .position(|index| &self.downloads[*index].id == focused)
        });
        let next = match current {
            Some(pos) => (pos as i32 + delta).clamp(0, visible.len() as i32 - 1) as usize,
            None if delta >= 0 => 0,
            None => visible.len() - 1,
        };
        self.focused_id = Some(self.downloads[visible[next]].id.clone());
        self.scroll.scroll_to_item(next);
        cx.notify();
    }

    fn toggle_focused_selection(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.text_input_focused(window, cx) || self.modal_dialog_open() {
            return;
        }
        let Some(id) = self.focused_id.clone() else {
            return;
        };
        if let Some(pos) = self.selection.iter().position(|x| x == &id) {
            self.selection.remove(pos);
        } else {
            self.selection.push(id);
        }
        cx.notify();
    }
}

/// SHA-256 of a completed file, computed on a background thread for the
/// inspector's checksum row.
fn compute_file_sha256(path: &str) -> Result<String, String> {
    use std::io::Read;

    use sha2::{Digest, Sha256};

    let mut file =
        std::fs::File::open(path).map_err(|err| format!("could not open file: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| format!("could not read file: {err}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

impl Render for PdmApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.logged_first_render {
            self.logged_first_render = true;
            tracing::info!("first frame rendered");
        }
        self.drain_events(window, cx);
        if let Some(handle) = self.overlay_handle {
            let _ = handle.update(cx, |_, _, cx| cx.notify());
        }
        if self.search_focus_pending {
            self.search_focus_pending = false;
            let input = self.search_input.clone();
            input.update(cx, |state, cx| state.focus(window, cx));
        }
        if let Some(url) = self.pending_clipboard_url.take() {
            // Non-intrusive: fill Add form without opening it or stealing
            // focus; Ctrl+N shows link ready to review.
            set_input(&self.add_url.clone(), &url, window, cx);
            if !self.show_add {
                self.push_notice(
                    NoticeKind::Info,
                    "Copied link ready — press Ctrl+N to review it",
                );
            }
        }
        // Read motion preference once per frame so saved setting applies
        // next repaint, without extra plumbing.
        self.reduce_motion = self.settings.reduce_motion;
        // Scroll easing steps on vsync frames, stopping when settled.
        if self.anims.scroll_loop_running {
            if self.tick_scrolls(cx) {
                window.request_animation_frame();
            } else {
                self.anims.scroll_loop_running = false;
            }
        }
        let palette = Palette::from_theme(cx);
        let visible = if self.filter == Filter::Dashboard {
            Vec::new()
        } else {
            self.visible_indices()
        };
        let (all, downloading, queued, paused, completed, failed) = self.counts();

        let root = div()
            .id("pdm-root")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle.clone())
            .on_action(cx.listener(|this: &mut Self, _: &AddDownload, window, cx| {
                if this.modal_dialog_open() {
                    return;
                }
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
                if this.modal_dialog_open() {
                    return;
                }
                this.send(Command::Load);
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &SelectAllVisible, _, cx| {
                if this.modal_dialog_open() {
                    return;
                }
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
                if this.modal_dialog_open() {
                    return;
                }
                this.show_details = !this.show_details;
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &ToggleSidebar, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoDashboard, _, cx| {
                this.goto_filter(Filter::Dashboard, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoAllDownloads, _, cx| {
                this.goto_filter(Filter::All, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoDownloading, _, cx| {
                this.goto_filter(Filter::Downloading, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoQueued, _, cx| {
                this.goto_filter(Filter::Queued, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoPaused, _, cx| {
                this.goto_filter(Filter::Paused, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoCompleted, _, cx| {
                this.goto_filter(Filter::Completed, cx);
            }))
            .on_action(cx.listener(|this: &mut Self, _: &GoFailed, _, cx| {
                this.goto_filter(Filter::Failed, cx);
            }))
            .on_action(
                cx.listener(|this: &mut Self, _: &FocusPrevRow, window, cx| {
                    this.move_focus(-1, window, cx);
                }),
            )
            .on_action(
                cx.listener(|this: &mut Self, _: &FocusNextRow, window, cx| {
                    this.move_focus(1, window, cx);
                }),
            )
            .on_action(
                cx.listener(|this: &mut Self, _: &ToggleFocusedRow, window, cx| {
                    this.toggle_focused_selection(window, cx);
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(palette.background)
            .text_color(palette.text);

        let content: AnyElement = if self.filter == Filter::Dashboard {
            self.render_dashboard(&palette, window, cx)
        } else {
            div()
                .id("list-scroll-x")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_x_scroll()
                .track_scroll(&self.list_scroll_x)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(if self.show_details { 500.0 } else { 900.0 }))
                        .h_full()
                        .min_h_0()
                        .child(self.render_list_header(&palette, &visible, cx))
                        .child(self.render_list(&palette, &visible, window, cx)),
                )
                .into_any_element()
        };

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
                    .child(content)
                    .when(
                        self.show_details && self.filter != Filter::Dashboard,
                        |this| this.child(self.render_details(&palette, cx)),
                    ),
            )
            .child(self.render_status_bar(&palette, cx));

        let overlay = self.render_download_overlay(&palette, window, cx);
        let has_inline_overlay = overlay.is_some();
        let root = match overlay {
            Some(el) => root.child(el),
            None => root,
        };
        root.when(self.show_add, |this| {
            this.child(self.render_add_dialog(&palette, cx))
        })
        .when(self.show_batch, |this| {
            this.child(self.render_batch_dialog(&palette, cx))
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
            this.child(self.render_notices(&palette, has_inline_overlay, cx))
        })
        .when(self.context_menu.is_some(), |this| {
            this.child(self.render_context_menu(&palette, window, cx))
        })
        .with_animation(
            SharedString::from(format!(
                "theme-fade-{}",
                self.applied_theme.as_deref().unwrap_or("system")
            )),
            Animation::new(motion::duration(motion::SLOW_MS, self.reduce_motion))
                .with_easing(motion::ease_out_cubic),
            |this, delta| this.opacity(0.6 + 0.4 * delta),
        )
    }
}

impl PdmApp {
    fn render_list(
        &self,
        palette: &Palette,
        visible: &[usize],
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.loading && !self.loaded_once {
            return self.render_skeletons(palette).into_any_element();
        }
        if visible.is_empty() {
            let (title, body) = if self.downloads.is_empty() {
                (
                    "No downloads yet",
                    "Add a URL to start your first download.",
                )
            } else if !self.search_query.trim().is_empty() {
                (
                    "No matching downloads",
                    "Try clearing your search query or switching to a different library filter.",
                )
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
                        .rounded(px(14.0))
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_element(
                            AssetIcon::CloudDownload,
                            palette.primary,
                            px(28.0),
                        )),
                )
                .child(text_element(
                    title,
                    palette.text,
                    px(16.0),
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
                .when(!self.downloads.is_empty(), |this| {
                    this.child(
                        Button::new("empty-reset")
                            .rounded(px(6.0))
                            .ghost()
                            .small()
                            .label("Reset filters")
                            .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                                this.search_query.clear();
                                this.filter = Filter::All;
                                this.category_filter = None;
                                this.selection.clear();
                                let search = this.search_input.clone();
                                set_input(&search, "", window, cx);
                                cx.notify();
                            })),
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
            .track_scroll(&self.scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::MainList,
                    event,
                    window,
                    cx,
                );
            }));
        for &index in visible {
            list = list.child(self.render_row(palette, &self.downloads[index], cx));
        }
        list.into_any_element()
    }

    /// First-load skeleton rows at real metrics prevent jump; shimmer
    /// unless reduced motion.
    fn render_skeletons(&self, palette: &Palette) -> AnyElement {
        let mut list = div()
            .id("download-skeletons")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(div().px_3().py_2().child(text_element(
                "Loading downloads…",
                palette.faint,
                px(12.0),
                FontWeight::NORMAL,
            )));
        let bar = |width: f32| {
            div()
                .h(px(10.0))
                .w(relative(width))
                .rounded_full()
                .bg(palette.border)
        };
        for index in 0..6 {
            let row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .px_3()
                .h(px(62.0))
                .border_b_1()
                .border_color(palette.border)
                .child(div().size(px(36.0)).rounded_md().bg(palette.border))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(bar(0.45))
                        .child(bar(0.25)),
                )
                .child(div().w(px(96.0)).child(bar(0.8)));
            list = list.child(if self.reduce_motion {
                row.into_any_element()
            } else {
                row.with_animation(
                    SharedString::from(format!("skeleton-row-{index}")),
                    Animation::new(Duration::from_millis(motion::LOOP_MS)).repeat(),
                    |this: Div, delta| this.opacity(0.55 + 0.35 * motion::pulse(delta)),
                )
                .into_any_element()
            });
        }
        list.into_any_element()
    }

    fn render_row(
        &self,
        palette: &Palette,
        item: &DownloadDto,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_focused = self.focused_id.as_deref() == Some(item.id.as_str());
        let fraction = format::progress_of(item.downloaded_bytes, item.total_bytes);
        let fraction = self.anims.downloads.fraction(&item.id, fraction);
        let status_color = palette.status_color(&item.status);
        let category_color = self.category_color(palette, item.category_id);
        let id = item.id.clone();
        let menu_id = id.clone();
        let active = format::is_active(&item.status);
        let animate = active && !self.reduce_motion;
        let dot_pill = self.pulse_view(
            cx,
            SharedString::from(format!("row-dot-pill-{}", item.id)),
            status_color,
            px(5.0),
            animate,
        );
        let dot_detail = self.pulse_view(
            cx,
            SharedString::from(format!("row-dot-{}", item.id)),
            status_color,
            px(8.0),
            animate,
        );
        let indeterminate = (active && item.total_bytes.unwrap_or(0) <= 0).then(|| {
            self.bar_view(
                cx,
                SharedString::from(format!("row-indeterminate-{}", item.id)),
                palette.border,
                status_color,
                px(4.0),
                !self.reduce_motion,
            )
        });

        // Fixed width keeps captions aligned: header reserves same width
        // for these trailing buttons.
        let mut row_actions = div()
            .w(px(72.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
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

        // Completed rows get a muted bar so active downloads stand out.
        let bar_color = if item.status == "completed" {
            status_color.opacity(0.55)
        } else {
            status_color
        };
        // Inactive rows (completed/paused/queued/failed) show one centered
        // dash instead of stacked speed/ETA dashes.
        let speed_cell: AnyElement = if format::is_active(&item.status) {
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_end()
                .gap_0()
                .child(mono_element(
                    format::format_speed(self.anims.downloads.speed(&item.id, item.speed)),
                    palette.primary,
                    px(13.0),
                    FontWeight::MEDIUM,
                ))
                .child(mono_element(
                    match item.eta_secs {
                        Some(eta) => format!("{} left", format::format_eta(Some(eta))),
                        None => "—".to_string(),
                    },
                    palette.faint,
                    px(11.0),
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .justify_center()
                .child(mono_element(
                    "—",
                    palette.faint,
                    px(13.0),
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        };

        let meta: AnyElement = if item.status == "failed" {
            div()
                .truncate()
                .text_xs()
                .text_color(palette.danger)
                .child(
                    item.error
                        .clone()
                        .unwrap_or_else(|| "Download failed".to_string()),
                )
                .into_any_element()
        } else if item.queued || item.status == "queued" {
            div()
                .truncate()
                .text_xs()
                .text_color(palette.faint)
                .child(
                    item.scheduled_at
                        .as_ref()
                        .map(|at| format!("Scheduled for {}", format::format_date(at)))
                        .unwrap_or_else(|| "Waiting in queue".to_string()),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(category_color)
                        .child(item.category.clone().unwrap_or_else(|| "Other".to_string())),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(palette.faint)
                        .child("•"),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .font_family("Space Mono")
                        .text_color(palette.faint)
                        .child(domain_of(item.final_url.as_deref().unwrap_or(&item.url))),
                )
                .into_any_element()
        };

        // Name column: grow 2.5 (GPUI's fluent flex_grow() is zero-arg, so
        // set the refinement directly after building the cell).
        let mut name_cell = div()
            .flex_1()
            .min_w_0()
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
            .child(meta);
        name_cell.style().flex_grow = Some(2.5);

        div()
            .id(SharedString::from(format!("row-{}", item.id)))
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .min_h(px(56.0))
            .border_b_1()
            .border_color(palette.border_subtle)
            .when(is_focused, |this| {
                this.bg(palette.selected)
                    .border_color(palette.primary.opacity(0.35))
            })
            .when(!is_focused, |this| {
                this.hover(|s| s.bg(palette.hover).border_color(palette.border))
            })
            .cursor_pointer()
            .on_click(
                cx.listener(move |this: &mut Self, event: &ClickEvent, window, cx| {
                    window.focus(&this.focus_handle.clone());
                    this.row_clicked(&id, event.modifiers(), cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(
                    move |this: &mut Self, event: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        if this.modal_dialog_open() {
                            return;
                        }
                        this.focused_id = Some(menu_id.clone());
                        this.selection = vec![menu_id.clone()];
                        this.context_menu = Some((menu_id.clone(), event.position));
                        cx.notify();
                    },
                ),
            )
            .child({
                let icon_open_id = item.id.clone();
                div()
                    .id(SharedString::from(format!("row-icon-{}", item.id)))
                    .size(px(32.0))
                    .rounded(px(8.0))
                    .flex_shrink_0()
                    .border_1()
                    .border_color(palette.border_subtle)
                    .bg(palette.surface_raised)
                    .flex()
                    .items_center()
                    .justify_center()
                    // Clicking the file-type icon opens the completed file
                    // directly instead of selecting the row.
                    .when(item.status == "completed", |this| {
                        this.cursor_pointer().on_click(cx.listener(
                            move |this: &mut Self, _, _, cx| {
                                cx.stop_propagation();
                                this.send(Command::OpenFile(icon_open_id.clone()));
                            },
                        ))
                    })
                    .child(icon_element(
                        file_icon(&item.file_name),
                        category_color,
                        px(18.0),
                    ))
            })
            .child(name_cell)
            .child(
                div()
                    .w(px(if self.show_details { 24.0 } else { 118.0 }))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .when(!self.show_details, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py(px(2.0))
                                .rounded_full()
                                .border_1()
                                .border_color(status_color.opacity(0.28))
                                .bg(status_color.opacity(0.11))
                                .child(dot_pill)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(status_color)
                                        .child(format::status_label(&item.status)),
                                ),
                        )
                    })
                    .when(self.show_details, |this| this.child(dot_detail.clone())),
            )
            .child(
                div()
                    .w(px(if self.show_details { 120.0 } else { 172.0 }))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        // No byte total yet (connecting): sweep instead of
                        // showing a dead 0% bar.
                        if let Some(bar) = indeterminate.clone() {
                            bar.into_any_element()
                        } else if item.status == "completed"
                            && !self.reduce_motion
                            && self
                                .anims
                                .downloads
                                .just_changed(&item.id, Duration::from_millis(motion::COMPLETE_MS))
                        {
                            ui::animations::transition::pulse_once(
                                progress_bar(palette, fraction, bar_color, px(4.0)),
                                SharedString::from(format!("row-complete-{}", item.id)),
                                motion::COMPLETE_MS,
                                self.reduce_motion,
                            )
                        } else {
                            progress_bar(palette, fraction, bar_color, px(4.0))
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(mono_element(
                                match item.total_bytes {
                                    Some(total) if total > 0 => {
                                        format!("{}%", (fraction * 100.0).round() as i64)
                                    }
                                    _ => format::progress_label(
                                        &item.status,
                                        item.downloaded_bytes,
                                        item.total_bytes,
                                    ),
                                },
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
            .when(!self.show_details, |this| {
                this.child(
                    div()
                        .w(px(92.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(speed_cell),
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
            })
            .when(!self.show_details, |this| {
                this.child(
                    div()
                        .w(px(148.0))
                        .flex_shrink_0()
                        .text_right()
                        .truncate()
                        .text_sm()
                        .text_color(palette.faint)
                        .child(format::format_relative(&item.created_at)),
                )
            })
            .child(row_actions)
            .with_animation(
                SharedString::from(format!("row-enter-{}", item.id)),
                Animation::new(motion::duration(motion::BASE_MS, self.reduce_motion))
                    .with_easing(motion::ease_out_cubic),
                |this, delta| this.opacity(delta).relative().top(px((1.0 - delta) * 6.0)),
            )
            .into_any_element()
    }

    fn render_status_bar(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
        let selected = self.checked_count();
        // Upcoming scheduled downloads: queued rows with start times the
        // scheduler already gates admission on.
        let scheduled = self
            .downloads
            .iter()
            .filter(|item| item.scheduled_at.is_some() && (item.queued || item.status == "queued"))
            .count();
        let left = format!(
            "{} active · {} · queue {} pending / {} running (max {}) · {} scheduled · limit {}",
            active,
            format::format_speed(total_speed),
            self.queue.pending,
            self.queue.active,
            self.queue.max_concurrent,
            scheduled,
            limit
        );
        let status_dot = self.pulse_view(
            cx,
            SharedString::from("status-bar-dot"),
            if active > 0 {
                palette.success
            } else {
                palette.faint
            },
            px(7.0),
            active > 0 && !self.reduce_motion,
        );
        div()
            .id("status-bar")
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(30.0))
            .flex_shrink_0()
            .px_3()
            .border_t_1()
            .border_color(palette.border_subtle)
            .bg(palette.sidebar)
            .child(status_dot)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .whitespace_nowrap()
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.faint)
                    .child(left),
            )
            .child(
                Button::new("status-limit")
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .label("Change limit")
                    .tooltip("Cycle speed limit")
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.cycle_speed_limit(cx);
                    })),
            )
            .when(selected > 0, |this| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .truncate()
                        .whitespace_nowrap()
                        .font_family("Space Mono")
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child(format!("{selected} selected")),
                )
            })
            .into_any_element()
    }

    /// Stacked label/value block for long text with copy button;
    /// `single_line` ellipsizes huge URLs instead of wrapping.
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
        let fraction = self.anims.downloads.fraction(&item.id, fraction);
        let category_color = self.category_color(palette, item.category_id);
        let detail_id = item.id.clone();

        let mut panel = div()
            .id("details-panel")
            .flex()
            .flex_col()
            .w(px(304.0))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .border_l_1()
            .border_color(palette.border_subtle)
            .bg(palette.surface)
            .overflow_y_scroll()
            .track_scroll(&self.details_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::Details,
                    event,
                    window,
                    cx,
                );
            }))
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .size(px(38.0))
                            .rounded(px(8.0))
                            .flex_shrink_0()
                            .border_1()
                            .border_color(palette.border_subtle)
                            .bg(palette.surface_raised)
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
            .child(progress_bar(
                palette,
                fraction,
                if item.status == "completed" {
                    status_color.opacity(0.55)
                } else {
                    status_color
                },
                px(6.0),
            ))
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
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(palette.danger.opacity(0.40))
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

        if item.status == "completed" {
            let hash_id = detail_id.clone();
            let hash_dest = item.destination.clone();
            let hash_value = self.checksums.get(&item.id).cloned();
            let hash_pending = self.checksum_pending.as_deref() == Some(item.id.as_str());
            let hash_child: AnyElement = match &hash_value {
                Some(hash) => div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .whitespace_nowrap()
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.text)
                    .child(hash.clone())
                    .into_any_element(),
                None if hash_pending => {
                    text_element("Computing…", palette.faint, px(12.0), FontWeight::NORMAL)
                }
                None => Button::new("detail-hash")
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .label("Compute SHA-256")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.checksum_pending = Some(hash_id.clone());
                        let path = hash_dest.clone();
                        let id = hash_id.clone();
                        cx.spawn(async move |this, cx| {
                            let result = cx
                                .background_executor()
                                .spawn(async move { compute_file_sha256(&path) })
                                .await;
                            let _ = this.update(cx, |this, cx| {
                                this.checksum_pending = None;
                                match result {
                                    Ok(hash) => {
                                        this.checksums.insert(id, hash);
                                    }
                                    Err(err) => this.push_notice(NoticeKind::Error, err),
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                        cx.notify();
                    }))
                    .into_any_element(),
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_1()
                    .child(text_element(
                        "Checksum (SHA-256)",
                        palette.faint,
                        px(11.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(hash_child),
            );
        }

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
                            px(4.0),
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
        panel
            .child(actions)
            .with_animation(
                "details-panel-enter",
                Animation::new(motion::duration(motion::SLOW_MS, self.reduce_motion))
                    .with_easing(motion::ease_out_cubic),
                |this, delta| {
                    this.opacity(delta)
                        .relative()
                        .left(px((1.0 - delta) * 12.0))
                },
            )
            .into_any_element()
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
            // Block mouse events from reaching the main window behind.
            .occlude()
            .bg(overlay_color())
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                this.close_top(cx);
            }))
            // Modal containment: unclaimed wheel events on overlay must
            // not reach main-window scrollers underneath.
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id("dialog-card")
                    .flex()
                    .flex_col()
                    .w(width)
                    .max_w_full()
                    .max_h_full()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.surface_raised)
                    .shadow_lg()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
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
                            .border_color(palette.border_subtle)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(palette.text)
                                            .child(title.to_string()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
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
                        Animation::new(motion::duration(motion::SLOW_MS, self.reduce_motion))
                            .with_easing(motion::ease_out_cubic),
                        |this, delta| this.opacity(delta).relative().top(px((1.0 - delta) * -8.0)),
                    ),
            )
            .into_any_element()
    }

    fn section_label(palette: &Palette, label: &str) -> AnyElement {
        div()
            .pt_4()
            .pb_2()
            .border_b_1()
            .border_color(palette.border_subtle)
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
            .min_w_0()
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
                    .min_w_0()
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
                        label: String,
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
            let best_label = match probe.max_height {
                Some(height) => format!("Best ({height}p)"),
                None => "Best".to_string(),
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
                            best_label,
                            "bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/best",
                            self.video_format == "bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/best",
                        ))
                        .child(chip(
                            cx,
                            "fmt-2160",
                            "2160p".to_string(),
                            "bv*[ext=mp4][height<=2160]+ba[ext=m4a]/bv*[height<=2160]+ba/b[height<=2160]",
                            self.video_format == "bv*[ext=mp4][height<=2160]+ba[ext=m4a]/bv*[height<=2160]+ba/b[height<=2160]",
                        ))
                        .child(chip(
                            cx,
                            "fmt-1440",
                            "1440p".to_string(),
                            "bv*[ext=mp4][height<=1440]+ba[ext=m4a]/bv*[height<=1440]+ba/b[height<=1440]",
                            self.video_format == "bv*[ext=mp4][height<=1440]+ba[ext=m4a]/bv*[height<=1440]+ba/b[height<=1440]",
                        ))
                        .child(chip(
                            cx,
                            "fmt-1080",
                            "1080p".to_string(),
                            "bv*[ext=mp4][height<=1080]+ba[ext=m4a]/bv*[height<=1080]+ba/b[height<=1080]",
                            self.video_format == "bv*[ext=mp4][height<=1080]+ba[ext=m4a]/bv*[height<=1080]+ba/b[height<=1080]",
                        ))
                        .child(chip(
                            cx,
                            "fmt-720",
                            "720p".to_string(),
                            "bv*[ext=mp4][height<=720]+ba[ext=m4a]/bv*[height<=720]+ba/best[height<=720]",
                            self.video_format == "bv*[ext=mp4][height<=720]+ba[ext=m4a]/bv*[height<=720]+ba/best[height<=720]",
                        ))
                        .child(chip(
                            cx,
                            "fmt-360",
                            "360p".to_string(),
                            "bv*[ext=mp4][height<=360]+ba[ext=m4a]/bv*[height<=360]+ba/best[height<=360]",
                            self.video_format == "bv*[ext=mp4][height<=360]+ba[ext=m4a]/bv*[height<=360]+ba/best[height<=360]",
                        ))
                        .child(chip(
                            cx,
                            "fmt-audio",
                            "Audio MP3".to_string(),
                            "ba/bestaudio/best",
                            self.video_format == "ba/bestaudio/best",
                        )),
                )
                .child(field_row(
                    palette,
                    "Duration",
                    &format::format_eta(probe.duration),
                ))
                .child(field_row(
                    palette,
                    "Best quality",
                    &probe
                        .max_height
                        .map(|height| format!("{height}p"))
                        .unwrap_or_else(|| "—".to_string()),
                ))
                .child(field_row(
                    palette,
                    "Size (approx.)",
                    &probe
                        .size_bytes
                        .map(|bytes| format::format_bytes(Some(bytes as i64)))
                        .unwrap_or_else(|| "—".to_string()),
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
            .flex_1()
            .min_h_0()
            .gap_3()
            .px_4()
            .py_3()
            .overflow_y_scroll()
            .track_scroll(&self.add_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::AddDialog,
                    event,
                    window,
                    cx,
                );
            }))
            .child(
                self.form_field(
                    palette,
                    "Download URL",
                    Some("HTTP, HTTPS, FTP, FTPS or SFTP. A magnet link or a .torrent file also works."),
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
                                .label(if self.probing { "Probing…" } else { "Probe" })
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.submit_probe(cx);
                                })),
                        )
                        .child(
                            Button::new("add-torrent-file")
                                .rounded(px(6.0))
                                .ghost()
                                .small()
                                .icon(AssetIcon::FolderOpen)
                                .label("Torrent file")
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.send(Command::PickTorrentFile);
                                    cx.notify();
                                })),
                        )
                        .when(self.probing, |this| {
                            this.child(
                                Button::new("add-probe-cancel")
                                    .rounded(px(6.0))
                                    .ghost()
                                    .small()
                                    .label("Cancel")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        this.probing = false;
                                        this.probe_seq += 1;
                                        cx.notify();
                                    })),
                            )
                        })
                        .into_any_element(),
                ),
            )
            .child({
                // Profile picker: an explicit choice wins over host matching.
                let book = crate::profiles::ProfileBook::parse(&self.settings.download_profiles)
                    .unwrap_or_default();
                let mut row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.faint)
                            .child("Profile:"),
                    );
                let auto_active = self.add_profile.is_none();
                row = row.child(
                    Button::new("profile-auto")
                        .rounded(px(6.0))
                        .xsmall()
                        .compact()
                        .when(auto_active, |b| b.secondary())
                        .when(!auto_active, |b| b.ghost())
                        .label("Auto")
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.add_profile = None;
                            cx.notify();
                        })),
                );
                for (index, profile) in book.profiles.iter().enumerate() {
                    if profile.name.trim().is_empty() {
                        continue;
                    }
                    let name = profile.name.clone();
                    let active = self.add_profile.as_deref() == Some(name.as_str());
                    row = row.child(
                        Button::new(SharedString::from(format!("profile-pick-{index}")))
                            .rounded(px(6.0))
                            .xsmall()
                            .compact()
                            .when(active, |b| b.secondary())
                            .when(!active, |b| b.ghost())
                            .label(name.clone())
                            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                this.add_profile = Some(name.clone());
                                cx.notify();
                            })),
                    );
                }
                row
            })
            .child({
                let mut presets_row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.faint)
                            .child("Quick fill:"),
                    );
                for (id, label, url, name) in [
                    (
                        "preset-kernel",
                        "Linux Kernel .tar.xz",
                        "https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.12.4.tar.xz",
                        "linux-6.12.4.tar.xz",
                    ),
                    (
                        "preset-ubuntu",
                        "Ubuntu ISO",
                        "https://releases.ubuntu.com/24.04.2/ubuntu-24.04.2-desktop-amd64.iso",
                        "ubuntu-24.04.2-desktop-amd64.iso",
                    ),
                    (
                        "preset-blender",
                        "Blender .msi",
                        "https://download.blender.org/release/Blender4.3/blender-4.3.2-windows-x64.msi",
                        "Blender-4.3.2-windows-x64.msi",
                    ),
                ] {
                    presets_row = presets_row.child(
                        Button::new(id)
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .label(label)
                            .on_click(cx.listener(move |this: &mut Self, _, window, cx| {
                                let url_input = this.add_url.clone();
                                let name_input = this.add_name.clone();
                                set_input(&url_input, url, window, cx);
                                set_input(&name_input, name, window, cx);
                            })),
                    );
                }
                presets_row
            })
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
                    .child(checkbox_visual(palette, self.add_start_now, "add-start-now", self.reduce_motion)),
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

    fn render_batch_dialog(&mut self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let summary = crate::batch::summarize(&self.batch_entries);
        let selected_count =
            crate::batch::selected_urls(&self.batch_entries, &self.batch_selected).len();
        let busy = self.batch_busy;
        let add_label = match self.batch_progress {
            Some((done, total)) => format!("Adding {done} of {total}"),
            None => format!(
                "Add {selected_count} download{}",
                if selected_count == 1 { "" } else { "s" }
            ),
        };

        let toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                Button::new("batch-paste")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::Copy)
                    .label("Paste links")
                    .disabled(busy)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        match cx.read_from_clipboard().and_then(|item| item.text()) {
                            Some(text) => this.load_batch_text(&text),
                            None => this.push_notice(NoticeKind::Info, "The clipboard is empty"),
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("batch-file")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::FileText)
                    .label("Import TXT/CSV")
                    .disabled(busy)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.send(Command::PickBatchFile);
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("batch-clear")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .label("Clear list")
                    .disabled(self.batch_entries.is_empty() || busy)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.batch_entries.clear();
                        this.batch_selected.clear();
                        this.batch_progress = None;
                        cx.notify();
                    })),
            );

        let mut list = div()
            .id("batch-list")
            .flex()
            .flex_col()
            .max_h(px(260.0))
            .overflow_y_scroll()
            .track_scroll(&self.batch_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::BatchDialog,
                    event,
                    window,
                    cx,
                );
            }))
            .rounded_md()
            .border_1()
            .border_color(palette.border)
            .bg(palette.surface);
        if self.batch_entries.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .p_6()
                    .child(text_element(
                        "No links yet",
                        palette.text,
                        px(13.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(text_element(
                        "Paste a list, or import a .txt/.csv file. Each line can be a URL or a CSV row with a url column.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            );
        } else {
            for (index, entry) in self.batch_entries.iter().enumerate() {
                let selectable = entry.is_selectable();
                let checked = self.batch_selected.contains(&index);
                let (note, note_color) = match (entry.issue, entry.duplicate) {
                    (Some(issue), _) => (issue.label().to_string(), palette.danger),
                    (None, true) => ("Duplicate".to_string(), palette.warning),
                    (None, false) => (String::new(), palette.faint),
                };
                let shown = if entry.issue.is_some() {
                    entry.source.clone()
                } else {
                    entry.url.clone()
                };
                list = list.child(
                    div()
                        .id(SharedString::from(format!("batch-row-{index}")))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py(px(3.0))
                        .when(selectable, |this| {
                            this.cursor_pointer().hover(|style| style.bg(palette.hover))
                        })
                        .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                            if !selectable {
                                return;
                            }
                            if let Some(position) =
                                this.batch_selected.iter().position(|value| *value == index)
                            {
                                this.batch_selected.remove(position);
                            } else {
                                this.batch_selected.push(index);
                            }
                            cx.notify();
                        }))
                        .child(checkbox_visual(
                            palette,
                            checked,
                            "batch-entry",
                            self.reduce_motion,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family("Space Mono")
                                .text_xs()
                                .text_color(if selectable {
                                    palette.text
                                } else {
                                    palette.faint
                                })
                                .child(shown),
                        )
                        .when(!note.is_empty(), |this| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(note_color)
                                    .child(note),
                            )
                        }),
                );
            }
        }

        let dir_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.batch_dir.clone()).h(px(32.0))),
            )
            .child(
                Button::new("batch-browse")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::FolderOpen)
                    .label("Browse…")
                    .disabled(busy)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.send(Command::PickDirectory {
                            target: PickTarget::BatchDirectory,
                            default: Some(input_value(&this.batch_dir, cx)),
                        });
                    })),
            );

        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(palette.border_subtle)
            .child(text_element(
                if self.batch_entries.is_empty() {
                    "Nothing to add yet".to_string()
                } else {
                    format!("{} · {selected_count} selected", summary.describe())
                },
                palette.faint,
                px(12.0),
                FontWeight::NORMAL,
            ))
            .child(div().flex_1())
            .child(
                Button::new("batch-cancel")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .label("Cancel")
                    .disabled(busy)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.show_batch = false;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("batch-add")
                    .rounded(px(6.0))
                    .primary()
                    .small()
                    .icon(AssetIcon::Download)
                    .loading(busy)
                    .disabled(busy || selected_count == 0)
                    .label(add_label)
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.submit_batch(cx);
                    })),
            );

        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .child(toolbar)
                    .child(self.form_field(
                        palette,
                        "Destination folder",
                        Some("Leave empty to use the default folder from Settings"),
                        dir_row.into_any_element(),
                    ))
                    .child(list),
            )
            .child(footer);

        self.dialog_shell(
            palette,
            "Batch download",
            "Paste or import many links, review them, then add the selected ones.",
            px(760.0),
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
                                palette.faint
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_theme = value.to_string();
                        cx.notify();
                    }))
            };
        let channel_segment =
            |label: &'static str, value: &'static str, cx: &mut Context<Self>, this: &Self| {
                let selected = this.settings_update_channel == value;
                div()
                    .id(SharedString::from(format!("channel-{value}")))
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
                                palette.faint
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_update_channel = value.to_string();
                        cx.notify();
                    }))
            };
        let overlay_mode_segment =
            |label: &'static str, value: &'static str, cx: &mut Context<Self>, this: &Self| {
                let selected = this.settings_overlay_mode == value;
                div()
                    .id(SharedString::from(format!("overlay-mode-{value}")))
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
                                palette.faint
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_overlay_mode = value.to_string();
                        cx.notify();
                    }))
            };
        let overlay_corner_segment =
            |label: &'static str, value: &'static str, cx: &mut Context<Self>, this: &Self| {
                let selected = this.settings_overlay_corner == value;
                div()
                    .id(SharedString::from(format!("overlay-corner-{value}")))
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
                                palette.faint
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_overlay_corner = value.to_string();
                        cx.notify();
                    }))
            };
        let overlay_frost_segment =
            |label: &'static str, value: &'static str, cx: &mut Context<Self>, this: &Self| {
                let selected = this.settings_overlay_frost == value;
                div()
                    .id(SharedString::from(format!("overlay-frost-{value}")))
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
                                palette.faint
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_overlay_frost = value.to_string();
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

        // Left navigation: one entry per settings section.
        let sections: [(&str, &str); 10] = [
            ("general", "General"),
            ("downloads", "Downloads"),
            ("window", "Window & Tray"),
            ("appearance", "Appearance"),
            ("browser", "Browser"),
            ("notifications", "Notifications"),
            ("profiles", "Profiles"),
            ("rules", "Rules"),
            ("advanced", "Advanced"),
            ("about", "About"),
        ];
        let mut nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(176.0))
            .flex_shrink_0()
            .p_3()
            .border_r_1()
            .border_color(palette.border)
            .bg(palette.sidebar);
        for (id, label) in sections {
            let active = self.settings_section == id;
            nav = nav.child(
                div()
                    .id(SharedString::from(format!("setnav-{id}")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .py(px(7.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |this| this.bg(palette.accent))
                    .when(!active, |this| this.hover(|s| s.bg(palette.hover)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active {
                                palette.accent_fg
                            } else {
                                palette.text
                            })
                            .child(label.to_string()),
                    )
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        this.settings_section = id.to_string();
                        cx.notify();
                    })),
            );
        }

        let mut content = div()
            .id("settings-dialog-body")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .px_5()
            .py_4()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::Settings,
                    event,
                    window,
                    cx,
                );
            }));

        match self.settings_section.as_str() {
            "downloads" => {
                content = content
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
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
                                div().flex_1().min_w_0().child(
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
                                div().flex_1().min_w_0().child(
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
                    .child(self.form_field(
                        palette,
                        "Bandwidth by time",
                        Some("Comma separated HH:MM-HH:MM=KB/s. 0 = unlimited. Example: 22:00-06:00=2048, 09:00-18:00=512"),
                        Input::new(&self.set_bandwidth.clone())
                            .h(px(32.0))
                            .into_any_element(),
                    ))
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
                            .child(checkbox_visual(palette, self.settings_auto_extract, "auto-extract", self.reduce_motion)),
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
                            .child(checkbox_visual(palette, self.settings_scan, "scan", self.reduce_motion)),
                    );
            }
            "window" => {
                let toggle = |id: &'static str,
                              title: &'static str,
                              detail: &'static str,
                              value: bool,
                              cx: &mut Context<Self>| {
                    div()
                        .id(id)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                            match id {
                                "set-tray-close" => {
                                    this.settings_minimize_to_tray =
                                        !this.settings_minimize_to_tray;
                                    crate::services::tray::set_close_hides(
                                        this.settings_minimize_to_tray,
                                    );
                                }
                                "set-tray-start" => {
                                    this.settings_start_minimized = !this.settings_start_minimized
                                }
                                "set-tray-notify" => {
                                    this.settings_tray_notifications =
                                        !this.settings_tray_notifications
                                }
                                "set-tray-progress" => {
                                    this.settings_tray_progress = !this.settings_tray_progress
                                }
                                "set-tray-autostart" => {
                                    this.settings_start_with_windows =
                                        !this.settings_start_with_windows
                                }
                                _ => {}
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(text_element(
                                    title,
                                    palette.text,
                                    px(13.0),
                                    FontWeight::MEDIUM,
                                ))
                                .child(text_element(
                                    detail,
                                    palette.faint,
                                    px(12.0),
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(checkbox_visual(palette, value, id, self.reduce_motion))
                };
                content = content
                    .child(Self::section_label(palette, "WINDOW & SYSTEM TRAY"))
                    .child(toggle(
                        "set-tray-close",
                        "Minimize to system tray on close",
                        "Hide the window and keep downloads running in the background.",
                        self.settings_minimize_to_tray,
                        cx,
                    ))
                    .child(toggle(
                        "set-tray-start",
                        "Start minimized to tray",
                        "Open PDM with only the notification-area icon visible.",
                        self.settings_start_minimized,
                        cx,
                    ))
                    .child(Self::section_label(palette, "TRAY NOTIFICATIONS"))
                    .child(toggle(
                        "set-tray-notify",
                        "Show tray notifications",
                        "Native balloons for completed and failed downloads.",
                        self.settings_tray_notifications,
                        cx,
                    ))
                    .child(toggle(
                        "set-tray-progress",
                        "Show download progress in tray notifications",
                        "Include the percentage in completion and failure balloons.",
                        self.settings_tray_progress,
                        cx,
                    ))
                    .child(Self::section_label(palette, "STARTUP"))
                    .child(toggle(
                        "set-tray-autostart",
                        "Start PDM with Windows",
                        "Adds PDM to your user Run key. No administrator rights needed.",
                        self.settings_start_with_windows,
                        cx,
                    ));
            }
            "appearance" => {
                content = content
                    .child(Self::section_label(palette, "APPEARANCE"))
                    .child(
                        div().flex().flex_row().gap_1().child(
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
                    .child(Self::section_label(palette, "MOTION"))
                    .child(
                        div()
                            .id("set-motion-toggle")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.settings_reduce_motion = !this.settings_reduce_motion;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(text_element(
                                        "Reduce motion",
                                        palette.text,
                                        px(13.0),
                                        FontWeight::MEDIUM,
                                    ))
                                    .child(text_element(
                                        "Turns off panel, dialog, notice and loading animations. Download progress is unaffected.",
                                        palette.faint,
                                        px(12.0),
                                        FontWeight::NORMAL,
                                    )),
                            )
                            .child(checkbox_visual(
                                palette,
                                self.settings_reduce_motion,
                                "reduce-motion",
                                self.reduce_motion,
                            )),
                    )
                    .child(
                        div()
                            .id("set-scroll-toggle")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.settings_scroll_smooth = !this.settings_scroll_smooth;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(text_element(
                                        "Smooth scrolling",
                                        palette.text,
                                        px(13.0),
                                        FontWeight::MEDIUM,
                                    ))
                                    .child(text_element(
                                        "Ease mouse-wheel and trackpad scrolling in lists and dialogs. Turn off for instant, native scrolling.",
                                        palette.faint,
                                        px(12.0),
                                        FontWeight::NORMAL,
                                    )),
                            )
                            .child(checkbox_visual(
                                palette,
                                self.settings_scroll_smooth,
                                "scroll-smooth",
                                self.reduce_motion,
                            )),
                    );
            }
            "browser" => {
                content = content
                    .child(text_element(
                        "Browser extension",
                        palette.text,
                        px(13.0),
                        FontWeight::MEDIUM,
                    ))
                    .child(text_element(
                        "Capture downloads from Chrome, Edge, Brave, Chromium or Firefox straight into PDM. The extension is bundled with PDM. Click Install extension + host: PDM registers the native host and starts closed Chromium browsers with the extension loaded. Chrome 137+ and already-open browsers use guided Load unpacked setup: PDM opens the extensions page and folder. Firefox: about:debugging → This Firefox → Load Temporary Add-on → choose manifest.json in the extension folder.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(Self::section_label(palette, "DETECTED BROWSERS"))
                    .child(if self.browser_statuses.is_empty() {
                        text_element(
                            "Open Settings again to scan for installed browsers.",
                            palette.faint,
                            px(12.0),
                            FontWeight::NORMAL,
                        )
                    } else {
                        let mut rows = div().flex().flex_col();
                        for status in &self.browser_statuses {
                            let color = if !status.installed {
                                palette.faint
                            } else if status.registered {
                                palette.success
                            } else {
                                palette.warning
                            };
                            rows = rows.child(
                                div()
                                    .id(SharedString::from(format!("browser-row-{}", status.label)))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .h(px(26.0))
                                    .child(
                                        div()
                                            .size(px(8.0))
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(color),
                                    )
                                    .child(
                                        div()
                                            .w(px(132.0))
                                            .flex_shrink_0()
                                            .truncate()
                                            .text_sm()
                                            .text_color(if status.installed {
                                                palette.text
                                            } else {
                                                palette.faint
                                            })
                                            .child(status.label),
                                    )
                                    .child(
                                        div()
                                            .w(px(104.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(color)
                                            .child(status.state_label()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family("Space Mono")
                                            .text_xs()
                                            .text_color(palette.faint)
                                            .child(status.location.clone()),
                                    ),
                            );
                        }
                        rows.into_any_element()
                    })
                    .when(
                        self.browser_statuses
                            .iter()
                            .any(|status| status.installed && status.host_missing),
                        |this| {
                            this.child(text_element(
                                "pdm-native-host.exe is missing next to pdm.exe, so browser capture cannot work from this copy. Run the full PDM build (installer or portable zip, which includes pdm-native-host.exe) instead of the single pdm.exe file.",
                                palette.warning,
                                px(12.0),
                                FontWeight::MEDIUM,
                            ))
                        },
                    )
                    .when(
                        !self
                            .browser_statuses
                            .iter()
                            .any(|status| status.installed && status.host_missing)
                            && self
                                .browser_statuses
                                .iter()
                                .any(|status| status.needs_repair())
                            && crate::services::browsers::running_from_temp(),
                        |this| {
                            this.child(text_element(
                                "PDM is running from a temporary folder that changes every launch, so browser registration keeps pointing at a folder that gets cleaned up. Install PDM (setup) or move it to a permanent folder, then click Install extension + host.",
                                palette.warning,
                                px(12.0),
                                FontWeight::MEDIUM,
                            ))
                        },
                    )
                    .when(
                        self.browser_statuses
                            .iter()
                            .any(|status| status.needs_repair())
                            && !crate::services::browsers::running_from_temp(),
                        |this| {
                            this.child(text_element(
                                "A browser is installed but its host registration is missing or points at an older PDM build. Click Install extension + host, then reload the extension in that browser.",
                                palette.warning,
                                px(12.0),
                                FontWeight::MEDIUM,
                            ))
                        },
                    )
                    .child(text_element(
                        "PDM scans for Chrome, Edge, Firefox, Brave and Chromium at startup and repairs an outdated host registration automatically. It only writes per-user configuration: registry values for the Chromium browsers and Firefox, or a manifest in each browser's native-messaging folder on Linux and macOS. It never edits browser files or security settings. Flatpak and Snap browsers keep separate profile sandboxes; install the extension inside that sandbox instead.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("set-native-host")
                                    .rounded(px(6.0))
                                    .secondary()
                                    .small()
                                    .icon(AssetIcon::Puzzle)
                                    .label("Install extension + host")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        if let Some(dir) =
                                            crate::services::native_host::extension_dir()
                                        {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                dir.display().to_string(),
                                            ));
                                        }
                                        this.push_notice(
                                            NoticeKind::Info,
                                            "Installing the browser extension and host…",
                                        );
                                        this.send(Command::InstallNativeHost);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("set-native-host-manual")
                                    .rounded(px(6.0))
                                    .ghost()
                                    .small()
                                    .icon(AssetIcon::ExternalLink)
                                    .label("Open extensions page")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        match crate::services::browsers::open_manual_extension_setup()
                                        {
                                            Ok(note) => {
                                                if let Some(dir) = crate::services::native_host::extension_dir() {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        dir.display().to_string(),
                                                    ));
                                                }
                                                this.push_notice(NoticeKind::Info, note);
                                            }
                                            Err(err) => {
                                                this.push_notice(NoticeKind::Error, err)
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
            }
            "notifications" => {
                content = content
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
                            .child(checkbox_visual(palette, self.settings_notifications, "notifications", self.reduce_motion)),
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
                    );
            }
            "rules" => {
                content = content
                    .child(Self::section_label(palette, "DOWNLOAD RULES"))
                    .child(text_element(
                        "Rules run when a download is added. The first matching rule sets the folder, file name or category. A rule never overwrites a file and never leaves the download folder unless it gives an absolute path.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ));
                if let Some(error) = &self.rule_error {
                    content = content.child(text_element(
                        error.clone(),
                        palette.danger,
                        px(12.0),
                        FontWeight::MEDIUM,
                    ));
                }

                // Preview against the selected download, before saving.
                if let Some(item) = self.focused_download() {
                    let set = crate::rules::RuleSet {
                        rules: self.rule_draft.clone(),
                    };
                    let url = item.final_url.as_deref().unwrap_or(&item.url);
                    let line = match set.first_match(url, &item.file_name) {
                        Some(outcome) if !outcome.description.is_empty() => format!(
                            "Preview for {}: rule {} → {}",
                            item.file_name,
                            outcome.index + 1,
                            outcome.description
                        ),
                        Some(outcome) => format!(
                            "Preview for {}: rule {} matches but changes nothing",
                            item.file_name,
                            outcome.index + 1
                        ),
                        None => format!("Preview for {}: no rule matches", item.file_name),
                    };
                    content = content.child(
                        div()
                            .p_3()
                            .rounded_md()
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.surface)
                            .font_family("Space Mono")
                            .text_xs()
                            .text_color(palette.faint)
                            .child(line),
                    );
                }

                // Existing rules, in priority order.
                let mut rows = div().flex().flex_col().gap_1();
                if self.rule_draft.is_empty() {
                    rows = rows.child(text_element(
                        "No rules yet.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ));
                }
                for (index, rule) in self.rule_draft.iter().enumerate() {
                    let enabled = rule.enabled;
                    let summary = rule.action_summary();
                    let action = if summary.is_empty() {
                        "no action".to_string()
                    } else {
                        summary
                    };
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("rule-{index}")))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .py(px(3.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("rule-toggle-{index}")))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                        if let Some(rule) = this.rule_draft.get_mut(index) {
                                            rule.enabled = !rule.enabled;
                                        }
                                        cx.notify();
                                    }))
                                    .child(checkbox_visual(
                                        palette,
                                        enabled,
                                        &format!("rule-{index}"),
                                        self.reduce_motion,
                                    )),
                            )
                            .child(
                                div()
                                    .w(px(24.0))
                                    .flex_shrink_0()
                                    .font_family("Space Mono")
                                    .text_xs()
                                    .text_color(palette.faint)
                                    .child(format!("#{}", index + 1)),
                            )
                            .child(
                                div()
                                    .w(px(86.0))
                                    .flex_shrink_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(palette.text)
                                    .child(rule.field.label()),
                            )
                            .child(
                                div()
                                    .w(px(150.0))
                                    .flex_shrink_0()
                                    .truncate()
                                    .font_family("Space Mono")
                                    .text_xs()
                                    .text_color(palette.text)
                                    .child(rule.pattern.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(palette.faint)
                                    .child(action),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rule-up-{index}")))
                                    .rounded(px(4.0))
                                    .ghost()
                                    .xsmall()
                                    .compact()
                                    .label("↑")
                                    .disabled(index == 0)
                                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                        if index > 0 && index < this.rule_draft.len() {
                                            this.rule_draft.swap(index, index - 1);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rule-down-{index}")))
                                    .rounded(px(4.0))
                                    .ghost()
                                    .xsmall()
                                    .compact()
                                    .label("↓")
                                    .disabled(index + 1 >= self.rule_draft.len())
                                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                        if index + 1 < this.rule_draft.len() {
                                            this.rule_draft.swap(index, index + 1);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rule-del-{index}")))
                                    .rounded(px(4.0))
                                    .ghost()
                                    .xsmall()
                                    .compact()
                                    .icon(AssetIcon::Trash)
                                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                        if index < this.rule_draft.len() {
                                            this.rule_draft.remove(index);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
                }
                content = content
                    .child(rows)
                    .child(Self::section_label(palette, "ADD A RULE"));

                let mut fields_row = div().flex().flex_row().flex_wrap().gap_1();
                for field in crate::rules::RuleField::ALL {
                    let active = self.rule_field == field;
                    fields_row = fields_row.child(
                        Button::new(SharedString::from(format!("rule-field-{}", field.key())))
                            .rounded(px(6.0))
                            .xsmall()
                            .when(active, |button| button.secondary())
                            .when(!active, |button| button.ghost())
                            .label(field.label())
                            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                this.rule_field = field;
                                cx.notify();
                            })),
                    );
                }
                content = content
                    .child(fields_row)
                    .child(
                        self.form_field(
                            palette,
                            "Pattern",
                            Some("Domain, extension without the dot, URL text, or file-name text"),
                            Input::new(&self.rule_pattern.clone())
                                .h(px(32.0))
                                .into_any_element(),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Folder (optional)",
                                        Some(
                                            "Absolute path, or a subfolder of the download folder",
                                        ),
                                        Input::new(&self.rule_folder.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Rename (optional)",
                                        Some("{name}, {ext}, {domain}, {date}"),
                                        Input::new(&self.rule_rename.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .items_end()
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Category (optional)",
                                        Some("Must match an existing category name"),
                                        Input::new(&self.rule_category.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                Button::new("rule-add")
                                    .rounded(px(6.0))
                                    .primary()
                                    .small()
                                    .icon(AssetIcon::Plus)
                                    .label("Add rule")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        let pattern =
                                            input_value(&this.rule_pattern, cx).trim().to_string();
                                        if pattern.is_empty() {
                                            this.rule_error =
                                                Some("A rule needs a pattern".to_string());
                                            cx.notify();
                                            return;
                                        }
                                        let folder =
                                            input_value(&this.rule_folder, cx).trim().to_string();
                                        if folder.contains("..") {
                                            this.rule_error =
                                                Some("A folder cannot contain '..'".to_string());
                                            cx.notify();
                                            return;
                                        }
                                        this.rule_draft.push(crate::rules::Rule {
                                            enabled: true,
                                            field: this.rule_field,
                                            pattern,
                                            folder,
                                            rename: input_value(&this.rule_rename, cx)
                                                .trim()
                                                .to_string(),
                                            category: input_value(&this.rule_category, cx)
                                                .trim()
                                                .to_string(),
                                        });
                                        this.rule_error = None;
                                        cx.notify();
                                    })),
                            ),
                    );

                // Recent automatic actions, newest first.
                let activity = crate::services::paths::AppPaths::resolve()
                    .ok()
                    .and_then(|paths| {
                        paths
                            .database
                            .parent()
                            .map(|dir| crate::rules::recent_activity(dir, 8))
                    })
                    .unwrap_or_default();
                if !activity.is_empty() {
                    content =
                        content.child(Self::section_label(palette, "RECENT AUTOMATIC ACTIONS"));
                    for entry in activity {
                        let when = entry.at.get(..16).unwrap_or(&entry.at).to_string();
                        content = content.child(
                            div()
                                .font_family("Space Mono")
                                .text_xs()
                                .text_color(palette.faint)
                                .child(format!(
                                    "{} · rule {} · {} · {}",
                                    when, entry.rule, entry.file_name, entry.action
                                )),
                        );
                    }
                }
            }
            "profiles" => {
                content = content
                    .child(Self::section_label(palette, "DOWNLOAD PROFILES"))
                    .child(text_element(
                        "A profile supplies connections, a speed limit, a folder and a category. The first profile whose hosts match a link wins. Values you type in the add dialog still override it.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ));
                if let Some(error) = &self.profile_error {
                    content = content.child(text_element(
                        error.clone(),
                        palette.danger,
                        px(12.0),
                        FontWeight::MEDIUM,
                    ));
                }
                let mut rows = div().flex().flex_col().gap_1();
                if self.profile_draft.is_empty() {
                    rows = rows.child(text_element(
                        "No profiles yet.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ));
                }
                for (index, profile) in self.profile_draft.iter().enumerate() {
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("profile-{index}")))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .py(px(3.0))
                            .child(
                                div()
                                    .w(px(150.0))
                                    .flex_shrink_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(palette.text)
                                    .child(profile.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(palette.faint)
                                    .child(profile.summary()),
                            )
                            .child(
                                Button::new(SharedString::from(format!("profile-del-{index}")))
                                    .rounded(px(4.0))
                                    .ghost()
                                    .xsmall()
                                    .compact()
                                    .icon(AssetIcon::Trash)
                                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                        if index < this.profile_draft.len() {
                                            this.profile_draft.remove(index);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
                }
                content = content
                    .child(rows)
                    .child(Self::section_label(palette, "ADD A PROFILE"));
                content = content
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Name",
                                        None,
                                        Input::new(&self.profile_name.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Hosts",
                                        Some("Comma separated. Empty matches every host."),
                                        Input::new(&self.profile_hosts.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Connections",
                                        None,
                                        Input::new(&self.profile_connections.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Speed limit",
                                        Some("KB/s. Empty = none."),
                                        Input::new(&self.profile_speed.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Folder",
                                        Some("Absolute path. Empty = default."),
                                        Input::new(&self.profile_dir.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .items_end()
                            .child(
                                div().flex_1().min_w_0().child(
                                    self.form_field(
                                        palette,
                                        "Category",
                                        Some("Must match an existing category name"),
                                        Input::new(&self.profile_category.clone())
                                            .h(px(32.0))
                                            .into_any_element(),
                                    ),
                                ),
                            )
                            .child(
                                Button::new("profile-add")
                                    .rounded(px(6.0))
                                    .primary()
                                    .small()
                                    .icon(AssetIcon::Plus)
                                    .label("Add profile")
                                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                        let name =
                                            input_value(&this.profile_name, cx).trim().to_string();
                                        if name.is_empty() {
                                            this.profile_error =
                                                Some("A profile needs a name".to_string());
                                            cx.notify();
                                            return;
                                        }
                                        let directory =
                                            input_value(&this.profile_dir, cx).trim().to_string();
                                        if !directory.is_empty()
                                            && !std::path::Path::new(&directory).is_absolute()
                                        {
                                            this.profile_error = Some(
                                                "The folder must be an absolute path".to_string(),
                                            );
                                            cx.notify();
                                            return;
                                        }
                                        this.profile_draft.push(crate::profiles::Profile {
                                            name,
                                            hosts: input_value(&this.profile_hosts, cx)
                                                .trim()
                                                .to_string(),
                                            connections: input_value(&this.profile_connections, cx)
                                                .trim()
                                                .parse::<u32>()
                                                .ok()
                                                .map(|value| value.clamp(1, 64)),
                                            speed_limit: input_value(&this.profile_speed, cx)
                                                .trim()
                                                .parse::<u64>()
                                                .ok()
                                                .filter(|value| *value > 0)
                                                .map(|kb| kb.saturating_mul(1024)),
                                            directory,
                                            category: input_value(&this.profile_category, cx)
                                                .trim()
                                                .to_string(),
                                        });
                                        this.profile_error = None;
                                        cx.notify();
                                    })),
                            ),
                    );
            }
            "advanced" => {
                content = content
                    .child(Self::section_label(palette, "NETWORK"))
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
                    );
                content = content
                    .child(Self::section_label(palette, "RELIABILITY"))
                    .child(
                        div()
                            .id("auto-retry-toggle")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.settings_auto_retry = !this.settings_auto_retry;
                                cx.notify();
                            }))
                            .child(checkbox_visual(palette, self.settings_auto_retry, "auto-retry", self.reduce_motion))
                            .child(text_element(
                                "Retry failed downloads automatically",
                                palette.text,
                                px(13.0),
                                FontWeight::MEDIUM,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(self.form_field(
                                palette,
                                "Tries per download",
                                Some("1 to 10. The wait grows after each try."),
                                Input::new(&self.set_retry_attempts.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            )))
                            .child(div().flex_1().min_w_0().child(self.form_field(
                                palette,
                                "Stall timeout (seconds)",
                                Some("Restart a transfer that moves no bytes. 0 turns this off."),
                                Input::new(&self.set_stall_secs.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ))),
                    );
                if let Some(info) = &info {
                    content = content
                        .child(Self::section_label(palette, "DIAGNOSTICS"))
                        .child(field_row(palette, "Database", &info.database_path))
                        .child(field_row(palette, "Logs", &info.log_directory));
                }
            }
            "about" => {
                if let Some(info) = &info {
                    content = content
                        .child(Self::section_label(palette, "ABOUT"))
                        .child(field_row(palette, "Version", &info.version))
                        .child(field_row(palette, "Operating system", &info.os));
                }
                content = content.child(Self::section_label(palette, "UPDATES"));
                let current_version = self
                    .info
                    .as_ref()
                    .map(|info| info.version.clone())
                    .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
                content = content.child(field_row(palette, "Current version", &current_version));
                if !self.update_latest_version.is_empty() {
                    content = content.child(field_row(
                        palette,
                        "Latest version",
                        &self.update_latest_version.clone(),
                    ));
                }
                match self.update_state {
                    UpdateUiState::Idle => {
                        content = content.child(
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
                        content = content.child(
                            div()
                                .pt_1()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(ui::animations::loading::spinner_element(
                                    palette.primary,
                                    px(16.0),
                                    ui::animations::loading::should_animate(
                                        ui::animations::updater::uses_spinner(&self.update_state),
                                        self.reduce_motion,
                                    ),
                                    SharedString::from(format!(
                                        "update-{}-spinner",
                                        ui::animations::updater::state_key(&self.update_state)
                                    )),
                                ))
                                .child(text_element(
                                    "Checking for updates…",
                                    palette.faint,
                                    px(12.0),
                                    FontWeight::NORMAL,
                                )),
                        );
                    }
                    UpdateUiState::UpToDate => {
                        let newer_than_release = !self.update_latest_version.is_empty()
                            && crate::update::manifest::is_newer(
                                &self.update_latest_version,
                                &current_version,
                            )
                            .unwrap_or(false);
                        let message = if newer_than_release {
                            format!(
                                "You're running a newer version than the latest release ({}).",
                                self.update_latest_version
                            )
                        } else if self.update_latest_version.is_empty() {
                            "You're using the latest version.".to_string()
                        } else {
                            format!(
                                "You're using the latest version ({}).",
                                self.update_latest_version
                            )
                        };
                        content = content
                            .child(text_element(
                                message,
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
                        let fraction = self.update_fraction_smooth() as f64;
                        content = content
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
                            content = content.child(
                                div()
                                    .max_h(px(96.0))
                                    .overflow_hidden()
                                    .text_xs()
                                    .text_color(palette.faint)
                                    .child(self.update_notes.clone()),
                            );
                        }
                        if self.update_downloaded > 0 {
                            content = content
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
                        content = content.child(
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
                        let fraction = self.update_fraction_smooth() as f64;
                        content = content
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
                        content = content.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(ui::animations::loading::spinner_element(
                                    palette.primary,
                                    px(16.0),
                                    ui::animations::loading::should_animate(
                                        ui::animations::updater::uses_spinner(&self.update_state),
                                        self.reduce_motion,
                                    ),
                                    SharedString::from(format!(
                                        "update-{}-spinner",
                                        ui::animations::updater::state_key(&self.update_state)
                                    )),
                                ))
                                .child(text_element(
                                    "Verifying download…",
                                    palette.faint,
                                    px(12.0),
                                    FontWeight::NORMAL,
                                )),
                        );
                    }
                    UpdateUiState::Ready => {
                        content = content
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
                        content = content
                            .child(self.bar_view(
                                cx,
                                SharedString::from(format!(
                                    "update-{}-bar",
                                    ui::animations::updater::state_key(&self.update_state)
                                )),
                                palette.border,
                                palette.primary,
                                px(6.0),
                                ui::animations::loading::should_animate(
                                    ui::animations::updater::uses_indeterminate(&self.update_state),
                                    self.reduce_motion,
                                ),
                            ))
                            .child(text_element(
                                "Installing update…",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            ));
                    }
                    UpdateUiState::Failed => {
                        content = content.child(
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
                content = content
                    .child(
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
                            .child(checkbox_visual(palette, self.settings_auto_check, "auto-check", self.reduce_motion)),
                    )
                    .child(Self::section_label(palette, "UPDATE CHANNEL"))
                    .child(
                        div().flex().flex_row().gap_1().child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_1()
                                .border_1()
                                .border_color(palette.border)
                                .rounded_md()
                                .p_1()
                                .bg(palette.surface)
                                .child(channel_segment("Release", "release", cx, self))
                                .child(channel_segment("Prerelease", "prerelease", cx, self))
                                .child(channel_segment("Beta", "beta", cx, self))
                                .child(channel_segment("Alpha", "alpha", cx, self)),
                        ),
                    )
                    .child(text_element(
                        "Beta, alpha and prerelease builds may be unstable.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(Self::section_label(palette, "LICENSES"))
                    .child(text_element(
                        "PDM is free and open source under the MIT License.",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ))
                    .child(text_element(
                        "Interface icons by Lucide (ISC License). GPUI framework by Zed Industries (Apache-2.0).",
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    ));
            }
            _ => {
                // General (default).
                content = content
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
                            .child(checkbox_visual(palette, self.settings_auto_start, "auto-start", self.reduce_motion)),
                    )
                    .child(
                        div()
                            .id("set-overlay-toggle")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.settings_download_overlay = !this.settings_download_overlay;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(text_element(
                                        "Frosted download overlay",
                                        palette.text,
                                        px(13.0),
                                        FontWeight::MEDIUM,
                                    ))
                                    .child(text_element(
                                        "A frosted download bubble with up to 10 active downloads. Pop it out to float, drag it anywhere, and keep it above other windows.",
                                        palette.faint,
                                        px(12.0),
                                        FontWeight::NORMAL,
                                    )),
                            )
                            .child(checkbox_visual(palette, self.settings_download_overlay, "dl-overlay", self.reduce_motion)),
                    )
                    .when(self.settings_download_overlay, |this| {
                        this.child(Self::section_label(palette, "FLOATING DOCK"))
                            .child(text_element(
                                "Docked stays in PDM. Floating opens a movable always-on-top window. Pill starts collapsed at the dock corner.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            ))
                            .child(
                                div().flex().flex_row().gap_1().child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1()
                                        .border_1()
                                        .border_color(palette.border)
                                        .rounded_md()
                                        .p_1()
                                        .bg(palette.surface)
                                        .child(overlay_mode_segment("Docked", "docked", cx, self))
                                        .child(overlay_mode_segment(
                                            "Floating",
                                            "floating",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_mode_segment("Pill", "pill", cx, self)),
                                ),
                            )
                            .child(text_element(
                                "Dock corner for the in-app overlay and first floating placement. Changing it resets the saved floating position.",
                                palette.faint,
                                px(12.0),
                                FontWeight::NORMAL,
                            ))
                            .child(
                                div().flex().flex_row().flex_wrap().gap_1().child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap_1()
                                        .border_1()
                                        .border_color(palette.border)
                                        .rounded_md()
                                        .p_1()
                                        .bg(palette.surface)
                                        .child(overlay_corner_segment(
                                            "Bottom right",
                                            "bottom_right",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_corner_segment(
                                            "Bottom left",
                                            "bottom_left",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_corner_segment(
                                            "Top right",
                                            "top_right",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_corner_segment(
                                            "Top left",
                                            "top_left",
                                            cx,
                                            self,
                                        )),
                                ),
                            )
                            .child(Self::section_label(palette, "FROST STRENGTH"))
                            .child(
                                div().flex().flex_row().gap_1().child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1()
                                        .border_1()
                                        .border_color(palette.border)
                                        .rounded_md()
                                        .p_1()
                                        .bg(palette.surface)
                                        .child(overlay_frost_segment(
                                            "Subtle",
                                            "subtle",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_frost_segment(
                                            "Standard",
                                            "standard",
                                            cx,
                                            self,
                                        ))
                                        .child(overlay_frost_segment("Heavy", "heavy", cx, self)),
                                ),
                            )
                    })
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
                                        "When you copy a download link, PDM shows a quiet notice. Ctrl+N opens it prefilled. Nothing leaves your machine.",
                                        palette.faint,
                                        px(12.0),
                                        FontWeight::NORMAL,
                                    )),
                            )
                            .child(checkbox_visual(palette, self.settings_clipboard, "clipboard", self.reduce_motion)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(self.form_field(
                                palette,
                                "Offer links only from these hosts",
                                Some("Comma separated. Empty offers any host."),
                                Input::new(&self.set_clipboard_hosts.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            )))
                            .child(div().flex_1().min_w_0().child(self.form_field(
                                palette,
                                "Offer only these file extensions",
                                Some("Comma separated, e.g. zip, mkv, iso. Empty accepts any."),
                                Input::new(&self.set_clipboard_ext.clone())
                                    .h(px(32.0))
                                    .into_any_element(),
                            ))),
                    );
            }
        }

        if let Some(error) = &self.settings_error.clone() {
            content = content.child(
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

        let _ = theme_choice;

        // Section-switch fade/slide (keyed by section so it replays per tab).
        let content = ui::animations::transition::enter(
            content,
            SharedString::from(format!("settings-section-{}", self.settings_section)),
            motion::TAB_MS,
            self.reduce_motion,
            6.0,
        );

        let body = div()
            .id("settings-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(nav)
                    .child(content),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(palette.border_subtle)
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
            px(760.0),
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
            .track_scroll(&self.history_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    ui::animations::scroll::ScrollKind::HistoryDialog,
                    event,
                    window,
                    cx,
                );
            }))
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
                    .child(checkbox_visual(
                        palette,
                        self.delete_files,
                        "delete-files",
                        self.reduce_motion,
                    )),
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
            .w(px(216.0))
            .p_1()
            .rounded(px(8.0))
            .border_1()
            .border_color(palette.border)
            .bg(palette.surface_raised)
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
                    .h(px(28.0))
                    .px_2()
                    .rounded(px(5.0))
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
        menu = menu.child(div().h(px(1.0)).my_1().bg(palette.border_subtle));
        menu = item_row(menu, "Remove", AssetIcon::Trash, true, cx, "remove");

        div()
            .id("context-menu-overlay")
            .absolute()
            .inset_0()
            .occlude()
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
                    }))
                    // Opacity-only entrance: the card is absolutely
                    // positioned, so no offset animation here.
                    .with_animation(
                        "context-menu-enter",
                        Animation::new(motion::duration(motion::DROPDOWN_MS, self.reduce_motion))
                            .with_easing(motion::ease_out_cubic),
                        |this, delta| this.opacity(delta),
                    ),
            )
            .into_any_element()
    }

    fn render_notices(
        &mut self,
        palette: &Palette,
        has_inline_overlay: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut stack = div()
            .id("notices")
            .absolute()
            .when(has_inline_overlay, |this| this.top(px(96.0)))
            .when(!has_inline_overlay, |this| this.bottom(px(42.0)))
            .right_4()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(340.0))
            .max_w_full();

        for notice in self.notices.clone() {
            let notice_id = notice.id;
            let phase = ui::animations::notification::phase(
                notice.at.elapsed(),
                notice.exiting_since.map(|t| t.elapsed()),
                self.reduce_motion,
            );
            if phase == ui::animations::notification::NoticePhase::Gone {
                continue;
            }
            let (color, icon) = match notice.kind {
                NoticeKind::Success => (palette.success, AssetIcon::CircleCheck),
                NoticeKind::Error => (palette.danger, AssetIcon::CircleAlert),
                NoticeKind::Info => (palette.info, AssetIcon::Info),
            };
            let message = notice.message.clone();
            let card = div()
                .id(SharedString::from(format!("notice-{notice_id}")))
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(palette.border)
                .bg(palette.surface_raised)
                .shadow_lg()
                .child(icon_element(icon, color, px(18.0)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(palette.text)
                        .child(message),
                )
                .child(
                    Button::new(SharedString::from(format!("notice-close-{notice_id}")))
                        .rounded(px(6.0))
                        .ghost()
                        .xsmall()
                        .compact()
                        .icon(AssetIcon::X)
                        .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                            if let Some(n) = this.notices.iter_mut().find(|n| n.id == notice_id)
                                && n.exiting_since.is_none()
                            {
                                n.exiting_since = Some(Instant::now());
                            }
                            cx.notify();
                        })),
                );
            let card: AnyElement = if let Some(since) = notice.exiting_since {
                ui::animations::transition::fade_out(
                    card,
                    SharedString::from(format!("notice-exit-{notice_id}-{since:?}")),
                    motion::BASE_MS,
                    self.reduce_motion,
                )
                .into_any_element()
            } else {
                card.with_animation(
                    SharedString::from(format!("notice-enter-{notice_id}")),
                    Animation::new(motion::duration(motion::TOAST_MS, self.reduce_motion))
                        .with_easing(motion::ease_out_cubic),
                    |this, delta| this.opacity(delta).relative().top(px((1.0 - delta) * 10.0)),
                )
                .into_any_element()
            };
            stack = stack.child(card);
        }
        stack.into_any_element()
    }
}

fn checkbox_visual(palette: &Palette, checked: bool, key: &str, reduced: bool) -> AnyElement {
    let (from_bg, to_bg) = if checked {
        (palette.background, palette.primary)
    } else {
        (palette.primary, palette.background)
    };
    let (from_border, to_border) = if checked {
        (palette.border, palette.primary)
    } else {
        (palette.primary, palette.border)
    };
    div()
        .size(px(16.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(from_border)
        .bg(from_bg)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when(checked, |this| {
            this.child(icon_element(AssetIcon::Check, palette.primary_fg, px(11.0)))
        })
        // Short color settle on toggle, keyed by state; reduced motion
        // collapses to one frame.
        .with_animation(
            SharedString::from(format!("check-{key}-{checked}")),
            Animation::new(motion::duration(motion::FAST_MS, reduced))
                .with_easing(motion::ease_out_cubic),
            move |this, delta| {
                this.bg(ui::animations::interaction::lerp_color(from_bg, to_bg, delta))
                    .border_color(ui::animations::interaction::lerp_color(
                        from_border,
                        to_border,
                        delta,
                    ))
            },
        )
        .into_any_element()
}
