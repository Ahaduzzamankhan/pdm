#![allow(unused_imports)]
//! Small shared UI helpers: inputs, text elements, progress bars, icons.

use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use pdm_ui::{IconName as AssetIcon, InputState};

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
    pdm_ui::Icon::new(icon)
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

/// Indeterminate progress trace for work that has no byte total yet
/// (connecting, or a queued download that just started). The trace sweeps
/// inside the same track the determinate bar uses, so a row never jumps
/// between two different visuals. `animate = false` renders the empty track
/// (reduced motion).
pub(crate) fn indeterminate_bar_element(
    track_color: Hsla,
    color: Hsla,
    height: Pixels,
    animate: bool,
    key: SharedString,
) -> AnyElement {
    let track = div()
        .w_full()
        .h(height)
        .rounded_full()
        .bg(track_color)
        .overflow_hidden();
    if !animate {
        return track.into_any_element();
    }
    track
        .child(
            div()
                .h_full()
                .w_full()
                .child(div().h_full().w(relative(0.38)).rounded_full().bg(color))
                .with_animation(
                    key,
                    Animation::new(Duration::from_millis(pdm_ui::motion::LOOP_MS))
                        .repeat()
                        .with_easing(pdm_ui::motion::ease_in_out),
                    |this: Div, delta| this.relative().left(relative(-0.38 + 1.38 * delta)),
                ),
        )
        .into_any_element()
}

/// Status dot that breathes while a download is transferring. Static when
/// the status is not active or when reduced motion is requested.
pub(crate) fn pulse_dot_element(
    color: Hsla,
    size: Pixels,
    animate: bool,
    key: SharedString,
) -> AnyElement {
    let dot = div().size(size).rounded_full().flex_shrink_0().bg(color);
    if !animate {
        return dot.into_any_element();
    }
    dot.with_animation(
        key,
        Animation::new(Duration::from_millis(pdm_ui::motion::LOOP_MS)).repeat(),
        |this: Div, delta| this.opacity(0.45 + 0.55 * pdm_ui::motion::pulse(delta)),
    )
    .into_any_element()
}

/// A tiny dedicated view for a looping animation. GPUI sends each animation
/// frame to the view that rendered the animated element; keeping it in its
/// own entity means a pulse dot redraws only this entity, not the whole app
/// tree (sidebar, rows, header) 60 times a second.
pub(crate) struct PulseDotView {
    pub color: Hsla,
    pub size: Pixels,
    pub animate: bool,
    pub key: SharedString,
}

impl Render for PulseDotView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        pulse_dot_element(self.color, self.size, self.animate, self.key.clone())
    }
}

/// Entity-isolated indeterminate progress trace (same visual as before).
pub(crate) struct IndeterminateBarView {
    pub track: Hsla,
    pub color: Hsla,
    pub height: Pixels,
    pub animate: bool,
    pub key: SharedString,
}

impl Render for IndeterminateBarView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        indeterminate_bar_element(
            self.track,
            self.color,
            self.height,
            self.animate,
            self.key.clone(),
        )
    }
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
        .bg(palette.border)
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
