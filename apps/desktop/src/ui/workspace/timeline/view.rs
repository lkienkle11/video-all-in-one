//! Renders the timeline ruler, segment track and draggable playhead.

use super::{geometry, render_ruler, render_segments, TrackSurface, STEP_SMALL_MS};
use crate::{
    state::AppState,
    ui::{settings::SettingsView, theme, workspace::preview::PreviewView},
};
use gpui_kit::{
    accesskit, canvas,
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    px, relative, AccessibleAction, Bounds, Context, CursorStyle, Entity, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Orientation, Pixels,
    Render, Role, Subscription, TestSupportExt, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::{
    domain::time::TimeMs,
    i18n::{tr, Text},
};

const PLAYHEAD_HIT_WIDTH_PX: f32 = 24.0;
const STEP_LARGE_MS: u64 = 10_000;

#[derive(Clone, Copy)]
struct PlayheadDrag {
    grab_offset: Pixels,
    start_x: Pixels,
    moved: bool,
}

/// Interactive timeline panel: time ruler, track with segments, and playhead.
pub struct TimelineView {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    preview: Entity<PreviewView>,
    playhead_focus: FocusHandle,
    track_bounds: Rc<Cell<Bounds<Pixels>>>,
    playhead_drag: Option<PlayheadDrag>,
    _subscriptions: Vec<Subscription>,
}

impl TimelineView {
    pub(in crate::ui::workspace) fn new(
        state: Entity<AppState>,
        settings: Entity<SettingsView>,
        preview: Entity<PreviewView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe_in(&preview, window, |this, preview, _, cx| {
                if !preview.read(cx).is_ready() {
                    this.playhead_drag = None;
                }
                cx.notify();
            }),
        ];
        Self {
            state,
            settings,
            preview,
            playhead_focus: cx.focus_handle().tab_stop(true),
            track_bounds: Rc::new(Cell::new(Bounds::default())),
            playhead_drag: None,
            _subscriptions: subscriptions,
        }
    }

    fn seek_to(&mut self, target: TimeMs, window: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.seek_to(target, window, cx));
    }

    fn start_playhead_drag(&mut self, pointer_x: Pixels, cx: &mut Context<Self>) {
        let preview = self.preview.read(cx);
        let bounds = self.track_bounds.get();
        let center_x = bounds.origin.x
            + px(geometry::x_of(
                preview.position(),
                f32::from(bounds.size.width),
                preview.duration(),
            ));
        self.playhead_drag = Some(PlayheadDrag {
            grab_offset: pointer_x - center_x,
            start_x: pointer_x,
            moved: false,
        });
        cx.notify();
    }

    fn update_playhead_drag(
        &mut self,
        pointer_x: Pixels,
        finish: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = (if finish {
            self.playhead_drag.take()
        } else {
            self.playhead_drag
        }) else {
            return;
        };
        if drag.moved || pointer_x != drag.start_x {
            drag.moved = true;
            if !finish {
                self.playhead_drag = Some(drag);
            }
            self.drag_playhead_to(pointer_x - drag.grab_offset, window, cx);
        }
        if finish {
            cx.notify();
        }
    }

    fn drag_playhead_to(&mut self, window_x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let (duration, bounds) = (self.preview.read(cx).duration(), self.track_bounds.get());
        let target = geometry::time_at(
            f32::from(window_x - bounds.origin.x),
            f32::from(bounds.size.width),
            duration,
        );
        self.seek_to(target, window, cx);
    }

    fn step_playhead(
        &mut self,
        forward: bool,
        step_ms: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let preview = self.preview.read(cx);
        if !preview.is_ready() {
            return false;
        }
        let current = preview.position();
        let target = if forward {
            current.0.saturating_add(step_ms)
        } else {
            current.0.saturating_sub(step_ms)
        };
        self.seek_to(TimeMs(target), window, cx);
        true
    }

    pub(super) fn handle_playhead_a11y_action(
        &mut self,
        action: AccessibleAction,
        data: Option<&accesskit::ActionData>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            AccessibleAction::Increment => {
                self.step_playhead(true, STEP_SMALL_MS, window, cx);
            }
            AccessibleAction::Decrement => {
                self.step_playhead(false, STEP_SMALL_MS, window, cx);
            }
            AccessibleAction::SetValue => {
                if let Some(accesskit::ActionData::NumericValue(value)) = data {
                    if value.is_finite() {
                        self.seek_to(TimeMs(value.max(0.0).round() as u64), window, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_playhead_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform || mods.function {
            return;
        }
        let step = if mods.shift {
            STEP_LARGE_MS
        } else {
            STEP_SMALL_MS
        };
        let forward = match event.keystroke.key.as_str() {
            "left" => false,
            "right" => true,
            _ => return,
        };
        if self.step_playhead(forward, step, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn render_playhead(
        &self,
        duration: TimeMs,
        position: TimeMs,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let (language, unit, extra) = (settings.language(), settings.time_unit(), theme::extra(cx));
        let is_focused = self.playhead_focus.is_focused(window);
        let ratio = geometry::x_of(position, 1.0, duration);
        let cursor = if self.playhead_drag.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        let mut playhead = div()
            .id("timeline-playhead")
            .test_support()
            .track_focus(&self.playhead_focus)
            .role(Role::Slider)
            .aria_label(tr(language, Text::TimelinePlayhead))
            .aria_value(position.format(unit))
            .aria_numeric_value(position.0 as f64)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(duration.0 as f64)
            .aria_numeric_value_step(STEP_SMALL_MS as f64)
            .aria_orientation(Orientation::Horizontal)
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(PLAYHEAD_HIT_WIDTH_PX))
            .left(relative(ratio))
            .ml(px(-PLAYHEAD_HIT_WIDTH_PX / 2.0))
            .flex()
            .flex_col()
            .items_center()
            .cursor(cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    this.playhead_focus.focus(window, cx);
                    this.start_playhead_drag(ev.position.x, cx);
                    cx.stop_propagation();
                }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.handle_playhead_key(ev, window, cx)
            }));
        for action in [
            AccessibleAction::Increment,
            AccessibleAction::Decrement,
            AccessibleAction::SetValue,
        ] {
            let view = cx.entity().clone();
            playhead = playhead.on_a11y_action(action, move |data, window, cx| {
                view.update(cx, |this, cx| {
                    this.handle_playhead_a11y_action(action, data, window, cx)
                });
            });
        }
        playhead
            .child(
                div()
                    .w(px(12.))
                    .h(px(10.))
                    .rounded_b(px(3.))
                    .bg(extra.timeline_playhead)
                    .when(is_focused, |this| {
                        this.border_2().border_color(cx.theme().ring)
                    }),
            )
            .child(div().w(px(2.)).flex_1().bg(extra.timeline_playhead))
    }

    fn render_drag_listener(&self, cx: &Context<Self>) -> impl IntoElement {
        let (move_view, up_view) = (cx.entity().clone(), cx.entity().clone());
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let move_view = move_view.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() && move_view.read(cx).playhead_drag.is_some() {
                        move_view.update(cx, |this, cx| {
                            if ev.pressed_button == Some(MouseButton::Left) {
                                this.update_playhead_drag(ev.position.x, false, window, cx);
                            } else if this.playhead_drag.take().is_some() {
                                cx.notify();
                            }
                        });
                    }
                });
                let up_view = up_view.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase.bubble()
                        && ev.button == MouseButton::Left
                        && up_view.read(cx).playhead_drag.is_some()
                    {
                        up_view.update(cx, |this, cx| {
                            this.update_playhead_drag(ev.position.x, true, window, cx)
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

impl Render for TimelineView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let (language, unit, extra) = (settings.language(), settings.time_unit(), theme::extra(cx));
        let (active, duration, position) = {
            let preview = self.preview.read(cx);
            (preview.is_ready(), preview.duration(), preview.position())
        };
        let track_bg = if active {
            extra.timeline_track
        } else {
            cx.theme().muted
        };
        let segs = render_segments(&self.state, active, duration, language, extra, cx);
        let playhead = active.then(|| self.render_playhead(duration, position, window, cx));
        let drag_listener = active.then(|| self.render_drag_listener(cx));

        let track = TrackSurface {
            inner: div()
                .id("timeline-track")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(cx.theme().radius)
                .bg(track_bg)
                .children(segs)
                .children(playhead)
                .children(drag_listener),
            disabled: !active,
            bounds_out: self.track_bounds.clone(),
        }
        .test_support();

        div()
            .id("workspace-timeline")
            .test_support()
            .aria_label(tr(language, Text::TimelineTitle))
            .v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .px_3()
            .py_2()
            .gap_0()
            .child(render_ruler(active, duration, unit, cx))
            .child(track)
    }
}
