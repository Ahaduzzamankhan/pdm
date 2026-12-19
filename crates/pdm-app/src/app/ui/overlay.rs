//! Frosted corner popup with detailed in-progress download status.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::*;
use pdm_ui::{Button, IconName as AssetIcon};

use crate::format;
use crate::models::DownloadDto;
use crate::services::Command;

use super::super::{Filter, PdmApp};
use super::palette::Palette;
use super::widgets::{
    file_icon, icon_element, mono_element, progress_bar, status_rank, text_element,
};

/// Owned snapshot of in-progress downloads for both overlay windows.
#[derive(Clone)]
struct OverlayData {
    rows: Vec<DownloadDto>,
    active_count: usize,
    total: usize,
    total_speed: i64,
    known_total: i64,
    known_downloaded: i64,
    detailed: bool,
    collapsed: bool,
    corner: String,
    frost: String,
    tx: Sender<Command>,
}

impl OverlayData {
    fn from_app(app: &PdmApp) -> Option<Self> {
        if !app.settings.download_overlay {
            return None;
        }
        let mut rows: Vec<DownloadDto> = app
            .downloads
            .iter()
            .filter(|d| {
                matches!(
                    d.status.as_str(),
                    "downloading" | "connecting" | "queued" | "paused"
                )
            })
            .cloned()
            .collect();
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|d| status_rank(&d.status));
        let active_count = rows.iter().filter(|d| format::is_active(&d.status)).count();
        let total_speed: i64 = rows.iter().map(|d| d.speed.max(0)).sum();
        let known_total: i64 = rows
            .iter()
            .filter_map(|d| d.total_bytes)
            .filter(|size| *size > 0)
            .sum();
        let known_downloaded: i64 = rows
            .iter()
            .filter(|d| d.total_bytes.is_some_and(|size| size > 0))
            .map(|d| d.downloaded_bytes.max(0))
            .sum();
        Some(Self {
            total: rows.len(),
            tx: app.cmd_tx.clone(),
            detailed: app.overlay_detailed,
            collapsed: app.overlay_collapsed,
            corner: app.settings.overlay_corner.clone(),
            frost: app.settings.overlay_frost.clone(),
            rows,
            active_count,
            total_speed,
            known_total,
            known_downloaded,
        })
    }

    fn overall(&self) -> f64 {
        if self.known_total > 0 {
            self.known_downloaded as f64 / self.known_total as f64
        } else {
            0.0
        }
    }

    fn remaining(&self) -> i64 {
        (self.known_total - self.known_downloaded).max(0)
    }
}

const OVERLAY_WIDTH: f32 = 350.0;
const OVERLAY_MAX_ROWS: usize = 10;
const OVERLAY_EMPTY_WIDTH: f32 = 220.0;
const OVERLAY_EMPTY_HEIGHT: f32 = 48.0;
const OVERLAY_COMPACT_WIDTH: f32 = 232.0;
const OVERLAY_COMPACT_HEIGHT: f32 = 44.0;

fn overlay_row_height(detailed: bool) -> f32 {
    if detailed { 98.0 } else { 78.0 }
}

fn overlay_card_height(rows: usize, detailed: bool, has_progress: bool) -> f32 {
    120.0 + rows as f32 * overlay_row_height(detailed) + if has_progress { 16.0 } else { 0.0 }
}

fn overlay_max_rows(max_height: f32, detailed: bool, has_progress: bool) -> usize {
    let base = if has_progress { 136.0 } else { 120.0 };
    let fit = ((max_height - base) / overlay_row_height(detailed)).floor();
    (fit.max(1.0) as usize).min(OVERLAY_MAX_ROWS)
}

/// Width, height, and row cap for the popup in its current mode.
fn overlay_desired_size(
    data: Option<&OverlayData>,
    disp_w: f32,
    available_height: f32,
) -> (f32, f32, usize) {
    let width = match data {
        Some(d) if !d.rows.is_empty() && d.collapsed => OVERLAY_COMPACT_WIDTH,
        Some(d) if !d.rows.is_empty() => OVERLAY_WIDTH,
        _ => OVERLAY_EMPTY_WIDTH,
    }
    .min(disp_w.max(1.0));
    match data {
        Some(d) if !d.rows.is_empty() && d.collapsed => {
            (width, OVERLAY_COMPACT_HEIGHT.min(available_height), 0)
        }
        Some(d) if !d.rows.is_empty() => {
            let has_progress = d.known_total > 0;
            let max_rows = overlay_max_rows(available_height, d.detailed, has_progress);
            let shown = d.rows.len().min(max_rows);
            let height = overlay_card_height(shown, d.detailed, has_progress).min(available_height);
            (width, height, max_rows)
        }
        _ => (width, OVERLAY_EMPTY_HEIGHT.min(available_height), 0),
    }
}

