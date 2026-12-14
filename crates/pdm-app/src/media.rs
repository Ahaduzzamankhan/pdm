//! Recognise media links: site pages, HLS and DASH manifests.
//!
//! Pure URL classification, so it is cheap enough to run on every keystroke
//! and on every incoming browser capture. HLS/DASH manifests and site pages
//! need the yt-dlp + ffmpeg pipeline; plain files stay on the HTTP engine.

use url::Url;

/// Default yt-dlp selector: best MP4 video plus M4A audio, else best single
/// file. Shared by the add dialog and by automatic routing.
pub const DEFAULT_FORMAT: &str = "bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/best";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// A plain file the HTTP/FTP engine can fetch.
    File,
    /// `.m3u8` playlist: many small segments.
    Hls,
    /// `.mpd` manifest.
    Dash,
    /// A page on a known video site.
    VideoPage,
    /// A magnet link or a `.torrent` file.
    Torrent,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Hls => "HLS stream",
            Self::Dash => "DASH stream",
            Self::VideoPage => "Video page",
            Self::Torrent => "Torrent",
        }
    }

    /// True when the download must go through yt-dlp.
    pub fn uses_media_pipeline(self) -> bool {
        matches!(self, Self::Hls | Self::Dash | Self::VideoPage)
    }
}

/// Hosts whose normal pages are videos, not files. Stored without `www.`.
const VIDEO_HOSTS: &[&str] = &[
    "youtube.com",
    "music.youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "vimeo.com",
    "tiktok.com",
    "instagram.com",
    "twitter.com",
    "x.com",
    "twitch.tv",
    "dailymotion.com",
    "reddit.com",
    "soundcloud.com",
    "facebook.com",
    "fb.watch",
    "bilibili.com",
    "rumble.com",
    "odysee.com",
];

pub fn classify(url: &str) -> MediaKind {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return MediaKind::File;
    };
    match parsed.scheme() {
        "magnet" | "torrent" => return MediaKind::Torrent,
        "file" => {
            if parsed.path().to_ascii_lowercase().ends_with(".torrent") {
                return MediaKind::Torrent;
            }
            return MediaKind::File;
        }
        _ => {}
    }
    let path = parsed.path().to_ascii_lowercase();
    if path.ends_with(".torrent") {
        return MediaKind::Torrent;
    }
    if path.ends_with(".m3u8") {
        return MediaKind::Hls;
    }
    if path.ends_with(".mpd") {
        return MediaKind::Dash;
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let is_video_host = VIDEO_HOSTS
        .iter()
        .any(|known| host == *known || host.ends_with(&format!(".{known}")));
    if is_video_host {
        MediaKind::VideoPage
    } else {
        MediaKind::File
    }
}

/// A readable title for a media link, used when yt-dlp has not reported one
/// yet (for example a direct `.m3u8` link).
pub fn title_from_url(url: &str) -> String {
    let name = Url::parse(url.trim())
        .ok()
        .and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|mut segments| segments.next_back().map(str::to_string))
        })
        .filter(|segment| !segment.is_empty())
        .unwrap_or_default();
    let name = name
        .trim_end_matches('/')
        .rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or(name);
    if name.trim().is_empty() {
        "video".to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hls_and_dash_manifests_are_streams() {
        assert_eq!(
            classify("https://cdn.test/live/index.m3u8?token=1"),
            MediaKind::Hls
        );
        assert_eq!(classify("https://cdn.test/movie.MPD"), MediaKind::Dash);
        assert!(MediaKind::Hls.uses_media_pipeline());
        assert!(MediaKind::Dash.uses_media_pipeline());
    }

    #[test]
    fn known_video_hosts_are_pages() {
        assert_eq!(
            classify("https://www.youtube.com/watch?v=abc"),
            MediaKind::VideoPage
        );
        assert_eq!(classify("https://youtu.be/abc"), MediaKind::VideoPage);
        assert_eq!(
            classify("https://m.tiktok.com/v/1.html"),
            MediaKind::VideoPage
        );
        assert_eq!(classify("https://vimeo.com/123"), MediaKind::VideoPage);
    }

    #[test]
    fn normal_files_are_files() {
        assert_eq!(classify("https://a.test/file.zip"), MediaKind::File);
        assert_eq!(classify("https://a.test/video.mp4"), MediaKind::File);
        assert!(!MediaKind::File.uses_media_pipeline());
        assert_eq!(classify("not a url"), MediaKind::File);
    }

    #[test]
    fn torrents_are_torrents() {
        assert_eq!(classify("magnet:?xt=urn:btih:abc"), MediaKind::Torrent);
        assert_eq!(classify("https://a.test/x.torrent"), MediaKind::Torrent);
        assert_eq!(classify("torrent:abc"), MediaKind::Torrent);
        assert!(!MediaKind::Torrent.uses_media_pipeline());
    }

    #[test]
    fn lookup_does_not_match_lookalike_hosts() {
        assert_eq!(
            classify("https://notyoutube.com/watch?v=1"),
            MediaKind::File
        );
        assert_eq!(classify("https://youtube.com.evil.test/a"), MediaKind::File);
    }

    #[test]
    fn titles_come_from_the_path() {
        assert_eq!(title_from_url("https://cdn.test/a/b/index.m3u8"), "index");
        assert_eq!(title_from_url("https://cdn.test/"), "video");
        assert_eq!(title_from_url("magnet:?xt=urn:btih:abc"), "video");
    }

    #[test]
    fn default_format_is_a_valid_selector() {
        assert!(DEFAULT_FORMAT.contains("best"));
    }
}
