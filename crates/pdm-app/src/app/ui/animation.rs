//! Central animation state for the app view: smooth-scroll controllers,
//! download display smoothing, updater progress smoothing, and the single
//! shared frame loop that drives scroll easing.
//!
//! Performance contract:
//! - The scroll frame loop runs only while a controller is animating and
//!   stops itself when every controller settles (idle CPU stays ~zero).
//! - Download/update smoothing ticks on the existing 120 ms poll loop and
//!   reports "settled" so the view stops repainting for motion.
//! - Reduced motion (Settings → Appearance, mirrored in
//!   `AppSettings::reduce_motion`) snaps every value instantly; scroll
//!   smoothing additionally requires `AppSettings::scroll_smoothing`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::*;

use pdm_ui::motion::AnimatedValue;

use super::animations::download::DownloadAnimator;
use super::animations::scroll::{ScrollKind, SmoothScroll};
use crate::app::PdmApp;

/// Wheel/trackpad multiplier applied to native deltas before easing.
pub(crate) const SCROLL_SENSITIVITY: f32 = 1.0;

/// All animation state owned by the view, grouped so `PdmApp` stays lean.
pub(crate) struct AppAnimations {
    pub scrolls: HashMap<ScrollKind, SmoothScroll>,
    pub scroll_loop_running: bool,
    pub downloads: DownloadAnimator,
    /// Smoothed updater download fraction (0..1).
    pub update: AnimatedValue,
    last_tick: Instant,
}

impl AppAnimations {
    pub fn new() -> Self {
        let mut scrolls = HashMap::new();
        for kind in [
            ScrollKind::MainList,
            ScrollKind::Sidebar,
            ScrollKind::Settings,
            ScrollKind::AddDialog,
            ScrollKind::BatchDialog,
            ScrollKind::HistoryDialog,
            ScrollKind::Details,
        ] {
            scrolls.insert(kind, SmoothScroll::new());
        }
        Self {
            scrolls,
            scroll_loop_running: false,
            downloads: DownloadAnimator::new(),
            update: AnimatedValue::new(0.0),
            last_tick: Instant::now(),
        }
    }

    fn dt(&mut self) -> Duration {
        let dt = self.last_tick.elapsed();
        self.last_tick = Instant::now();
        dt
    }
}

impl PdmApp {
    /// The `ScrollHandle` a kind animates. Handles are cheap `Rc` clones;
    /// callers clone before mutating `anims` to satisfy the borrow checker.
    pub(crate) fn scroll_handle(&self, kind: ScrollKind) -> &ScrollHandle {
        match kind {
            ScrollKind::MainList => &self.scroll,
            ScrollKind::Sidebar => &self.sidebar_scroll,
            ScrollKind::Settings => &self.settings_scroll,
            ScrollKind::AddDialog => &self.add_scroll,
            ScrollKind::BatchDialog => &self.batch_scroll,
            ScrollKind::HistoryDialog => &self.history_scroll,
            ScrollKind::Details => &self.details_scroll,
        }
    }

