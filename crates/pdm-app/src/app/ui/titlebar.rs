#![allow(unused_imports)]
//! Custom title bar, toolbar, and sidebar nav item.

use gpui::prelude::*;
use gpui::*;
use pdm_ui::{Button, IconName as AssetIcon, Input};

use crate::services::Command;

use super::super::{Filter, PdmApp};

/// HWND extraction shared by the Win32 helpers below.
#[cfg(windows)]
pub(crate) fn window_hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::HasWindowHandle;
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => {
            Some(handle.hwnd.get() as windows_sys::Win32::Foundation::HWND)
        }
        _ => None,
    }
}

/// Toggle maximize/restore. Uses the asynchronous window call so it never
/// re-enters GPUI's window procedure from inside an input callback.
#[cfg(windows)]
pub(crate) fn toggle_maximize(window: &Window) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsZoomed, SW_MAXIMIZE, SW_NORMAL, ShowWindowAsync,
    };
    if let Some(hwnd) = window_hwnd(window) {
        unsafe {
            let command = if IsZoomed(hwnd) != 0 {
                SW_NORMAL
            } else {
                SW_MAXIMIZE
            };
            ShowWindowAsync(hwnd, command);
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn toggle_maximize(window: &Window) {
    window.zoom_window();
}

/// Normal un-maximized bounds from Win32 rcNormalPosition; GPUI maximized
/// rect must not persist as restore size.
#[cfg(windows)]
pub(crate) fn normal_window_bounds(window: &Window) -> Option<Bounds<Pixels>> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT};

    let hwnd = window_hwnd(window)?;
    let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    if unsafe { GetWindowPlacement(hwnd, &mut placement) } == 0 {
        return None;
    }
    let rect = placement.rcNormalPosition;
    let scale = window.scale_factor();
    if scale <= 0.0 {
        return None;
    }
    let to_logical = |value: i32| px(value as f32 / scale);
    Some(Bounds {
        origin: point(to_logical(rect.left), to_logical(rect.top)),
        size: size(
            to_logical(rect.right - rect.left),
            to_logical(rect.bottom - rect.top),
        ),
    })
}