/// Fill alpha by frost level and surface lightness.
fn frost_fill_alpha(lightness: f32, frost: &str) -> f32 {
    let dark = lightness < 0.5;
    match frost {
        "subtle" => {
            if dark {
                0.5
            } else {
                0.66
            }
        }
        "heavy" => {
            if dark {
                0.7
            } else {
                0.84
            }
        }
        _ => {
            if dark {
                0.58
            } else {
                0.74
            }
        }
    }
}

/// Edge alpha by frost level.
fn frost_edge_alpha(frost: &str) -> f32 {
    match frost {
        "subtle" => 0.34,
        "heavy" => 0.52,
        _ => 0.42,
    }
}

/// Frosted fill for overlay surfaces.
fn glass_fill(palette: &Palette, frost: &str) -> Hsla {
    Hsla {
        a: frost_fill_alpha(palette.surface_raised.l, frost),
        ..palette.surface_raised
    }
}

/// Frosted edge for overlay surfaces.
fn glass_edge(palette: &Palette, frost: &str) -> Hsla {
    Hsla {
        a: frost_edge_alpha(frost),
        ..palette.text
    }
}

/// Place an in-app dock at the selected main-window corner.
fn docked<E>(element: E, corner: &str) -> E
where
    E: Styled,
{
    match corner {
        "bottom_left" => element.bottom(px(42.0)).left_4(),
        "top_right" => element.top(px(16.0)).right_4(),
        "top_left" => element.top(px(16.0)).left_4(),
        _ => element.bottom(px(42.0)).right_4(),
    }
}

