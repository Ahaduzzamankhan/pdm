//! Embedded Lucide SVG assets, served through gpui's `AssetSource`.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::icon::IconName;

/// Asset source serving the embedded icon SVGs (`icons/<name>.svg`).
pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: &[u8] = match path {
            "icons/arrow-up.svg" => include_bytes!("../assets/icons/arrow-up.svg"),
            "icons/check.svg" => include_bytes!("../assets/icons/check.svg"),
            "icons/circle-alert.svg" => include_bytes!("../assets/icons/circle-alert.svg"),
            "icons/circle-check.svg" => include_bytes!("../assets/icons/circle-check.svg"),
            "icons/circle-pause.svg" => include_bytes!("../assets/icons/circle-pause.svg"),
            "icons/clock.svg" => include_bytes!("../assets/icons/clock.svg"),
            "icons/cloud-download.svg" => include_bytes!("../assets/icons/cloud-download.svg"),
            "icons/cloud-upload.svg" => include_bytes!("../assets/icons/cloud-upload.svg"),
            "icons/copy.svg" => include_bytes!("../assets/icons/copy.svg"),
            "icons/download.svg" => include_bytes!("../assets/icons/download.svg"),
            "icons/download-tray.svg" => include_bytes!("../assets/icons/download-tray.svg"),
            "icons/external-link.svg" => include_bytes!("../assets/icons/external-link.svg"),
            "icons/file-archive.svg" => include_bytes!("../assets/icons/file-archive.svg"),
            "icons/file-code.svg" => include_bytes!("../assets/icons/file-code.svg"),
            "icons/file-cog.svg" => include_bytes!("../assets/icons/file-cog.svg"),
            "icons/file-image.svg" => include_bytes!("../assets/icons/file-image.svg"),
            "icons/file-music.svg" => include_bytes!("../assets/icons/file-music.svg"),
            "icons/file-text.svg" => include_bytes!("../assets/icons/file-text.svg"),
            "icons/file.svg" => include_bytes!("../assets/icons/file.svg"),
            "icons/film.svg" => include_bytes!("../assets/icons/film.svg"),
            "icons/folder-open.svg" => include_bytes!("../assets/icons/folder-open.svg"),
            "icons/gauge.svg" => include_bytes!("../assets/icons/gauge.svg"),
            "icons/inbox.svg" => include_bytes!("../assets/icons/inbox.svg"),
            "icons/info.svg" => include_bytes!("../assets/icons/info.svg"),
            "icons/layout-dashboard.svg" => {
                include_bytes!("../assets/icons/layout-dashboard.svg")
            }
            "icons/list-checks.svg" => include_bytes!("../assets/icons/list-checks.svg"),
            "icons/loader-circle.svg" => include_bytes!("../assets/icons/loader-circle.svg"),
            "icons/minus.svg" => include_bytes!("../assets/icons/minus.svg"),
            "icons/moon.svg" => include_bytes!("../assets/icons/moon.svg"),
            "icons/panel-left-close.svg" => {
                include_bytes!("../assets/icons/panel-left-close.svg")
            }
            "icons/panel-left-open.svg" => {
                include_bytes!("../assets/icons/panel-left-open.svg")
            }
            "icons/pause.svg" => include_bytes!("../assets/icons/pause.svg"),
            "icons/play.svg" => include_bytes!("../assets/icons/play.svg"),
            "icons/plus.svg" => include_bytes!("../assets/icons/plus.svg"),
            "icons/puzzle.svg" => include_bytes!("../assets/icons/puzzle.svg"),
            "icons/refresh-cw.svg" => include_bytes!("../assets/icons/refresh-cw.svg"),
            "icons/search.svg" => include_bytes!("../assets/icons/search.svg"),
            "icons/settings.svg" => include_bytes!("../assets/icons/settings.svg"),
            "icons/spinner-arc.svg" => include_bytes!("../assets/icons/spinner-arc.svg"),
            "icons/square.svg" => include_bytes!("../assets/icons/square.svg"),
            "icons/sun.svg" => include_bytes!("../assets/icons/sun.svg"),
            "icons/tag.svg" => include_bytes!("../assets/icons/tag.svg"),
            "icons/trash.svg" => include_bytes!("../assets/icons/trash.svg"),
            "icons/upload-tray.svg" => include_bytes!("../assets/icons/upload-tray.svg"),
            "icons/x.svg" => include_bytes!("../assets/icons/x.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(IconName::ALL
            .iter()
            .map(|icon| SharedString::from(icon.path()))
            .filter(|candidate| candidate.starts_with(path))
            .collect())
    }
}
