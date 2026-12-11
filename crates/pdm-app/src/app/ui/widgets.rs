#![allow(unused_imports)]
//! Small shared UI helpers: inputs, text elements, progress bars, icons.

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use crate::app::PdmApp;

use super::palette::Palette;

pub(crate) fn domain_of(url: &str) -> String {
    match url::Url::parse(url.trim()) {
        Ok(parsed) => parsed.host_str().unwrap_or("direct link").to_string(),
        Err(_) => "direct link".to_string(),
    }
}

pub(crate) fn set_input(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<PdmApp>,
) {
    input.update(cx, |state, cx| {
        state.set_value(value.to_string(), window, cx);
    });
}

pub(crate) fn input_value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

pub(crate) fn make_input(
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

pub(crate) fn status_rank(status: &str) -> i32 {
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

pub(crate) fn file_icon(name: &str) -> AssetIcon {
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

pub(crate) fn icon_element(icon: AssetIcon, color: Hsla, size: Pixels) -> AnyElement {
    gpui_kit::component::Icon::new(icon)
        .text_color(color)
        .w(size)
        .h(size)
        .into_any_element()
}

pub(crate) fn text_element(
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
pub(crate) fn mono_element(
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

pub(crate) fn progress_bar(
    palette: &Palette,
    fraction: f64,
    color: Hsla,
    height: Pixels,
) -> AnyElement {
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

pub(crate) fn field_row(palette: &Palette, label: &str, value: &str) -> AnyElement {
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
