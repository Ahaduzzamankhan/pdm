#![allow(unused_imports)]
//! Dashboard page: stats, active, recent, activity from live state.

use gpui::prelude::*;
use gpui::*;
use pdm_ui::{Button, IconName as AssetIcon};

use crate::format;
use crate::models::DownloadDto;
use crate::services::Command;

use super::super::{Filter, PdmApp};
use super::animations::scroll::ScrollKind;
use super::palette::Palette;
use super::widgets::{
    domain_of, file_icon, icon_element, mono_element, progress_bar, text_element,
};

/// Latest timestamp defining recency: completion, else creation.
fn recent_ts(item: &DownloadDto) -> &str {
    item.completed_at.as_deref().unwrap_or(&item.created_at)
}

/// Transferring downloads first (fastest), then queued (oldest first).
fn active_indices(items: &[DownloadDto]) -> Vec<usize> {
    let mut active: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| format::is_active(&item.status))
        .map(|(index, _)| index)
        .collect();
    active.sort_by(|&a, &b| {
        items[b]
            .speed
            .cmp(&items[a].speed)
            .then_with(|| items[a].file_name.cmp(&items[b].file_name))
    });
    let mut queued: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.status == "queued" || item.queued)
        .map(|(index, _)| index)
        .collect();
    queued.sort_by(|&a, &b| {
        items[a]
            .created_at
            .cmp(&items[b].created_at)
            .then_with(|| items[a].id.cmp(&items[b].id))
    });
    active.extend(queued);
    active
}

/// All downloads, most recently completed/created first.
fn recent_indices(items: &[DownloadDto]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..items.len()).collect();
    indices.sort_by(|&a, &b| {
        recent_ts(&items[b])
            .cmp(recent_ts(&items[a]))
            .then_with(|| items[b].created_at.cmp(&items[a].created_at))
            .then_with(|| items[a].id.cmp(&items[b].id))
    });
    indices
}

/// Activity derived from current status plus timestamps.
fn activity_entries(items: &[DownloadDto]) -> Vec<(usize, &'static str, String)> {
    let mut entries: Vec<(usize, &'static str, String)> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let (label, ts): (&'static str, &str) = match item.status.as_str() {
                "completed" => (
                    "Completed",
                    item.completed_at.as_deref().unwrap_or(&item.created_at),
                ),
                "failed" => (
                    "Failed",
                    item.completed_at.as_deref().unwrap_or(&item.created_at),
                ),
                "paused" => ("Paused", item.created_at.as_str()),
                "canceled" => ("Canceled", item.created_at.as_str()),
                "downloading" | "connecting" => (
                    "Resumed",
                    item.started_at.as_deref().unwrap_or(&item.created_at),
                ),
                _ => ("Added", item.created_at.as_str()),
            };
            (index, label, ts.to_string())
        })
        .collect();
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| items[a.0].file_name.cmp(&items[b.0].file_name))
    });
    entries
}

#[allow(clippy::too_many_arguments)]
fn stat_card(
    palette: &Palette,
    id: &'static str,
    icon: AssetIcon,
    color: Hsla,
    label: &'static str,
    value: String,
    sub: String,
    target: Filter,
    cx: &mut Context<PdmApp>,
) -> AnyElement {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded(px(8.0))
        .border_1()
        .border_color(palette.border_subtle)
        .bg(palette.surface)
        .cursor_pointer()
        .hover(|s| s.bg(palette.hover).border_color(palette.border))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(icon_element(icon, color, px(13.0)))
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child(label),
                ),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text)
                .child(value),
        )
        .child(
            div()
                .min_w_0()
                .font_family("Space Mono")
                .text_xs()
                .text_color(palette.faint)
                .child(sub),
        )
        .on_click(cx.listener(move |this: &mut PdmApp, _, _, cx| {
            this.filter = target;
            this.category_filter = None;
            this.selection.clear();
            cx.notify();
        }))
        .into_any_element()
}

fn section_header(
    palette: &Palette,
    strings: &crate::i18n::Strings,
    id: &'static str,
    title: &'static str,
    count: Option<String>,
    target: Option<Filter>,
    cx: &mut Context<PdmApp>,
) -> AnyElement {
    let mut row = div().flex().flex_row().items_center().gap_2().pb_2().child(
        div()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text)
            .child(title),
    );
    if let Some(count) = count {
        row = row.child(mono_element(
            count,
            palette.faint,
            px(11.0),
            FontWeight::NORMAL,
        ));
    }
    row = row.child(div().flex_1());
    if let Some(target) = target {
        row = row.child(
            Button::new(id)
                .rounded(px(6.0))
                .ghost()
                .small()
                .label(strings.view_all)
                .on_click(cx.listener(move |this: &mut PdmApp, _, _, cx| {
                    this.filter = target;
                    this.category_filter = None;
                    this.selection.clear();
                    cx.notify();
                })),
        );
    }
    row.into_any_element()
}

