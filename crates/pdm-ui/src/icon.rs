//! Lucide-style line icons (ISC, see LICENSE-LUCIDE) rendered via gpui img.

use gpui::prelude::*;
use gpui::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    ArrowUp,
    Check,
    CircleAlert,
    CircleCheck,
    CirclePause,
    Clock,
    CloudDownload,
    CloudUpload,
    Copy,
    Download,
    DownloadTray,
    ExternalLink,
    File,
    FileArchive,
    FileCode,
    FileCog,
    FileImage,
    FileMusic,
    FileText,
    Film,
    FolderOpen,
    Gauge,
    Inbox,
    Info,
    ListChecks,
    LoaderCircle,
    Minus,
    Moon,
    PanelLeftClose,
    PanelLeftOpen,
    Pause,
    Play,
    Plus,
    Puzzle,
    RefreshCw,
    Search,
    Settings,
    SpinnerArc,
    Square,
    Sun,
    Tag,
    Trash,
    UploadTray,
    X,
}

impl IconName {
    pub fn path(self) -> &'static str {
        match self {
            Self::ArrowUp => "icons/arrow-up.svg",
            Self::Check => "icons/check.svg",
            Self::CircleAlert => "icons/circle-alert.svg",
            Self::CircleCheck => "icons/circle-check.svg",
            Self::CirclePause => "icons/circle-pause.svg",
            Self::Clock => "icons/clock.svg",
            Self::CloudDownload => "icons/cloud-download.svg",
            Self::CloudUpload => "icons/cloud-upload.svg",
            Self::Copy => "icons/copy.svg",
            Self::Download => "icons/download.svg",
            Self::DownloadTray => "icons/download-tray.svg",
            Self::ExternalLink => "icons/external-link.svg",
            Self::File => "icons/file.svg",
            Self::FileArchive => "icons/file-archive.svg",
            Self::FileCode => "icons/file-code.svg",
            Self::FileCog => "icons/file-cog.svg",
            Self::FileImage => "icons/file-image.svg",
            Self::FileMusic => "icons/file-music.svg",
            Self::FileText => "icons/file-text.svg",
            Self::Film => "icons/film.svg",
            Self::FolderOpen => "icons/folder-open.svg",
            Self::Gauge => "icons/gauge.svg",
            Self::Inbox => "icons/inbox.svg",
            Self::Info => "icons/info.svg",
            Self::ListChecks => "icons/list-checks.svg",
            Self::LoaderCircle => "icons/loader-circle.svg",
            Self::Minus => "icons/minus.svg",
            Self::Moon => "icons/moon.svg",
            Self::PanelLeftClose => "icons/panel-left-close.svg",
            Self::PanelLeftOpen => "icons/panel-left-open.svg",
            Self::Pause => "icons/pause.svg",
            Self::Play => "icons/play.svg",
            Self::Plus => "icons/plus.svg",
            Self::Puzzle => "icons/puzzle.svg",
            Self::RefreshCw => "icons/refresh-cw.svg",
            Self::Search => "icons/search.svg",
            Self::Settings => "icons/settings.svg",
            Self::SpinnerArc => "icons/spinner-arc.svg",
            Self::Square => "icons/square.svg",
            Self::Sun => "icons/sun.svg",
            Self::Tag => "icons/tag.svg",
            Self::Trash => "icons/trash.svg",
            Self::UploadTray => "icons/upload-tray.svg",
            Self::X => "icons/x.svg",
        }
    }

    pub const ALL: &[IconName] = &[
        Self::ArrowUp,
        Self::Check,
        Self::CircleAlert,
        Self::CircleCheck,
        Self::CirclePause,
        Self::Clock,
        Self::CloudDownload,
        Self::CloudUpload,
        Self::Copy,
        Self::Download,
        Self::DownloadTray,
        Self::ExternalLink,
        Self::File,
        Self::FileArchive,
        Self::FileCode,
        Self::FileCog,
        Self::FileImage,
        Self::FileMusic,
        Self::FileText,
        Self::Film,
        Self::FolderOpen,
        Self::Gauge,
        Self::Inbox,
        Self::Info,
        Self::ListChecks,
        Self::LoaderCircle,
        Self::Minus,
        Self::Moon,
        Self::PanelLeftClose,
        Self::PanelLeftOpen,
        Self::Pause,
        Self::Play,
        Self::Plus,
        Self::Puzzle,
        Self::RefreshCw,
        Self::Search,
        Self::Settings,
        Self::SpinnerArc,
        Self::Square,
        Self::Sun,
        Self::Tag,
        Self::Trash,
        Self::UploadTray,
        Self::X,
    ];
}

/// Tintable SVG icon element.
#[derive(IntoElement)]
pub struct Icon {
    icon: IconName,
    color: Option<Hsla>,
    size: Pixels,
}

impl Icon {
    pub fn new(icon: IconName) -> Self {
        Self {
            icon,
            color: Some(white()),
            size: px(16.0),
        }
    }

    pub fn text_color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Inherit the parent element's text color (including hover/active states).
    pub fn inherit_color(mut self) -> Self {
        self.color = None;
        self
    }

    pub fn w(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn h(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        // `svg()` (not `img()`) so the element's text color tints the
        // `currentColor` strokes instead of baking them black.
        let el = gpui::svg().path(self.icon.path()).w(self.size).h(self.size);
        match self.color {
            Some(color) => el.text_color(color),
            None => el,
        }
    }
}
