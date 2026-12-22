//! Renders the timeline ruler, segment track and draggable playhead.

use super::super::{
    preview::PreviewView,
    segments::{add_error_text, text_node},
};
use super::{
    filmstrip::Filmstrip,
    geometry::{self, render_ruler, TrackSurface},
    header, render_drag_listener, render_segments, STEP_SMALL_MS,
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
    px, AccessibleAction, Bounds, Context, Entity, FocusHandle, MouseButton, MouseDownEvent,
    Pixels, Render, Subscription, TestSupportExt, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::{
    domain::time::TimeMs,
    draft::list::{AddError, Edge, SegmentId},
    i18n::{tr, Text},
};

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
    pub(super) settings: Entity<SettingsView>,
    preview: Entity<PreviewView>,
    pub(super) playhead_focus: FocusHandle,
    /// Where the focus goes when a resize ends, so the Delete key still reaches the workspace.
    pub(in crate::ui::workspace) return_focus: Option<FocusHandle>,
    track_bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<TrackDrag>,
    hint: Option<AddError>,
    filmstrip: Filmstrip,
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
        let filmstrip = Filmstrip::new(&state, &settings, cx);
        let subscriptions = vec![
            cx.observe(&state, |this, _, cx| {
                this.refresh_filmstrip(cx);
                cx.notify();
            }),
            cx.observe(&filmstrip.thumbnails, |this, _, cx| {
                this.refresh_filmstrip(cx);
                cx.notify();
            }),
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
            filmstrip,
            _subscriptions: subscriptions,
        }
    }

    fn refresh_filmstrip(&mut self, cx: &mut Context<Self>) {
        let selected = self.state.read(cx).selected();
        let source = selected.map(|s| (s.path().to_owned(), s.info().duration));
        self.filmstrip.refresh(source, cx);
    }

    pub(super) fn fit_filmstrip(&mut self, width: f32, cx: &mut Context<Self>) {
        if self.filmstrip.set_width(width) {
            self.refresh_filmstrip(cx);
            cx.notify();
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

    pub(super) fn is_dragging_playhead(&self) -> bool {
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
        let strip = self.filmstrip.render(cx);
        let spans: Vec<_> = self
            .state
            .read(cx)
            .selected_times()
            .map_or_else(Vec::new, |times| {
                let segments = times.list().segments().iter();
                segments.map(|seg| (seg.start(), seg.end())).collect()
            });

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
                .child(strip)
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
            // An empty timeline stays free of text.
            .when(self.state.read(cx).selected().is_some(), |this| {
                this.child(header::render(spans.into_iter(), language, unit))
            })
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