fn panel(palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(8.0))
        .border_1()
        .border_color(palette.border_subtle)
        .bg(palette.surface)
        .overflow_hidden()
}

fn empty_state(palette: &Palette, title: &'static str, body: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .px_3()
        .py_6()
        .child(
            div()
                .size(px(44.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.border)
                .bg(palette.accent)
                .flex()
                .items_center()
                .justify_center()
                .child(icon_element(
                    AssetIcon::CloudDownload,
                    palette.primary,
                    px(22.0),
                )),
        )
        .child(text_element(
            title,
            palette.text,
            px(14.0),
            FontWeight::SEMIBOLD,
        ))
        .child(text_element(
            body,
            palette.faint,
            px(12.0),
            FontWeight::NORMAL,
        ))
        .into_any_element()
}

fn activity_row(
    palette: &Palette,
    label: &str,
    color: Hsla,
    file_name: &str,
    ts: &str,
    is_last: bool,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .when(!is_last, |this| {
            this.border_b_1().border_color(palette.border_subtle)
        })
        .child(div().size(px(7.0)).rounded_full().bg(color).flex_shrink_0())
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .truncate()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(palette.text)
                .child(file_name.to_string()),
        )
        .child(
            div()
                .flex_shrink_0()
                .font_family("Space Mono")
                .text_xs()
                .text_color(palette.faint)
                .child(format::format_relative(ts)),
        )
        .into_any_element()
}