/// Shared frosted card for the inline corner and the floating popup window.
fn render_overlay_card(
    data: &OverlayData,
    palette: &Palette,
    floating: bool,
    app: Entity<PdmApp>,
    max_rows: usize,
    popup: Option<Entity<OverlayPopup>>,
) -> AnyElement {
    let glass_bg = glass_fill(palette, &data.frost);
    let glass_border = glass_edge(palette, &data.frost);
    let inner_bg = Hsla {
        a: (glass_bg.a - 0.2).clamp(0.3, 0.6),
        ..palette.background
    };
    let shown_count = data.rows.len().min(max_rows);
    let batch_eta = if data.total_speed > 0 && data.remaining() > 0 {
        format!(
            " · ~{}",
            format::format_eta(Some(data.remaining() / data.total_speed))
        )
    } else {
        String::new()
    };
    let mut card = if floating {
        div()
            .id("dl-overlay-float")
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(16.0))
            .border_1()
            .border_color(glass_border)
            .bg(glass_bg)
            .overflow_hidden()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, overlay_drag_handler)
    } else {
        div()
            .id("dl-overlay")
            .absolute()
            .w(px(330.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(16.0))
            .border_1()
            .border_color(glass_border)
            .bg(glass_bg)
            .shadow_lg()
    };
    if !floating {
        card = docked(card, &data.corner);
    }
    if floating {
        // Soft color glows under the frost, like blurred light behind glass.
        card = card
            .child(
                div()
                    .absolute()
                    .top(px(-56.0))
                    .right(px(-40.0))
                    .w(px(190.0))
                    .h(px(190.0))
                    .rounded_full()
                    .bg(Hsla {
                        h: 0.48,
                        s: 0.65,
                        l: 0.55,
                        a: 0.16,
                    })
                    .shadow(vec![BoxShadow {
                        color: Hsla {
                            h: 0.48,
                            s: 0.65,
                            l: 0.5,
                            a: 0.32,
                        },
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(52.0),
                        spread_radius: px(14.0),
                    }]),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(-64.0))
                    .left(px(-44.0))
                    .w(px(170.0))
                    .h(px(170.0))
                    .rounded_full()
                    .bg(Hsla {
                        h: 0.6,
                        s: 0.7,
                        l: 0.55,
                        a: 0.13,
                    })
                    .shadow(vec![BoxShadow {
                        color: Hsla {
                            h: 0.6,
                            s: 0.7,
                            l: 0.5,
                            a: 0.28,
                        },
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(48.0),
                        spread_radius: px(12.0),
                    }]),
            );
    }
    let title = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_1()
        .min_w_0()
        .child(icon_element(
            AssetIcon::CloudDownload,
            palette.primary,
            px(16.0),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(text_element(
                    "Downloads",
                    palette.text,
                    px(13.0),
                    FontWeight::SEMIBOLD,
                ))
                .child(text_element(
                    format!(
                        "{} active · {}",
                        data.active_count,
                        format::format_speed(data.total_speed)
                    ),
                    palette.faint,
                    px(11.0),
                    FontWeight::NORMAL,
                ))
                .when(data.detailed && data.known_total > 0, |col| {
                    col.child(mono_element(
                        format!(
                            "{}% · {} left{batch_eta}",
                            (data.overall() * 100.0).floor() as i64,
                            format::format_bytes(Some(data.remaining()))
                        ),
                        palette.faint,
                        px(10.0),
                        FontWeight::NORMAL,
                    ))
                }),
        );
    let detail_app = app.clone();
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(title)
        .child(
            div().flex().occlude().child(
                Button::new("dl-overlay-detail")
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::ListChecks)
                    .tooltip("Toggle details")
                    .on_click(move |_, _, cx| {
                        detail_app.update(cx, |app, cx| {
                            app.overlay_detailed = !app.overlay_detailed;
                            cx.notify();
                        });
                    }),
            ),
        );
    if floating {
        let collapse_app = app.clone();
        let collapse_popup = popup.clone();
        let close_app = app.clone();
        header = header
            .child(
                div().flex().occlude().child(
                    Button::new("dl-overlay-float-collapse")
                        .rounded(px(6.0))
                        .ghost()
                        .xsmall()
                        .compact()
                        .icon(AssetIcon::Minus)
                        .tooltip("Collapse to pill")
                        .on_click(move |_, _, cx| {
                            collapse_app.update(cx, |app, cx| {
                                app.overlay_collapsed = true;
                                cx.notify();
                            });
                            if let Some(popup) = collapse_popup.as_ref() {
                                popup.update(cx, |_, cx| cx.notify());
                            }
                        }),
                ),
            )
            .child(
                div().flex().occlude().child(
                    Button::new("dl-overlay-close")
                        .rounded(px(6.0))
                        .ghost()
                        .xsmall()
                        .compact()
                        .icon(AssetIcon::X)
                        .tooltip("Close overlay")
                        .on_click(move |_, window, cx| {
                            let bounds = window.bounds();
                            let x = f32::from(bounds.origin.x) as i64;
                            let y = f32::from(bounds.origin.y) as i64;
                            window.remove_window();
                            close_app.update(cx, |app, cx| {
                                app.persist_overlay_position(x, y);
                                app.overlay_handle = None;
                                app.overlay_float_dismissed = true;
                                app.overlay_collapsed = false;
                                cx.notify();
                            });
                        }),
                ),
            );
    } else {
        let pop_app = app.clone();
        let collapse_app = app.clone();
        header = header
            .child(
                Button::new("dl-overlay-popout")
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::ExternalLink)
                    .tooltip("Open floating overlay")
                    .on_click(move |_, window, cx| {
                        pop_app.update(cx, |app, cx| {
                            app.detach_overlay(window, cx, false);
                        });
                    }),
            )
            .child(
                Button::new("dl-overlay-collapse")
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::Minus)
                    .tooltip("Collapse to pill")
                    .on_click(move |_, window, cx| {
                        collapse_app.update(cx, |app, cx| {
                            app.detach_overlay(window, cx, true);
                        });
                    }),
            );
    }
    card = card.child(header);
    if data.known_total > 0 {
        card = card.child(progress_bar(
            palette,
            data.overall(),
            palette.primary,
            px(6.0),
        ));
    }
    for d in &data.rows[..shown_count] {
        let mut name = d.file_name.clone();
        if name.chars().count() > 34 {
            name = name.chars().take(33).collect::<String>() + "…";
        }
        let detail = if format::is_active(&d.status) && d.speed > 0 {
            format::format_speed(d.speed)
        } else {
            match d.total_bytes {
                Some(size) => format!(
                    "{} / {}",
                    format::format_bytes(Some(d.downloaded_bytes)),
                    format::format_bytes(Some(size))
                ),
                None => format::format_bytes(Some(d.downloaded_bytes)),
            }
        };
        let open_id = d.id.clone();
        let open_app = app.clone();
        let action_id = d.id.clone();
        let action_tx = data.tx.clone();
        let action_app = app.clone();
        let cancel_id = d.id.clone();
        let cancel_tx = data.tx.clone();
        let cancel_app = app.clone();
        let is_resume = matches!(d.status.as_str(), "paused" | "queued");
        let action_icon = if is_resume {
            AssetIcon::Play
        } else {
            AssetIcon::Pause
        };
        let mut row = div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_2()
            .rounded(px(10.0))
            .bg(inner_bg)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("dl-overlay-open-{open_id}")))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .occlude()
                            .on_click(move |_, _, cx| {
                                open_app.update(cx, |app, cx| {
                                    app.selection = vec![open_id.clone()];
                                    app.focused_id = Some(open_id.clone());
                                    app.goto_filter(Filter::All, cx);
                                });
                            })
                            .child(icon_element(
                                file_icon(&d.file_name),
                                palette.primary,
                                px(15.0),
                            ))
                            .child(div().flex_1().min_w_0().truncate().child(text_element(
                                name,
                                palette.text,
                                px(12.0),
                                FontWeight::MEDIUM,
                            ))),
                    )
                    .child(mono_element(
                        format::progress_label(&d.status, d.downloaded_bytes, d.total_bytes),
                        palette.muted_text,
                        px(11.0),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div().flex().occlude().child(
                            Button::new(SharedString::from(format!("dl-overlay-act-{action_id}")))
                                .rounded(px(6.0))
                                .ghost()
                                .xsmall()
                                .compact()
                                .icon(action_icon)
                                .on_click(move |_, _, cx| {
                                    let _ = action_tx.send(if is_resume {
                                        Command::Start(vec![action_id.clone()])
                                    } else {
                                        Command::Pause(vec![action_id.clone()])
                                    });
                                    action_app.update(cx, |_, cx| cx.notify());
                                }),
                        ),
                    )
                    .child(
                        div().flex().occlude().child(
                            Button::new(SharedString::from(format!(
                                "dl-overlay-cancel-{cancel_id}"
                            )))
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::X)
                            .on_click(move |_, _, cx| {
                                let _ = cancel_tx.send(Command::Cancel(vec![cancel_id.clone()]));
                                cancel_app.update(cx, |_, cx| cx.notify());
                            }),
                        ),
                    ),
            )
            .child(progress_bar(
                palette,
                format::progress_of(d.downloaded_bytes, d.total_bytes),
                palette.status_color(&d.status),
                px(5.0),
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(text_element(
                        format::status_label(&d.status),
                        palette.faint,
                        px(10.0),
                        FontWeight::NORMAL,
                    ))
                    .child(mono_element(
                        detail,
                        palette.faint,
                        px(10.0),
                        FontWeight::NORMAL,
                    )),
            );
        if data.detailed {
            let mut parts: Vec<String> = Vec::new();
            if d.active_connections > 0 {
                parts.push(format!("{}/{} conn", d.active_connections, d.connections));
            } else if d.connections > 0 {
                parts.push(format!("{} conn", d.connections));
            }
            if format::is_active(&d.status)
                && let Some(eta) = d.eta_secs
            {
                parts.push(format!("~{}", format::format_eta(Some(eta))));
            }
            if let Some(category) = &d.category {
                parts.push(category.clone());
            }
            if !parts.is_empty() {
                row = row.child(mono_element(
                    parts.join(" · "),
                    palette.faint,
                    px(10.0),
                    FontWeight::NORMAL,
                ));
            }
        }
        card = card.child(row);
    }
    if data.total > shown_count {
        card = card.child(div().flex().justify_center().child(text_element(
            format!("+{} more", data.total - shown_count),
            palette.faint,
            px(11.0),
            FontWeight::NORMAL,
        )));
    }
    card.into_any_element()
}