/// Clamp windowed window inside monitor work area; saved placements from
/// larger/disconnected displays strand captions off-screen.
#[cfg(windows)]
pub(crate) fn clamp_window_to_work_area(window: &Window) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOZORDER,
        SetWindowPos,
    };

    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    unsafe {
        if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
            return;
        }
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let work = info.rcWork;
        let width = (rect.right - rect.left).min(work.right - work.left);
        let height = (rect.bottom - rect.top).min(work.bottom - work.top);
        let left = rect.left.clamp(work.left, work.right - width);
        let top = rect.top.clamp(work.top, work.bottom - height);
        if left == rect.left
            && top == rect.top
            && width == rect.right - rect.left
            && height == rect.bottom - rect.top
        {
            return;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            left,
            top,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

use super::palette::Palette;
use super::widgets::{icon_element, mono_element};

impl PdmApp {
    pub(crate) fn render_titlebar(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drag_zone = |id: &'static str, this: Div| {
            this.id(id)
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |event, window, cx| {
                    // Consume the event so the platform does not also handle
                    // the same double-click as a maximize toggle.
                    cx.stop_propagation();
                    if event.click_count >= 2 {
                        toggle_maximize(window);
                    } else {
                        window.start_window_move();
                    }
                })
        };

        let maximized = window.is_maximized();
        // Just restored from maximized: the normal rect may be partially
        // off-screen; pull it fully into the work area once.
        #[cfg(windows)]
        if self.prev_maximized && !maximized {
            clamp_window_to_work_area(window);
        }
        self.prev_maximized = maximized;
        let window_control =
            |id: &'static str, icon: AssetIcon, is_close: bool, cx: &mut Context<Self>| {
                div()
                    .id(id)
                    .group(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(44.0))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(palette.text)
                    .hover(|s| {
                        if is_close {
                            s.bg(palette.danger).text_color(palette.danger_fg)
                        } else {
                            s.bg(palette.hover)
                        }
                    })
                    .active(|s| {
                        if is_close {
                            s.bg(palette.danger)
                        } else {
                            s.bg(palette.selected)
                        }
                    })
                    .child(
                        gpui::svg()
                            .path(icon.path())
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(palette.text)
                            .when(is_close, |svg| {
                                svg.group_hover(id, |s| s.text_color(palette.danger_fg))
                            }),
                    )
                    // Caption buttons are plain client controls: platform
                    // NC hit-test swallowed/double-acted clicks;
                    // stop_propagation keeps platform out.
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        match id {
                            "win-min" => window.minimize_window(),
                            "win-max" => toggle_maximize(window),
                            _ => this.request_close(window, cx),
                        }
                        // Repaint the caption icon for the new state.
                        cx.notify();
                    }))
                    .tooltip(pdm_ui::tooltip_builder(match id {
                        "win-min" => "Minimize",
                        "win-max" => {
                            if maximized {
                                "Restore"
                            } else {
                                "Maximize"
                            }
                        }
                        _ => "Close",
                    }))
            };

        div()
            .id("titlebar")
            .flex()
            .flex_row()
            .items_center()
            .h(px(42.0))
            .flex_shrink_0()
            .when(cfg!(target_os = "macos"), |this| this.pl(px(84.0)))
            .border_b_1()
            .border_color(palette.border_subtle)
            .bg(palette.sidebar)
            .child(drag_zone(
                "titlebar-drag-start",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h_full()
                    .px_3()
                    .flex_shrink_0()
                    .child(
                        img("icons/icon.png")
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(5.0))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text)
                            .child("PDM"),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).bg(palette.border).mx_1())
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(palette.faint)
                            .child("Public Download Manager"),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .py(px(1.0))
                            .rounded_full()
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.surface)
                            .font_family("Space Mono")
                            .text_xs()
                            .text_color(palette.faint)
                            .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                    ),
            ))
            .child(drag_zone("titlebar-drag-fill", div().flex_1().h_full()))
            .when(!cfg!(target_os = "macos"), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .h_full()
                        .flex_shrink_0()
                        .ml_2()
                        .child(
                            div()
                                .w(px(1.0))
                                .h(px(16.0))
                                .bg(palette.border_subtle)
                                .mx_2()
                                .flex_shrink_0(),
                        )
                        .child(
                            Button::new("tb-theme")
                                .rounded(px(6.0))
                                .ghost()
                                .small()
                                .compact()
                                .icon(if self.theme_dark {
                                    AssetIcon::Sun
                                } else {
                                    AssetIcon::Moon
                                })
                                .tooltip("Switch theme")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(div().w(px(6.0)))
                        .child(window_control("win-min", AssetIcon::Minus, false, cx))
                        .child(window_control(
                            "win-max",
                            if maximized {
                                AssetIcon::Copy
                            } else {
                                AssetIcon::Square
                            },
                            false,
                            cx,
                        ))
                        .child(window_control("win-close", AssetIcon::X, true, cx)),
                )
            })
            .into_any_element()
    }

    pub(crate) fn render_toolbar(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_selection = self.checked_count() > 0;
        let search = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(30.0))
            .flex_1()
            .min_w(px(180.0))
            .max_w(px(340.0))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search_input.clone())
                        .appearance(true)
                        .bordered(true)
                        .cleanable(true)
                        .leading_icon(AssetIcon::Search)
                        .h(px(30.0)),
                ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(palette.border_subtle)
                    .bg(palette.surface_raised)
                    .font_family("Space Mono")
                    .text_xs()
                    .text_color(palette.muted_text)
                    .child("Ctrl F"),
            );

        let action = |id: &'static str,
                      icon: AssetIcon,
                      label: &'static str,
                      disabled: bool,
                      danger: bool,
                      _this: &Self,
                      cx: &mut Context<Self>| {
            let mut button = Button::new(id)
                .rounded(px(6.0))
                .ghost()
                .small()
                .icon(icon)
                .label(label)
                .disabled(disabled);
            if danger {
                button = button.danger();
            }
            button.on_click(cx.listener(move |this: &mut Self, _, _, cx| match id {
                "act-pause" => this.pause_selection(cx),
                "act-resume" => this.resume_selection(cx),
                "act-cancel" => this.cancel_selection(cx),
                "act-remove" => this.request_remove(cx),
                _ => {}
            }))
        };

        div()
            .id("toolbar")
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(46.0))
            .flex_shrink_0()
            .px_3()
            .border_b_1()
            .border_color(palette.border_subtle)
            .bg(palette.background)
            .child(search)
            .child(div().w(px(2.0)))
            .child(
                Button::new("tb-add")
                    .rounded(px(6.0))
                    .primary()
                    .small()
                    .icon(AssetIcon::Plus)
                    .label("Add download")
                    .tooltip("Add download (Ctrl+N)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_add(window, cx);
                    })),
            )
            .child(
                Button::new("tb-batch")
                    .rounded(px(6.0))
                    .secondary()
                    .small()
                    .icon(AssetIcon::ListChecks)
                    .label("Batch")
                    .tooltip("Add many links")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_batch(window, cx);
                    })),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h(px(20.0))
                    .mx_1()
                    .bg(palette.border_subtle)
                    .flex_shrink_0(),
            )
            .child(
                Button::new("act-refresh")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .compact()
                    .icon(AssetIcon::RefreshCw)
                    .tooltip("Refresh (F5)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(Command::Load);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .child(
                        Button::new("act-telemetry")
                            .rounded(px(6.0))
                            .ghost()
                            .small()
                            .compact()
                            .selected(self.show_telemetry)
                            .icon(AssetIcon::LayoutDashboard)
                            .label("Speed")
                            .tooltip("Speed and engine telemetry")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_telemetry = !this.show_telemetry;
                                cx.notify();
                            })),
                    )
                    .when(self.show_telemetry, |this| {
                        let row = |label: &'static str, value: String| {
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(div().text_xs().text_color(palette.faint).child(label))
                                .child(mono_element(
                                    value,
                                    palette.text,
                                    px(12.0),
                                    FontWeight::MEDIUM,
                                ))
                        };
                        let session_total: i64 = self
                            .downloads
                            .iter()
                            .fold(0i64, |acc, d| acc.saturating_add(d.downloaded_bytes.max(0)));
                        let limit_text = self
                            .settings
                            .global_speed_limit
                            .map(|v| crate::format::format_speed(v as i64))
                            .unwrap_or_else(|| "unlimited".to_string());
                        this.child(gpui::deferred(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .top(px(32.0))
                                .w(px(264.0))
                                .p_3()
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(palette.border)
                                .bg(palette.surface_raised)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .pb_2()
                                        .border_b_1()
                                        .border_color(palette.border)
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(palette.text)
                                                .child("Engine telemetry"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(1.0))
                                                .rounded_full()
                                                .border_1()
                                                .border_color(palette.success.opacity(0.35))
                                                .bg(palette.success.opacity(0.12))
                                                .font_family("Space Mono")
                                                .text_xs()
                                                .text_color(palette.success)
                                                .child("MULTI-CONN"),
                                        ),
                                )
                                .child(row(
                                    "Max connections / file",
                                    self.settings.max_connections.to_string(),
                                ))
                                .child(row(
                                    "Total budget",
                                    self.settings.max_total_connections.to_string(),
                                ))
                                .child(row("Protocol", "HTTP / HTTPS".to_string()))
                                .child(row("Speed limit", limit_text))
                                .child(row(
                                    "Downloaded (listed)",
                                    crate::format::format_bytes(Some(session_total)),
                                )),
                        ))
                    }),
            )
            .child(
                Button::new("act-details")
                    .rounded(px(6.0))
                    .ghost()
                    .small()
                    .compact()
                    .selected(self.show_details)
                    .icon(AssetIcon::Info)
                    .tooltip("Toggle details (Ctrl+I)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_details = !this.show_details;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(action(
                "act-pause",
                AssetIcon::Pause,
                "Pause",
                !self.selection_can_pause(),
                false,
                self,
                cx,
            ))
            .child(action(
                "act-resume",
                AssetIcon::Play,
                "Resume",
                !self.selection_can_resume(),
                false,
                self,
                cx,
            ))
            .child(action(
                "act-cancel",
                AssetIcon::Square,
                "Cancel",
                !self.selection_can_cancel(),
                false,
                self,
                cx,
            ))
            .child(div().w(px(1.0)).h(px(20.0)).bg(palette.border_subtle))
            .child(action(
                "act-remove",
                AssetIcon::Trash,
                "Remove",
                !has_selection,
                true,
                self,
                cx,
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn nav_item(
        &self,
        palette: &Palette,
        id: impl Into<SharedString>,
        icon: AssetIcon,
        label: &str,
        count: Option<usize>,
        active: bool,
        filter: Option<Filter>,
        category_id: Option<Option<i64>>,
        color_override: Option<Hsla>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = if active {
            color_override.unwrap_or(palette.accent_fg)
        } else {
            color_override.unwrap_or(palette.faint)
        };
        let id_str: SharedString = id.into();
        let mut item = div()
            .id(SharedString::from(format!("nav-{id_str}")))
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(30.0))
            .px_2()
            .rounded(px(6.0))
            .cursor_pointer()
            .when(collapsed, |this| this.justify_center())
            .when(!active, |this| this.hover(|s| s.bg(palette.hover)))
            .when(active, |this| {
                let bar_key = SharedString::from(format!("nav-bar-{id_str}"));
                let reduced = self.reduce_motion;
                // Absolute so active rows keep the same icon alignment.
                this.bg(palette.accent).child(
                    div()
                        .absolute()
                        .left(px(3.0))
                        .top(px(8.0))
                        .w(px(2.0))
                        .h(px(14.0))
                        .rounded_full()
                        .bg(palette.primary)
                        .flex_shrink_0()
                        .with_animation(
                            bar_key,
                            Animation::new(pdm_ui::motion::duration(
                                pdm_ui::motion::BASE_MS,
                                reduced,
                            ))
                            .with_easing(pdm_ui::motion::ease_out_cubic),
                            |this, delta| this.h(px(14.0 * delta)),
                        ),
                )
            })
            .child(icon_element(icon, color, px(16.0)))
            .when(!collapsed, |this| {
                this.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .when(active, |this| this.font_weight(FontWeight::MEDIUM))
                        .text_color(if active {
                            palette.accent_fg
                        } else {
                            palette.text
                        })
                        .child(label.to_string()),
                )
            });
        if collapsed {
            item = item.tooltip(pdm_ui::tooltip_builder(label.to_string()));
        }
        if !collapsed && let Some(count) = count.filter(|value| *value > 0) {
            item = item.child(
                div()
                    .flex_shrink_0()
                    .min_w(px(20.0))
                    .h(px(18.0))
                    .px_1()
                    .rounded_full()
                    .bg(if active {
                        palette.primary_fg.opacity(0.16)
                    } else {
                        palette.surface_raised
                    })
                    .border_1()
                    .border_color(if active {
                        palette.primary_fg.opacity(0.10)
                    } else {
                        palette.border_subtle
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Space Mono")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        palette.accent_fg
                    } else {
                        palette.faint
                    })
                    .child(count.to_string()),
            );
        }
        item.on_click(cx.listener(move |this: &mut Self, _, _, cx| {
            if let Some(filter) = filter {
                this.filter = filter;
                this.category_filter = None;
                this.selection.clear();
            }
            if let Some(category) = category_id {
                if filter.is_none() && this.filter == Filter::Dashboard {
                    this.filter = Filter::All;
                }
                this.category_filter = category;
                this.selection.clear();
            }
            cx.notify();
        }))
        .into_any_element()
    }
}