impl PdmApp {
    pub(crate) fn render_dashboard(
        &self,
        palette: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.loading && !self.loaded_once {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(text_element(
                    "Loading downloads…",
                    palette.faint,
                    px(13.0),
                    FontWeight::NORMAL,
                ))
                .into_any_element();
        }
        let (all, downloading, _queued, _paused, completed, failed) = self.counts();
        let strings = crate::i18n::strings_for(&self.settings.locale);
        let total_speed: i64 = self
            .downloads
            .iter()
            .filter(|d| format::is_active(&d.status))
            .map(|d| self.anims.downloads.speed(&d.id, d.speed))
            .sum();
        let total_bytes: i64 = self
            .downloads
            .iter()
            .fold(0i64, |acc, d| acc.saturating_add(d.downloaded_bytes.max(0)));
        let speed_sub = if total_speed > 0 {
            format::format_speed(total_speed)
        } else {
            "no transfer now".to_string()
        };
        let completed_sub = if all > 0 {
            format!(
                "{}% of library",
                (completed as f64 / all as f64 * 100.0).round() as i64
            )
        } else {
            "no downloads yet".to_string()
        };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0()
                    .child(text_element(
                        strings.dashboard_title,
                        palette.text,
                        px(20.0),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(text_element(
                        strings.dashboard_subtitle,
                        palette.faint,
                        px(12.0),
                        FontWeight::NORMAL,
                    )),
            )
            .child(div().flex_1())
            .child(
                Button::new("dash-refresh")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .compact()
                    .icon(AssetIcon::RefreshCw)
                    .tooltip("Refresh (F5)")
                    .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                        this.send(Command::Load);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("dash-batch")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::ListChecks)
                    .label("Batch download")
                    .tooltip("Add many links")
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.open_batch(window, cx);
                    })),
            )
            .child(
                Button::new("dash-add")
                    .rounded(px(6.0))
                    .primary()
                    .small()
                    .icon(AssetIcon::Plus)
                    .label("Add download")
                    .tooltip("Add download (Ctrl+N)")
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.open_add(window, cx);
                    })),
            );

        let stats = div()
            .flex()
            .flex_row()
            .gap_3()
            .w_full()
            .child(stat_card(
                palette,
                "stat-active",
                AssetIcon::Download,
                palette.primary,
                strings.stat_active,
                downloading.to_string(),
                speed_sub,
                Filter::Downloading,
                cx,
            ))
            .child(stat_card(
                palette,
                "stat-completed",
                AssetIcon::CircleCheck,
                palette.success,
                strings.stat_completed,
                completed.to_string(),
                completed_sub,
                Filter::Completed,
                cx,
            ))
            .child(stat_card(
                palette,
                "stat-total",
                AssetIcon::DownloadTray,
                palette.info,
                strings.stat_total,
                format::format_bytes(Some(total_bytes)),
                "all listed downloads".to_string(),
                Filter::All,
                cx,
            ))
            .child(stat_card(
                palette,
                "stat-failed",
                AssetIcon::CircleAlert,
                palette.danger,
                strings.stat_failed,
                failed.to_string(),
                "open failed list".to_string(),
                Filter::Failed,
                cx,
            ));

        let actives = active_indices(&self.downloads);
        let mut active_panel = panel(palette);
        if actives.is_empty() {
            active_panel = active_panel.child(empty_state(
                palette,
                "Nothing downloading",
                "Active transfers will appear here.",
            ));
        } else {
            let shown = actives.len().min(5);
            for (pos, &index) in actives.iter().take(5).enumerate() {
                active_panel = active_panel.child(self.render_active_row(
                    palette,
                    &self.downloads[index],
                    pos + 1 == shown,
                    cx,
                ));
            }
        }
        let active_section = div()
            .flex()
            .flex_col()
            .child(section_header(
                palette,
                strings,
                "dash-view-active",
                strings.section_active,
                Some(actives.len().to_string()),
                Some(Filter::Downloading),
                cx,
            ))
            .child(active_panel);

        let recents = recent_indices(&self.downloads);
        let mut recent_panel = panel(palette);
        if recents.is_empty() {
            recent_panel = recent_panel.child(empty_state(
                palette,
                "No downloads yet",
                "Recent downloads will appear here.",
            ));
        } else {
            let shown = recents.len().min(6);
            for (pos, &index) in recents.iter().take(6).enumerate() {
                recent_panel = recent_panel.child(self.render_recent_row(
                    palette,
                    &self.downloads[index],
                    pos + 1 == shown,
                    cx,
                ));
            }
        }
        let recent_section = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(section_header(
                palette,
                strings,
                "dash-view-recent",
                strings.section_recent,
                None,
                Some(Filter::All),
                cx,
            ))
            .child(recent_panel);

        let entries = activity_entries(&self.downloads);
        let mut activity_panel = panel(palette);
        if entries.is_empty() {
            activity_panel = activity_panel.child(
                div()
                    .px_3()
                    .py_3()
                    .text_sm()
                    .text_color(palette.faint)
                    .child("No recent activity"),
            );
        } else {
            let shown = entries.len().min(6);
            for (pos, (index, label, ts)) in entries.iter().take(6).enumerate() {
                let item = &self.downloads[*index];
                activity_panel = activity_panel.child(activity_row(
                    palette,
                    label,
                    palette.status_color(&item.status),
                    &item.file_name,
                    ts,
                    pos + 1 == shown,
                ));
            }
        }
        let activity_section = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(section_header(
                palette,
                strings,
                "dash-view-activity",
                strings.section_activity,
                None,
                None,
                cx,
            ))
            .child(activity_panel);

        div()
            .id("dashboard-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.dashboard_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(ScrollKind::Dashboard, event, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_4()
                    .child(header)
                    .child(stats)
                    .child(active_section)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_4()
                            .w_full()
                            .child(recent_section)
                            .child(activity_section),
                    ),
            )
            .into_any_element()
    }

    fn render_active_row(
        &self,
        palette: &Palette,
        item: &DownloadDto,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fraction = self.anims.downloads.fraction(
            &item.id,
            format::progress_of(item.downloaded_bytes, item.total_bytes),
        );
        let status_color = palette.status_color(&item.status);
        let category_color = self.category_color(palette, item.category_id);
        let bar: AnyElement = if item.total_bytes.unwrap_or(0) > 0 {
            progress_bar(palette, fraction, status_color, px(5.0))
        } else {
            self.bar_view(
                cx,
                SharedString::from(format!("dash-indet-{}", item.id)),
                palette.border,
                status_color,
                px(5.0),
                !self.reduce_motion,
            )
            .into_any_element()
        };
        let pause_id = item.id.clone();
        let cancel_id = item.id.clone();

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .when(!is_last, |this| {
                this.border_b_1().border_color(palette.border_subtle)
            })
            .child(
                div()
                    .size(px(36.0))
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
                        px(18.0),
                    )),
            )
            .child(
                div()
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
                    .child(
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
                                    .child(
                                        item.category
                                            .clone()
                                            .unwrap_or_else(|| "Other".to_string()),
                                    ),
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
                                    .child(domain_of(
                                        item.final_url.as_deref().unwrap_or(&item.url),
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(190.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(bar)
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
            .child(
                div()
                    .w(px(104.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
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
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        Button::new(SharedString::from(format!("dash-pause-{}", item.id)))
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
                    )
                    .child(
                        Button::new(SharedString::from(format!("dash-cancel-{}", item.id)))
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::Square)
                            .tooltip("Cancel")
                            .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                                cx.stop_propagation();
                                this.focused_id = Some(cancel_id.clone());
                                this.selection = vec![cancel_id.clone()];
                                this.cancel_selection(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_recent_row(
        &self,
        palette: &Palette,
        item: &DownloadDto,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status_color = palette.status_color(&item.status);
        let category_color = self.category_color(palette, item.category_id);
        let reveal_id = item.id.clone();

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .when(!is_last, |this| {
                this.border_b_1().border_color(palette.border_subtle)
            })
            .child(
                div()
                    .size(px(32.0))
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
                        px(18.0),
                    )),
            )
            .child(
                div()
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
                    .child(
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
                                    .child(
                                        item.category
                                            .clone()
                                            .unwrap_or_else(|| "Other".to_string()),
                                    ),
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
                                    .child(format::format_bytes(Some(
                                        item.total_bytes.unwrap_or(item.downloaded_bytes),
                                    ))),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(124.0))
                    .flex_shrink_0()
                    .text_right()
                    .truncate()
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.faint)
                    .child(format::format_date(recent_ts(item))),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_1()
                    .child(
                        div()
                            .size(px(7.0))
                            .rounded_full()
                            .bg(status_color)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color)
                            .child(format::status_label(&item.status)),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("dash-reveal-{}", item.id)))
                    .rounded(px(6.0))
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(AssetIcon::FolderOpen)
                    .tooltip("Show in folder")
                    .on_click(cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.send(Command::Reveal(reveal_id.clone()));
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{active_indices, activity_entries, recent_indices};
    use crate::models::DownloadDto;

    fn dto(
        id: &str,
        status: &str,
        speed: i64,
        created: &str,
        completed: Option<&str>,
    ) -> DownloadDto {
        DownloadDto {
            id: id.to_string(),
            url: format!("https://example.com/{id}"),
            final_url: None,
            file_name: format!("{id}.bin"),
            destination: String::new(),
            directory: String::new(),
            category_id: None,
            category: None,
            total_bytes: Some(100),
            downloaded_bytes: 10,
            status: status.to_string(),
            error: None,
            supports_ranges: false,
            connections: 0,
            active_connections: 0,
            speed,
            eta_secs: None,
            created_at: created.to_string(),
            started_at: None,
            completed_at: completed.map(|value| value.to_string()),
            scheduled_at: None,
            queued: false,
            segments: Vec::new(),
            mirrors: Vec::new(),
            speed_limit: None,
        }
    }

    #[test]
    fn active_sorted_fastest_first() {
        let items = vec![
            dto("a", "downloading", 100, "2026-01-02T00:00:00Z", None),
            dto("b", "paused", 999, "2026-01-02T00:00:00Z", None),
            dto("c", "connecting", 500, "2026-01-03T00:00:00Z", None),
            dto("d", "queued", 10000, "2026-01-01T00:00:00Z", None),
        ];
        assert_eq!(active_indices(&items), vec![2, 0, 3]);
    }

    #[test]
    fn recent_sorted_by_completion_then_creation() {
        let items = vec![
            dto(
                "a",
                "completed",
                0,
                "2026-01-01T00:00:00Z",
                Some("2026-01-05T00:00:00Z"),
            ),
            dto(
                "b",
                "completed",
                0,
                "2026-01-02T00:00:00Z",
                Some("2026-01-03T00:00:00Z"),
            ),
            dto("c", "downloading", 0, "2026-01-04T00:00:00Z", None),
        ];
        assert_eq!(recent_indices(&items), vec![0, 2, 1]);
    }

    #[test]
    fn activity_labels_and_order() {
        let items = vec![
            dto(
                "a",
                "completed",
                0,
                "2026-01-01T00:00:00Z",
                Some("2026-01-06T00:00:00Z"),
            ),
            dto("b", "queued", 0, "2026-01-05T00:00:00Z", None),
            dto("c", "failed", 0, "2026-01-02T00:00:00Z", None),
        ];
        let entries = activity_entries(&items);
        assert_eq!(entries[0].0, 0);
        assert_eq!(entries[0].1, "Completed");
        assert_eq!(entries[1].1, "Added");
        assert_eq!(entries[2].1, "Failed");
    }
}