/// Compact floating pill rendered by the detached popup window.
fn render_compact_overlay(
    data: &OverlayData,
    palette: &Palette,
    app: Entity<PdmApp>,
    popup: Entity<OverlayPopup>,
) -> AnyElement {
    let glass_bg = glass_fill(palette, &data.frost);
    let glass_border = glass_edge(palette, &data.frost);
    let label = if data.active_count > 0 {
        format!("{} active", data.active_count)
    } else {
        format!("{} waiting", data.total)
    };
    let expand_app = app.clone();
    let close_app = app;
    div()
        .id("dl-overlay-compact")
        .w_full()
        .h_full()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .pl_3()
        .pr_2()
        .rounded_full()
        .border_1()
        .border_color(glass_border)
        .bg(glass_bg)
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, overlay_drag_handler)
        .child(icon_element(
            AssetIcon::CloudDownload,
            palette.primary,
            px(16.0),
        ))
        .child(text_element(
            label,
            palette.text,
            px(12.0),
            FontWeight::SEMIBOLD,
        ))
        .child(mono_element(
            format::format_speed(data.total_speed),
            palette.faint,
            px(11.0),
            FontWeight::NORMAL,
        ))
        .child(div().flex_1())
        .child(
            div().flex().occlude().child(
                Button::new("dl-overlay-compact-expand")
                    .rounded(px(999.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::ListChecks)
                    .tooltip("Expand")
                    .on_click(move |_, _, cx| {
                        expand_app.update(cx, |app, cx| {
                            app.overlay_collapsed = false;
                            cx.notify();
                        });
                        popup.update(cx, |_, cx| cx.notify());
                    }),
            ),
        )
        .child(
            div().flex().occlude().child(
                Button::new("dl-overlay-compact-close")
                    .rounded(px(999.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::X)
                    .tooltip("Close")
                    .on_click(move |_, window, cx| {
                        let bounds = window.bounds();
                        let x = f32::from(bounds.origin.x) as i64;
                        let y = f32::from(bounds.origin.y) as i64;
                        window.remove_window();
                        close_app.update(cx, |app, cx| {
                            app.persist_overlay_position(x, y);
                            app.overlay_handle = None;
                            app.overlay_collapsed = false;
                            cx.notify();
                        });
                    }),
            ),
        )
        .into_any_element()
}

/// Root view of the detached, always-on-top popup window.
pub(crate) struct OverlayPopup {
    app: Entity<PdmApp>,
    main_window: Option<AnyWindowHandle>,
    initial: Option<OverlayData>,
    last_bounds: Option<Bounds<Pixels>>,
    last_move: Instant,
    dirty: bool,
}

impl Render for OverlayPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = window.bounds();
        if self.last_bounds.as_ref() != Some(&bounds) {
            self.last_bounds = Some(bounds);
            self.last_move = Instant::now();
            self.dirty = true;
        }
        let palette = Palette::from_theme(cx);
        // First frame may run inside an app update; use the snapshot.
        let data = match self.initial.take() {
            Some(data) => Some(data),
            None => {
                let app = self.app.read(cx);
                OverlayData::from_app(app)
            }
        };
        let popup = cx.entity();
        let max_rows = fit_overlay_window(window, cx, data.as_ref());
        match data {
            Some(data) if data.collapsed => {
                render_compact_overlay(&data, &palette, self.app.clone(), popup)
            }
            Some(data) => render_overlay_card(
                &data,
                &palette,
                true,
                self.app.clone(),
                max_rows,
                Some(popup),
            ),
            None => {
                let app = self.app.clone();
                let frost = self.app.read(cx).settings.overlay_frost.clone();
                div()
                    .id("dl-overlay-empty")
                    .w_full()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .rounded_full()
                    .border_1()
                    .border_color(glass_edge(&palette, &frost))
                    .bg(glass_fill(&palette, &frost))
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, overlay_drag_handler)
                    .child(div().flex_1().min_w_0().child(text_element(
                        "No active downloads",
                        palette.text,
                        px(12.0),
                        FontWeight::MEDIUM,
                    )))
                    .child(
                        div().flex().occlude().child(
                            Button::new("dl-overlay-empty-close")
                                .rounded(px(999.0))
                                .ghost()
                                .xsmall()
                                .compact()
                                .icon(AssetIcon::X)
                                .tooltip("Close")
                                .on_click(move |_, window, cx| {
                                    let bounds = window.bounds();
                                    let x = f32::from(bounds.origin.x) as i64;
                                    let y = f32::from(bounds.origin.y) as i64;
                                    window.remove_window();
                                    app.update(cx, |app, cx| {
                                        app.persist_overlay_position(x, y);
                                        app.overlay_handle = None;
                                        app.overlay_float_dismissed = true;
                                        app.overlay_collapsed = false;
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .into_any_element()
            }
        }
    }
}

impl PdmApp {
    /// Frosted corner popup: inline card, pill, or detached indicator.
    pub(crate) fn render_download_overlay(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.settings.download_overlay || self.modal_dialog_open() {
            return None;
        }
        if let Some(handle) = self.overlay_handle
            && handle.update(cx, |_, _, _| {}).is_err()
        {
            self.overlay_handle = None;
        }
        let Some(data) = OverlayData::from_app(self) else {
            self.overlay_float_dismissed = false;
            return None;
        };
        let glass_bg = glass_fill(palette, &data.frost);
        let glass_border = glass_edge(palette, &data.frost);
        if self.settings.overlay_mode == "floating"
            && !self.overlay_float_dismissed
            && self.overlay_handle.is_none()
        {
            self.overlay_collapsed = false;
            self.detach_overlay(window, cx, false);
        }
        if self.overlay_handle.is_some() {
            return Some(
                docked(
                    div()
                        .id("dl-overlay-docked-pill")
                        .absolute()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_full()
                        .border_1()
                        .border_color(glass_border)
                        .bg(glass_bg)
                        .shadow_lg()
                        .cursor_pointer()
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.close_overlay_window(cx);
                        }))
                        .child(icon_element(
                            AssetIcon::CloudDownload,
                            palette.primary,
                            px(16.0),
                        ))
                        .child(text_element(
                            "Floating",
                            palette.text,
                            px(12.0),
                            FontWeight::SEMIBOLD,
                        ))
                        .child(mono_element(
                            "dock",
                            palette.faint,
                            px(11.0),
                            FontWeight::NORMAL,
                        )),
                    &data.corner,
                )
                .into_any_element(),
            );
        }
        if self.overlay_collapsed {
            let label = if data.active_count > 0 {
                format!("{} active", data.active_count)
            } else {
                format!("{} waiting", data.total)
            };
            return Some(
                docked(
                    div()
                        .id("dl-overlay-pill")
                        .absolute()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_full()
                        .border_1()
                        .border_color(glass_border)
                        .bg(glass_bg)
                        .shadow_lg()
                        .cursor_pointer()
                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                            this.overlay_collapsed = false;
                            cx.notify();
                        }))
                        .child(icon_element(
                            AssetIcon::CloudDownload,
                            palette.primary,
                            px(16.0),
                        ))
                        .child(text_element(
                            label,
                            palette.text,
                            px(12.0),
                            FontWeight::SEMIBOLD,
                        ))
                        .child(mono_element(
                            format::format_speed(data.total_speed),
                            palette.faint,
                            px(11.0),
                            FontWeight::NORMAL,
                        )),
                    &data.corner,
                )
                .into_any_element(),
            );
        }
        Some(render_overlay_card(
            &data,
            palette,
            false,
            cx.entity(),
            OVERLAY_MAX_ROWS,
            None,
        ))
    }

    /// Apply the saved overlay mode after settings are saved.
    pub(crate) fn apply_overlay_mode(&mut self, cx: &mut Context<Self>) {
        match self.settings.overlay_mode.as_str() {
            "floating" => {
                self.overlay_collapsed = false;
                self.overlay_float_dismissed = false;
            }
            "pill" => {
                if self.overlay_handle.is_some() {
                    self.close_overlay_window(cx);
                }
                self.overlay_collapsed = true;
                self.overlay_float_dismissed = true;
            }
            _ => {
                if self.overlay_handle.is_some() {
                    self.close_overlay_window(cx);
                }
                self.overlay_collapsed = false;
                self.overlay_float_dismissed = false;
            }
        }
    }

    /// Close the floating popup and return the overlay inline.
    pub(crate) fn close_overlay_window(&mut self, cx: &mut Context<Self>) {
        self.overlay_float_dismissed = true;
        self.overlay_collapsed = false;
        if let Some(handle) = self.overlay_handle.take() {
            let mut pos = None;
            let _ = handle.update(cx, |_, window, _| {
                let bounds = window.bounds();
                pos = Some((
                    f32::from(bounds.origin.x) as i64,
                    f32::from(bounds.origin.y) as i64,
                ));
                window.remove_window();
            });
            if let Some((x, y)) = pos {
                self.persist_overlay_position(x, y);
            }
        }
        cx.notify();
    }

    /// Remember the floating overlay position for the next run.
    pub(crate) fn persist_overlay_position(&mut self, x: i64, y: i64) {
        if self.settings.overlay_x == Some(x) && self.settings.overlay_y == Some(y) {
            return;
        }
        self.settings.overlay_x = Some(x);
        self.settings.overlay_y = Some(y);
        let _ = self.cmd_tx.send(Command::SaveOverlayPosition { x, y });
    }

    /// Open the detached always-on-top popup near the main window corner.
    pub(crate) fn detach_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        compact: bool,
    ) {
        if self.overlay_handle.is_some() {
            return;
        }
        let previous_collapsed = self.overlay_collapsed;
        self.overlay_collapsed = compact;
        let Some(data) = OverlayData::from_app(self) else {
            self.overlay_collapsed = previous_collapsed;
            return;
        };
        let (disp_x, disp_y, disp_w, disp_h) = overlay_display_bounds(window, cx);
        let (width, height, _) = overlay_desired_size(Some(&data), disp_w, disp_h);
        let main_bounds = window.bounds();
        let (origin_x, origin_y) = match (self.settings.overlay_x, self.settings.overlay_y) {
            (Some(x), Some(y)) => (
                (x as f32).clamp(disp_x, (disp_x + disp_w - width).max(disp_x)),
                (y as f32).clamp(disp_y, (disp_y + disp_h - height).max(disp_y)),
            ),
            _ => {
                let main_x = f32::from(main_bounds.origin.x);
                let main_y = f32::from(main_bounds.origin.y);
                let main_w = f32::from(main_bounds.size.width);
                let main_h = f32::from(main_bounds.size.height);
                let near_x = if self.settings.overlay_corner.contains("left") {
                    main_x + 12.0
                } else {
                    main_x + main_w - width - 12.0
                };
                let near_y = if self.settings.overlay_corner.starts_with("top") {
                    main_y + 12.0
                } else {
                    main_y + main_h - height - 12.0
                };
                (
                    near_x.clamp(disp_x, (disp_x + disp_w - width).max(disp_x)),
                    near_y.clamp(disp_y, (disp_y + disp_h - height).max(disp_y)),
                )
            }
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(origin_x), px(origin_y)),
                size: size(px(width), px(height)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("PDM Downloads".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Blurred,
            ..Default::default()
        };
        let app_entity = cx.entity();
        let main_window = window.window_handle();
        let initial = data.clone();
        match cx.open_window(options, move |_window, cx| {
            cx.new(|cx: &mut Context<OverlayPopup>| {
                let tick_app = app_entity.clone();
                let tick = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                        let alive = this.update(cx, |popup, cx| {
                            if let Some(main_handle) = popup.main_window {
                                let app = popup.app.clone();
                                let _ = cx.update_window(main_handle, move |_, window, cx| {
                                    app.update(cx, |app, cx| {
                                        app.drain_events(window, cx);
                                    });
                                });
                            }
                            if popup.dirty
                                && popup.last_move.elapsed() >= Duration::from_millis(600)
                            {
                                popup.dirty = false;
                                if let Some(bounds) = popup.last_bounds.as_ref() {
                                    let x = f32::from(bounds.origin.x) as i64;
                                    let y = f32::from(bounds.origin.y) as i64;
                                    tick_app.update(cx, |app, _| {
                                        app.persist_overlay_position(x, y);
                                    });
                                }
                            }
                            cx.notify();
                        });
                        if alive.is_err() {
                            break;
                        }
                    }
                });
                tick.detach();
                OverlayPopup {
                    app: app_entity.clone(),
                    main_window: Some(main_window),
                    initial: Some(initial),
                    last_bounds: None,
                    last_move: Instant::now(),
                    dirty: false,
                }
            })
        }) {
            Ok(handle) => {
                self.overlay_float_dismissed = false;
                self.overlay_handle = Some(handle);
                if let Some(handle) = self.overlay_handle {
                    let _ = handle.update(cx, |_, window, _| pin_overlay_on_top(window));
                }
            }
            Err(err) => {
                self.overlay_float_dismissed = true;
                self.overlay_collapsed = previous_collapsed;
                tracing::error!(error = %err, "failed to open overlay popup");
            }
        }
        cx.notify();
    }
}

