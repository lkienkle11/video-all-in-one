//! Renders the timeline ruler, segment track and draggable playhead.

use super::super::{
    preview::PreviewView,
    segments::{add_error_text, text_node},
};
use super::{
    geometry::{self, render_ruler, TrackSurface},
    render_drag_listener, render_segments, STEP_SMALL_MS,
};
use crate::{
    state::AppState,
    ui::{settings::SettingsView, theme},
};
use gpui_kit::{
    accesskit,
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    px, relative, AccessibleAction, Bounds, Context, CursorStyle, Entity, FocusHandle, MouseButton,
    MouseDownEvent, Orientation, Pixels, Render, Role, Subscription, TestSupportExt, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::{
    domain::time::TimeMs,
    draft::list::{AddError, Edge, SegmentId},
    i18n::{tr, Text},
};

const PLAYHEAD_HIT_WIDTH_PX: f32 = 24.0;
const PLAYHEAD_CAP_HEIGHT_PX: f32 = 10.0;
/// A press becomes a drag only after the pointer moved this far from where it started.
const DRAG_THRESHOLD_PX: f32 = 4.0;

#[derive(Clone, Copy)]
pub(super) enum DragTarget {
    Playhead,
    Create(TimeMs),
    Body(SegmentId),
    Resize(SegmentId, Edge, TimeMs),
}

#[derive(Clone, Copy)]
struct TrackDrag {
    target: DragTarget,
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
    /// Where the focus goes when a resize ends, so the Delete key still reaches the workspace.
    pub(in crate::ui::workspace) return_focus: Option<FocusHandle>,
    track_bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<TrackDrag>,
    hint: Option<AddError>,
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
                    this.drag = None;
                    this.hint = None;
                }
                cx.notify();
            }),
        ];
        Self {
            state,
            settings,
            preview,
            playhead_focus: cx.focus_handle().tab_stop(true),
            return_focus: None,
            track_bounds: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            hint: None,
            _subscriptions: subscriptions,
        }
    }

    fn seek_to(&mut self, target: TimeMs, window: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.seek_to(target, window, cx));
    }

    pub(super) fn start_drag(
        &mut self,
        event: &MouseDownEvent,
        target: DragTarget,
        cx: &mut Context<Self>,
    ) {
        let preview = self.preview.read(cx);
        let bounds = self.track_bounds.get();
        let time = match target {
            DragTarget::Playhead => Some(preview.position()),
            DragTarget::Resize(_, _, time) => Some(time),
            _ => None,
        };
        let start_x = event.position.x;
        let grab_offset = time.map_or(px(0.), |time| {
            start_x
                - bounds.left()
                - px(geometry::x_of(
                    time,
                    f32::from(bounds.size.width),
                    preview.duration(),
                ))
        });
        self.drag = Some(TrackDrag {
            target,
            grab_offset,
            start_x,
            moved: false,
        });
        if !matches!(target, DragTarget::Playhead) {
            self.hint = None;
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn has_drag(&self) -> bool {
        self.drag.is_some()
    }

    fn is_dragging_playhead(&self) -> bool {
        self.drag
            .is_some_and(|drag| matches!(drag.target, DragTarget::Playhead))
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        cx.notify();
    }

    pub(super) fn update_drag(
        &mut self,
        pointer_x: Pixels,
        finish: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.drag else { return };
        drag.moved |= f32::from((pointer_x - drag.start_x).abs()) >= DRAG_THRESHOLD_PX;
        self.drag = (!finish).then_some(drag);
        let to = self.time_at(pointer_x - drag.grab_offset, cx);
        if matches!(drag.target, DragTarget::Playhead) {
            if drag.moved {
                self.seek_to(to, window, cx);
            }
        } else if finish {
            if drag.moved && matches!(drag.target, DragTarget::Resize(..)) {
                match &self.return_focus {
                    Some(focus) => focus.focus(window, cx),
                    None => window.blur(cx),
                }
            }
            self.hint = super::edit_segments(
                &self.state,
                drag.target,
                drag.moved,
                to,
                self.settings.read(cx).time_unit(),
                cx,
            );
        }
        if finish {
            cx.notify();
        }
    }

    fn time_at(&self, x: Pixels, cx: &Context<Self>) -> TimeMs {
        let bounds = self.track_bounds.get();
        geometry::time_at(
            f32::from(x - bounds.left()),
            f32::from(bounds.size.width),
            self.preview.read(cx).duration(),
        )
    }

    pub(super) fn step_playhead(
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
        let cursor = if self.is_dragging_playhead() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        let on_press = || {
            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.playhead_focus.focus(window, cx);
                this.start_drag(ev, DragTarget::Playhead, cx);
            })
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
            .on_key_down(cx.listener(super::handle_playhead_key));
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
                    .w_full()
                    .h(px(PLAYHEAD_HIT_WIDTH_PX))
                    .mt(px(PLAYHEAD_CAP_HEIGHT_PX - PLAYHEAD_HIT_WIDTH_PX))
                    .flex_shrink_0()
                    .flex()
                    .items_end()
                    .justify_center()
                    .cursor(cursor)
                    .on_mouse_down(MouseButton::Left, on_press())
                    .child(
                        div()
                            .w(px(12.))
                            .h(px(PLAYHEAD_CAP_HEIGHT_PX))
                            .rounded_b(px(3.))
                            .bg(extra.timeline_playhead)
                            .when(is_focused, |this| {
                                this.border_2().border_color(cx.theme().ring)
                            }),
                    ),
            )
            .child(
                div()
                    .w(px(2.))
                    .flex_1()
                    .bg(extra.timeline_playhead)
                    .cursor(cursor)
                    .on_mouse_down(MouseButton::Left, on_press()),
            )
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
        let drag_listener = active.then(|| render_drag_listener(self.is_dragging_playhead(), cx));

        let track = TrackSurface {
            inner: div()
                .id("timeline-track")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(cx.theme().radius)
                .bg(track_bg)
                .when(active, |this| {
                    this.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, ev: &MouseDownEvent, _, cx| {
                            view.start_drag(
                                ev,
                                DragTarget::Create(view.time_at(ev.position.x, cx)),
                                cx,
                            );
                        }),
                    )
                })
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
            .when_some(self.hint.filter(|_| active), |this, error| {
                this.child(
                    text_node("timeline-hint", add_error_text(error, language))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                )
            })
    }
}