    /// Advance download/updater display smoothing. Returns `true` while
    /// any displayed value is still converging (caller repaints).
    pub(crate) fn tick_animations(&mut self) -> bool {
        let dt = self.anims.dt();
        let reduced = self.settings.reduce_motion;
        let mut animating = self.anims.downloads.tick(&self.downloads, dt, reduced);
        let up_total = if self.update_total > 0 {
            self.update_total
        } else {
            self.update_size
        };
        let up_target = if up_total > 0 {
            (self.update_downloaded as f32 / up_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.anims.update.set_target(up_target);
        animating |= self.anims.update.tick(dt, reduced);
        animating
    }

    /// Smoothed updater progress fraction for display (0..1).
    pub(crate) fn update_fraction_smooth(&self) -> f32 {
        self.anims.update.value().clamp(0.0, 1.0)
    }

    /// Wheel/trackpad handler for smooth containers. When smoothing is
    /// enabled the event is consumed (native instant scrolling is stopped)
    /// and the controller eases toward the accumulated target. When
    /// disabled or reduced, the event is left alone so GPUI scrolls
    /// natively. Horizontal-only deltas always fall through to native.
    pub(crate) fn on_smooth_wheel(
        &mut self,
        kind: ScrollKind,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.reduce_motion || !self.settings.scroll_smoothing {
            return;
        }
        // Only smooth discrete mouse-wheel notches (Lines). Trackpad and
        // high-resolution pixel deltas (Pixels) already scroll smoothly
        // with native momentum in GPUI — intercepting them replaced that
        // with our 16ms loop and caused shaking, especially in the
        // settings/details (info) panels where trackpads dominate.
        if !matches!(event.delta, ScrollDelta::Lines(_)) {
            return;
        }
        let delta = event.delta.pixel_delta(window.line_height());
        let dy = f32::from(delta.y);
        if dy == 0.0 {
            return;
        }
        let (max_scroll, current_offset) = {
            let handle = self.scroll_handle(kind);
            (
                f32::from(handle.max_offset().height),
                f32::from(handle.offset().y),
            )
        };
        if max_scroll <= 0.0 {
            return;
        }
        cx.stop_propagation();
        let ctrl = self.anims.scrolls.entry(kind).or_default();
        if !ctrl.is_active() {
            // Adopt any externally changed offset (scrollbar drag, keyboard)
            // so easing never fights the user.
            ctrl.sync(current_offset);
        }
        ctrl.on_wheel(dy, max_scroll, SCROLL_SENSITIVITY);
        self.ensure_scroll_loop(cx);
    }

    /// Start the shared scroll frame loop if it is not already running.
    /// The loop ticks every controller at ~60 fps and stops itself (and
    /// clears the flag) once all controllers settle.
    fn ensure_scroll_loop(&mut self, cx: &mut Context<Self>) {
        if self.anims.scroll_loop_running {
            return;
        }
        self.anims.scroll_loop_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let mut still_animating = false;
                let _ = this.update(cx, |this, cx| {
                    still_animating = this.tick_scrolls(cx);
                });
                if !still_animating {
                    break;
                }
            }
            let _ = this.update(cx, |this, _cx| {
                this.anims.scroll_loop_running = false;
            });
        })
        .detach();
    }

    /// One frame of scroll easing for every controller. Returns `true`
    /// while any controller is still moving.
    fn tick_scrolls(&mut self, cx: &mut Context<Self>) -> bool {
        let reduced = self.settings.reduce_motion;
        let kinds = [
            ScrollKind::MainList,
            ScrollKind::Sidebar,
            ScrollKind::Settings,
            ScrollKind::AddDialog,
            ScrollKind::BatchDialog,
            ScrollKind::HistoryDialog,
            ScrollKind::Details,
        ];
        let mut any = false;
        for kind in kinds {
            let (actual, max_scroll) = {
                let handle = self.scroll_handle(kind);
                (
                    f32::from(handle.offset().y),
                    f32::from(handle.max_offset().height),
                )
            };
            let step = {
                let ctrl = self.anims.scrolls.entry(kind).or_default();
                if ctrl.is_active() {
                    // Adopt GPUI's clamped/external offset before easing so
                    // we never fight its clamp_scroll_position pass.
                    ctrl.reconcile(actual, max_scroll);
                    let still = ctrl.tick(reduced);
                    ctrl.clamp_to(max_scroll);
                    Some((ctrl.offset(), still))
                } else {
                    None
                }
            };
            if let Some((offset, still)) = step {
                if (offset - actual).abs() >= 0.25 {
                    self.scroll_handle(kind)
                        .set_offset(Point::new(px(0.0), px(offset)));
                }
                any |= still;
            }
        }
        if any {
            cx.notify();
        }
        any
    }
}