fn overlay_display_bounds(window: &Window, cx: &App) -> (f32, f32, f32, f32) {
    let display = window.display(cx).or_else(|| cx.primary_display());
    match display {
        Some(display) => {
            let bounds = display.bounds();
            (
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            )
        }
        None => (0.0, 0.0, 1920.0, 1080.0),
    }
}

/// Height that can be used without pushing the popup off-screen.
#[cfg(windows)]
fn overlay_available_height(_disp_y: f32, disp_h: f32, _cur_y: f32) -> f32 {
    disp_h.max(120.0)
}

/// Non-Windows builds cannot move the popup here; fit below its origin.
#[cfg(not(windows))]
fn overlay_available_height(disp_y: f32, disp_h: f32, cur_y: f32) -> f32 {
    let bottom = disp_y + disp_h;
    let below = (bottom - cur_y.max(disp_y)).max(0.0);
    below.min(disp_h).max(120.0)
}

/// Native corner radius matching the rendered card or pill.
fn overlay_window_radius(height: f32) -> f32 {
    if height <= 52.0 { height / 2.0 } else { 16.0 }
}

/// Clip Windows popup corners to the rendered rounded shape.
#[cfg(windows)]
fn clip_overlay_window(window: &Window, width: f32, height: f32, radius: f32) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};

    let Some(hwnd) = super::titlebar::window_hwnd(window) else {
        return;
    };
    let scale = window.scale_factor();
    let physical_w = (width * scale).round() as i32;
    let physical_h = (height * scale).round() as i32;
    let diameter = (radius * 2.0 * scale).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, physical_w + 1, physical_h + 1, diameter, diameter);
        if !region.is_null() {
            SetWindowRgn(hwnd, region, 1);
        }
    }
}

