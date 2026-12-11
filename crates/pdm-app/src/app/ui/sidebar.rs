#![allow(unused_imports)]
//! Sidebar navigation and the list header (title, sort row, captions).

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    theme::ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::services::Command;

use super::super::{Filter, PdmApp, SortKey};
use super::palette::Palette;
use super::widgets::icon_element;

impl PdmApp {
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
        let mut col = div()
            .id("sidebar")
            .flex()
            .flex_col()
            .w(px(212.0))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .p_2()
            .gap_1()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .pt_1()
                    .pb_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.faint)
                            .child("LIBRARY"),
                    )
                    .child(
                        Button::new("collapse-sidebar")
                            .rounded(px(6.0))
                            .ghost()
                            .xsmall()
                            .compact()
                            .icon(AssetIcon::PanelLeftClose)
                            .tooltip("Collapse sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_sidebar = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.nav_item(
                palette,
                "all",
                AssetIcon::Inbox,
                "All Downloads",
                Some(all),
                self.filter == Filter::All && self.category_filter.is_none(),
                Some(Filter::All),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "downloading",
                AssetIcon::Download,
                "Downloading",
                Some(downloading),
                self.filter == Filter::Downloading && self.category_filter.is_none(),
                Some(Filter::Downloading),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "queued",
                AssetIcon::ListChecks,
                "Queues",
                Some(queued),
                self.filter == Filter::Queued && self.category_filter.is_none(),
                Some(Filter::Queued),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "paused",
                AssetIcon::CirclePause,
                "Paused",
                Some(paused),
                self.filter == Filter::Paused && self.category_filter.is_none(),
                Some(Filter::Paused),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "completed",
                AssetIcon::CircleCheck,
                "Completed",
                Some(completed),
                self.filter == Filter::Completed && self.category_filter.is_none(),
                Some(Filter::Completed),
                Some(None),
                None,
                cx,
            ))
            .child(self.nav_item(
                palette,
                "failed",
                AssetIcon::CircleAlert,
                "Failed",
                Some(failed),
                self.filter == Filter::Failed && self.category_filter.is_none(),
                Some(Filter::Failed),
                Some(None),
                None,
                cx,
            ))
            .child(div().h(px(10.0)))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.faint)
                    .px_2()
                    .pb_1()
                    .child("CATEGORIES"),
            )
            .child(self.nav_item(
                palette,
                "cat-all",
                AssetIcon::Tag,
                "All categories",
                None,
                self.category_filter.is_none(),
                None,
                Some(None),
                None,
                cx,
            ));

        for category in &self.categories {
            let count = self.category_count(category.id);
            let color = self.category_color(palette, Some(category.id));
            col = col.child(self.nav_item(
                palette,
                format!("cat-{}", category.id),
                AssetIcon::Tag,
                &category.name,
                Some(count),
                self.category_filter == Some(category.id),
                None,
                Some(Some(category.id)),
                Some(color),
                cx,
            ));
        }

        col.child(div().flex_1())
            .child(
                div()
                    .id("nav-history")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover))
                    .child(icon_element(AssetIcon::Clock, palette.faint, px(16.0)))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(palette.text)
                            .child("History"),
                    )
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
                    .h(px(32.0))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover))
                    .child(icon_element(AssetIcon::Settings, palette.faint, px(16.0)))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(palette.text)
                            .child("Settings"),
                    )
                    .on_click(cx.listener(|this: &mut Self, _, window, cx| {
                        this.open_settings(window, cx);
                    })),
            )
            .into_any_element()
    }

    pub(crate) fn render_list_header(
        &self,
        palette: &Palette,
        visible_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self
            .category_filter
            .and_then(|id| {
                self.categories
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| self.filter.label().to_string());
        let mut row = div()
            .id("list-header")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .border_b_1()
            .border_color(palette.border)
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
                            .icon(if self.show_sidebar {
                                AssetIcon::PanelLeftClose
                            } else {
                                AssetIcon::PanelLeftOpen
                            })
                            .tooltip("Toggle sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| {
                                this.show_sidebar = !this.show_sidebar;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.text)
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(palette.faint).child(format!(
                                "{} of {} download{}",
                                visible_count,
                                self.downloads.len(),
                                if self.downloads.len() == 1 { "" } else { "s" }
                            ))),
                    )
                    .child(div().flex_1()),
            );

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
            .px_3()
            .pb_2()
            .child(div().text_xs().text_color(palette.faint).child("Sort:"));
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
                    .rounded(px(6.0))
                    .xsmall()
                    .compact()
                    .when(active, |b| b.secondary())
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
        row = row.child(sort_row);

        // Column captions
        row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(palette.border)
                .bg(palette.surface)
                .child(div().w(px(20.0)).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w(px(150.0))
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Name"),
                )
                .child(
                    div()
                        .w(px(118.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Status"),
                )
                .child(
                    div()
                        .w(px(172.0))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.faint)
                        .child("Progress"),
                )
                .child(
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
                }),
        )
        .into_any_element()
    }
}
