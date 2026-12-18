#![allow(unused_imports)]
//! Sidebar navigation and the list header (title, sort row, captions).

use gpui::prelude::*;
use gpui::*;
use pdm_ui::{Button, IconName as AssetIcon};

use crate::services::Command;

use super::super::checkbox_visual;
use super::super::{Filter, PdmApp, SortKey};
use super::palette::Palette;
use super::widgets::icon_element;

/// File-category icon, matched by category name so every category gets a
/// meaningful Lucide glyph instead of a generic tag.
fn category_icon(name: &str) -> AssetIcon {
    match name.trim().to_ascii_lowercase().as_str() {
        "documents" => AssetIcon::FileText,
        "music" => AssetIcon::FileMusic,
        "video" => AssetIcon::Film,
        "programs" => AssetIcon::FileCog,
        "compressed" => AssetIcon::FileArchive,
        "images" => AssetIcon::FileImage,
        "other" => AssetIcon::File,
        _ => AssetIcon::Tag,
    }
}

impl PdmApp {
    fn sidebar_section_label(&self, palette: &Palette, label: &str) -> AnyElement {
        div()
            .px_2()
            .pt_3()
            .pb_1()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.muted_text)
            .child(label.to_string())
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_sidebar(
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
        let strings = crate::i18n::strings_for(&self.settings.locale);
        let collapsed = self.sidebar_collapsed;
        let width_start = if collapsed { 216.0 } else { 56.0 };
        let width_target = if collapsed { 56.0 } else { 216.0 };
        let mut col = div()
            .id("sidebar")
            .flex()
            .flex_col()
            .w(if collapsed { px(56.0) } else { px(216.0) })
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .p_2()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.sidebar_scroll)
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.on_smooth_wheel(
                    super::animations::scroll::ScrollKind::Sidebar,
                    event,
                    window,
                    cx,
                );
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .pt_1()
                    .pb_1()
                    .when(!collapsed, |this| {
                        this.child(
                            div()
                                .flex_1()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.muted_text)
                                .child(strings.section_library),
                        )
                    })
                    .when(collapsed, |this| this.justify_center())
                    .child(
                        Button::new("collapse-sidebar")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(if collapsed {
                                AssetIcon::PanelLeftOpen
                            } else {
                                AssetIcon::PanelLeftClose
                            })
                            .tooltip("Toggle sidebar labels (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.sidebar_collapsed = !this.sidebar_collapsed;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.nav_item(
                palette,
                "dashboard",
                AssetIcon::LayoutDashboard,
                strings.nav_dashboard,
                None,
                self.filter == Filter::Dashboard && self.category_filter.is_none(),
                Some(Filter::Dashboard),
                Some(None),
                Some(palette.primary),
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "all",
                AssetIcon::Inbox,
                strings.nav_all,
                Some(all),
                self.filter == Filter::All && self.category_filter.is_none(),
                Some(Filter::All),
                Some(None),
                None,
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "downloading",
                AssetIcon::Download,
                strings.nav_downloading,
                Some(downloading),
                self.filter == Filter::Downloading && self.category_filter.is_none(),
                Some(Filter::Downloading),
                Some(None),
                Some(palette.primary),
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "queued",
                AssetIcon::ListChecks,
                strings.nav_queued,
                Some(queued),
                self.filter == Filter::Queued && self.category_filter.is_none(),
                Some(Filter::Queued),
                Some(None),
                Some(palette.info),
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "paused",
                AssetIcon::CirclePause,
                strings.nav_paused,
                Some(paused),
                self.filter == Filter::Paused && self.category_filter.is_none(),
                Some(Filter::Paused),
                Some(None),
                Some(palette.warning),
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "completed",
                AssetIcon::CircleCheck,
                strings.nav_completed,
                Some(completed),
                self.filter == Filter::Completed && self.category_filter.is_none(),
                Some(Filter::Completed),
                Some(None),
                Some(palette.success),
                collapsed,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "failed",
                AssetIcon::CircleAlert,
                strings.nav_failed,
                Some(failed),
                self.filter == Filter::Failed && self.category_filter.is_none(),
                Some(Filter::Failed),
                Some(None),
                Some(palette.danger),
                collapsed,
                cx,
            ))
            .child(div().h(px(6.0)))
            .when(!collapsed, |this| {
                this.child(self.sidebar_section_label(palette, strings.section_categories))
            })
            .child(self.nav_item(
                palette,
                "cat-all",
                AssetIcon::Tag,
                strings.nav_all_categories,
                None,
                self.category_filter.is_none(),
                None,
                Some(None),
                None,
                collapsed,
                cx,
            ));

        // Count once per render instead of scanning every download for each
        // category (previously O(categories × downloads) on every frame).
        let mut category_counts: std::collections::HashMap<i64, usize> =
            std::collections::HashMap::new();
        for item in &self.downloads {
            if let Some(id) = item.category_id {
                *category_counts.entry(id).or_default() += 1;
            }
        }
        for category in &self.categories {
            let count = category_counts.get(&category.id).copied().unwrap_or(0);
            let color = self.category_color(palette, Some(category.id));
            col = col.child(self.nav_item(
                palette,
                format!("cat-{}", category.id),
                category_icon(&category.name),
                &category.name,
                Some(count),
                self.category_filter == Some(category.id),
                None,
                Some(Some(category.id)),
                Some(color),
                collapsed,
                cx,
            ));
        }

        col.child(div().flex_1())
            .child(div().h(px(1.0)).mx_2().my_1().bg(palette.border_subtle))
            .when(!collapsed, |this| {
                this.child(self.sidebar_section_label(palette, strings.section_additional))
            })
            .child(
                div()
                    .id("nav-history")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(30.0))
                    .px_2()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(collapsed, |this| this.justify_center())
                    .hover(|s| s.bg(palette.hover))
                    .tooltip(pdm_ui::tooltip_builder(strings.nav_history))
                    .child(icon_element(AssetIcon::Clock, palette.faint, px(16.0)))
                    .when(!collapsed, |this| {
                        this.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(palette.text)
                                .child(strings.nav_history),
                        )
                    })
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
                    .h(px(30.0))
                    .px_2()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(collapsed, |this| this.justify_center())
                    .hover(|s| s.bg(palette.hover))
                    .tooltip(pdm_ui::tooltip_builder(strings.nav_settings))
                    .child(icon_element(AssetIcon::Settings, palette.faint, px(16.0)))
                    .when(!collapsed, |this| {
                        this.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(palette.text)
                                .child(strings.nav_settings),
                        )
                    })
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.open_settings(window, cx);
                    })),
            )
            .with_animation(
                SharedString::from(format!("sidebar-width-{collapsed}")),
                Animation::new(pdm_ui::motion::duration(
                    pdm_ui::motion::BASE_MS,
                    self.reduce_motion,
                ))
                .with_easing(pdm_ui::motion::ease_in_out),
                move |this, delta| {
                    this.w(px(pdm_ui::motion::lerp(width_start, width_target, delta)))
                },
            )
            .into_any_element()
    }

    pub(crate) fn render_list_header(
        &self,
        palette: &Palette,
        visible: &[usize],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = crate::i18n::strings_for(&self.settings.locale);
        let title = self
            .category_filter
            .and_then(|id| {
                self.categories
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| self.filter.label(strings).to_string());
        let pill_title = title.clone();
        let all_visible_selected = !visible.is_empty()
            && visible
                .iter()
                .all(|&i| self.selection.contains(&self.downloads[i].id));
        // Sort controls live on the title row, right-aligned.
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
            .flex_shrink_0()
            .child(
                div()
                    .pr_1()
                    .text_xs()
                    .text_color(palette.muted_text)
                    .child("Sort"),
            );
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
                    .rounded(px(999.0))
                    .xsmall()
                    .compact()
                    .when(active, |b| b.secondary().rounded(px(999.0)))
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

        let row = div()
            .id("list-header")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .border_b_1()
            .border_color(palette.border_subtle)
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
                            .icon(if self.show_sidebar && !self.sidebar_collapsed {
                                AssetIcon::PanelLeftClose
                            } else {
                                AssetIcon::PanelLeftOpen
                            })
                            .tooltip("Toggle sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                if !this.show_sidebar {
                                    this.show_sidebar = true;
                                    this.sidebar_collapsed = false;
                                } else if !this.sidebar_collapsed {
                                    this.sidebar_collapsed = true;
                                } else {
                                    this.show_sidebar = false;
                                    this.sidebar_collapsed = false;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.text)
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(palette.faint).child(format!(
                                "{} of {} download{}",
                                visible.len(),
                                self.downloads.len(),
                                if self.downloads.len() == 1 { "" } else { "s" }
                            ))),
                    )
                    .when(self.category_filter.is_some(), |this| {
                        this.child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py(px(2.0))
                                .rounded_full()
                                .border_1()
                                .border_color(palette.primary.opacity(0.35))
                                .bg(palette.accent)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(div().size(px(6.0)).rounded_full().bg(palette.primary))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.accent_fg)
                                        .child(pill_title.clone()),
                                ),
                        )
                    })
                    .when(self.checked_count() > 0, |this| {
                        let count = self.checked_count();
                        this.child(
                            div()
                                .id("selection-pill")
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py(px(3.0))
                                .rounded_full()
                                .border_1()
                                .border_color(palette.primary.opacity(0.35))
                                .bg(palette.accent)
                                .cursor_pointer()
                                .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                    this.clear_selection();
                                    cx.stop_propagation();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.accent_fg)
                                        .child(format!("{count} selected")),
                                )
                                .child(
                                    Button::new("clear-selection")
                                        .rounded(px(4.0))
                                        .ghost()
                                        .small()
                                        .compact()
                                        .label("Clear")
                                        .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                            this.clear_selection();
                                            cx.stop_propagation();
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(sort_row),
            );

        // Column captions (Name grows 2.5x via style refinement; the fluent
        // flex_grow() setter is zero-arg in GPUI).
        let mut name_caption = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.muted_text)
            .child("Name");
        name_caption.style().flex_grow = Some(2.5);

        row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .h(px(26.0))
                .px_3()
                .border_t_1()
                .border_color(palette.border_subtle)
                .bg(palette.secondary)
                .child(
                    div()
                        .id("select-all")
                        .w(px(32.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(checkbox_visual(palette, all_visible_selected, "select-all", self.reduce_motion))
                        .on_click(cx.listener({
                            let visible = visible.to_vec();
                            move |this: &mut Self, _, _, cx| {
                                let all = !visible.is_empty()
                                    && visible
                                        .iter()
                                        .all(|&i| this.selection.contains(&this.downloads[i].id));
                                if all {
                                    let remove: Vec<String> = visible
                                        .iter()
                                        .map(|&i| this.downloads[i].id.clone())
                                        .collect();
                                    this.selection.retain(|id| !remove.contains(id));
                                } else {
                                    for &i in &visible {
                                        let id = &this.downloads[i].id;
                                        if !this.selection.contains(id) {
                                            this.selection.push(id.clone());
                                        }
                                    }
                                }
                                cx.notify();
                            }
                        })),
                )
                .child(name_caption)
                .child(
                    div()
                        .w(px(if self.show_details { 24.0 } else { 118.0 }))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.muted_text)
                        .child(if self.show_details { "" } else { "Status" }),
                )
                .child(
                    div()
                        .w(px(if self.show_details { 120.0 } else { 172.0 }))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.muted_text)
                        .child("Progress"),
                )
                .when(!self.show_details, |this| {
                    this.child(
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
                })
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
                })
                // Reserve row action-button width so captions align with rows below.
                .child(div().w(px(72.0)).flex_shrink_0()),
        )
        .into_any_element()
    }
}