/// Other platforms keep their native popup corner handling.
#[cfg(not(windows))]
fn clip_overlay_window(_window: &Window, _width: f32, _height: f32, _radius: f32) {}

/// Resize the popup to its data and keep it inside the visible display.
fn fit_overlay_window(window: &mut Window, cx: &App, data: Option<&OverlayData>) -> usize {
    let (disp_x, disp_y, disp_w, disp_h) = overlay_display_bounds(window, cx);
    let bounds = window.bounds();
    let cur_x = f32::from(bounds.origin.x);
    let cur_y = f32::from(bounds.origin.y);
    let cur_w = f32::from(bounds.size.width);
    let cur_h = f32::from(bounds.size.height);
    let available_height = overlay_available_height(disp_y, disp_h, cur_y);
    let (width, height, max_rows) = overlay_desired_size(data, disp_w, available_height);
    let max_x = (disp_x + disp_w - width).max(disp_x);
    let max_y = (disp_y + disp_h - height).max(disp_y);
    let target_x = cur_x.clamp(disp_x, max_x);
    let target_y = cur_y.clamp(disp_y, max_y);
    if (cur_w - width).abs() > 0.5 || (cur_h - height).abs() > 0.5 {
        window.resize(size(px(width), px(height)));
        clip_overlay_window(window, width, height, overlay_window_radius(height));
    }
    if (cur_x - target_x).abs() > 0.5 || (cur_y - target_y).abs() > 0.5 {
        move_overlay_window(window, target_x, target_y);
    }
    max_rows
}

