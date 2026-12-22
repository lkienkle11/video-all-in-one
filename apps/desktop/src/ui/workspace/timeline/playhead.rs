//! The draggable playhead.

use super::{
    geometry, handle_playhead_key,
    view::{DragTarget, TimelineView},
    STEP_SMALL_MS,
};
use crate::ui::theme;
use gpui_kit::{
    component::ActiveTheme, div, prelude::*, px, relative, AccessibleAction, Context, CursorStyle,
    MouseButton, MouseDownEvent, Orientation, Role, TestSupportExt, Window,
};
use vaio_core::{
    domain::time::TimeMs,
    i18n::{tr, Text},
};

const PLAYHEAD_HIT_WIDTH_PX: f32 = 24.0;
const PLAYHEAD_CAP_HEIGHT_PX: f32 = 10.0;

impl TimelineView {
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
            .on_key_down(cx.listener(handle_playhead_key));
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
