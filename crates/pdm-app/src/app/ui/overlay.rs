//! Frosted corner popup with detailed in-progress download status.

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

impl PdmApp {
    /// Frosted corner popup: up to ten downloads, detailed on request.
    pub(crate) fn render_download_overlay(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.settings.download_overlay || self.modal_dialog_open() {
            return None;
        }
        let mut rows: Vec<&DownloadDto> = self
            .downloads
            .iter()
            .filter(|d| {
                matches!(
                    d.status.as_str(),
                    "downloading" | "connecting" | "queued" | "paused"
                )
            })
            .collect();
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|d| status_rank(&d.status));
        let active_count = rows.iter().filter(|d| format::is_active(&d.status)).count();
        let total = rows.len();
        let total_speed: i64 = self.downloads.iter().map(|d| d.speed.max(0)).sum();
        let glass_bg = Hsla {
            a: 0.74,
            ..palette.surface_raised
        };
        let glass_border = Hsla {
            a: 0.32,
            ..palette.text
        };
        if self.overlay_collapsed {
            let label = if active_count > 0 {
                format!("{active_count} active")
            } else {
                format!("{total} waiting")
            };
            return Some(
                div()
                    .id("dl-overlay-pill")
                    .absolute()
                    .bottom_4()
                    .right_4()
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
                        format::format_speed(total_speed),
                        palette.faint,
                        px(11.0),
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
        }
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
        let overall = if known_total > 0 {
            known_downloaded as f64 / known_total as f64
        } else {
            0.0
        };
        let remaining = (known_total - known_downloaded).max(0);
        let batch_eta = if total_speed > 0 && remaining > 0 {
            format!(" · ~{}", format::format_eta(Some(remaining / total_speed)))
        } else {
            String::new()
        };
        let shown: Vec<&DownloadDto> = rows.into_iter().take(10).collect();
        let shown_count = shown.len();
        let inner_bg = Hsla {
            a: 0.55,
            ..palette.background
        };
        let mut card = div()
            .id("dl-overlay")
            .absolute()
            .bottom_4()
            .right_4()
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
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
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
                                    "{active_count} active · {}",
                                    format::format_speed(total_speed)
                                ),
                                palette.faint,
                                px(11.0),
                                FontWeight::NORMAL,
                            ))
                            .when(self.overlay_detailed && known_total > 0, |col| {
                                col.child(mono_element(
                                    format!(
                                        "{}% · {} left{batch_eta}",
                                        (overall * 100.0).floor() as i64,
                                        format::format_bytes(Some(remaining))
                                    ),
                                    palette.faint,
                                    px(10.0),
                                    FontWeight::NORMAL,
                                ))
                            }),
                    )
                    .child(
                        Button::new("dl-overlay-detail")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::ListChecks)
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.overlay_detailed = !this.overlay_detailed;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("dl-overlay-collapse")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::Minus)
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.overlay_collapsed = true;
                                cx.notify();
                            })),
                    ),
            );
        if known_total > 0 {
            card = card.child(progress_bar(palette, overall, palette.primary, px(6.0)));
        }
        for d in shown {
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
            let action_id = d.id.clone();
            let cancel_id = d.id.clone();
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
                                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                    this.selection = vec![open_id.clone()];
                                    this.focused_id = Some(open_id.clone());
                                    this.goto_filter(Filter::All, cx);
                                }))
                                .child(icon_element(
                                    file_icon(&d.file_name),
                                    palette.primary,
                                    px(15.0),
                                ))
                                .child(div().flex_1().min_w_0().child(text_element(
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
                            Button::new(SharedString::from(format!("dl-overlay-act-{action_id}")))
                                .rounded(px(6.0))
                                .ghost()
                                .xsmall()
                                .compact()
                                .icon(action_icon)
                                .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                    if is_resume {
                                        this.send(Command::Start(vec![action_id.clone()]));
                                    } else {
                                        this.send(Command::Pause(vec![action_id.clone()]));
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "dl-overlay-cancel-{cancel_id}"
                            )))
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::X)
                            .on_click(cx.listener(
                                move |this: &mut Self, _, _, cx| {
                                    this.send(Command::Cancel(vec![cancel_id.clone()]));
                                    cx.notify();
                                },
                            )),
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
            if self.overlay_detailed {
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
        if total > shown_count {
            card = card.child(div().flex().justify_center().child(text_element(
                format!("+{} more", total - shown_count),
                palette.faint,
                px(11.0),
                FontWeight::NORMAL,
            )));
        }
        Some(card.into_any_element())
    }
}