/// Move the popup without changing focus; only Windows supports this here.
#[cfg(windows)]
fn move_overlay_window(window: &Window, x: f32, y: f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
    };
    if let Some(hwnd) = super::titlebar::window_hwnd(window) {
        let scale = window.scale_factor();
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                (x * scale).round() as i32,
                (y * scale).round() as i32,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

#[cfg(not(windows))]
fn move_overlay_window(_window: &Window, _x: f32, _y: f32) {}

/// Start a native window drag from an overlay drag area.
fn overlay_drag_handler(event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    if event.click_count >= 2 {
        cx.stop_propagation();
        return;
    }
    #[cfg(not(windows))]
    cx.stop_propagation();
    window.start_window_move();
}

/// Keep the floating overlay above normal windows on Windows.
#[cfg(windows)]
fn pin_overlay_on_top(window: &mut Window) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
    };
    if let Some(hwnd) = super::titlebar::window_hwnd(window) {
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    let bounds = window.bounds();
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    clip_overlay_window(window, width, height, overlay_window_radius(height));
}

/// macOS and Linux popup windows already float above normal windows.
#[cfg(not(windows))]
fn pin_overlay_on_top(_window: &mut Window) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frost_levels_increase_fill_and_edge_alpha() {
        assert!(frost_fill_alpha(0.2, "subtle") < frost_fill_alpha(0.2, "standard"));
        assert!(frost_fill_alpha(0.2, "standard") < frost_fill_alpha(0.2, "heavy"));
        assert!(frost_fill_alpha(0.9, "subtle") < frost_fill_alpha(0.9, "standard"));
        assert!(frost_fill_alpha(0.9, "standard") < frost_fill_alpha(0.9, "heavy"));
        assert!(frost_edge_alpha("subtle") < frost_edge_alpha("standard"));
        assert!(frost_edge_alpha("standard") < frost_edge_alpha("heavy"));
        assert_eq!(
            frost_fill_alpha(0.2, "unknown"),
            frost_fill_alpha(0.2, "standard")
        );
    }

    #[test]
    fn popup_corner_radius_matches_card_and_pill() {
        assert_eq!(overlay_window_radius(44.0), 22.0);
        assert_eq!(overlay_window_radius(48.0), 24.0);
        assert_eq!(overlay_window_radius(300.0), 16.0);
    }
}
