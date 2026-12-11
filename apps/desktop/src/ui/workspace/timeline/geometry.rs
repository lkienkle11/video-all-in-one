//! Timeline coordinates, time ruler, and measured track surface.

use super::STEP_SMALL_MS;
use gpui_kit::{
    accesskit, canvas, component::ActiveTheme, div, fill, point, prelude::*, px, size, App, Bounds,
    Div, Element, ElementId, GlobalElementId, Hitbox, InspectorElementId, InteractiveElement,
    Interactivity, LayoutId, Pixels, Role, SharedString, Stateful, TestSupportExt, TextAlign,
    TextRun, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::domain::time::{TimeMs, TimeUnit};

const RULER_HEIGHT_PX: f32 = 22.0;

const MIN_LABEL_GAP_PX: f32 = 64.0;

const STEPS_MS: &[u64] = &[
    10, 20, 50, 100, 200, 250, 500, 1_000, 2_000, 5_000, 10_000, 15_000, 30_000, 60_000, 120_000,
    300_000, 600_000, 900_000, 1_800_000, 3_600_000, 7_200_000, 14_400_000, 21_600_000, 43_200_000,
    86_400_000,
];

/// Converts a media timestamp `t` to a horizontal pixel offset inside `[0.0, width]`.
pub fn x_of(t: TimeMs, width: f32, duration: TimeMs) -> f32 {
    if duration.0 == 0 || !width.is_finite() || width <= 0.0 {
        return 0.0;
    }
    let ratio = (t.0 as f64 / duration.0 as f64).clamp(0.0, 1.0);
    (ratio * f64::from(width)) as f32
}

/// Converts a horizontal pixel offset `x` in `[0.0, width]` back to a media timestamp.
pub fn time_at(x: f32, width: f32, duration: TimeMs) -> TimeMs {
    if duration.0 == 0 || !width.is_finite() || width <= 0.0 || !x.is_finite() {
        return TimeMs(0);
    }
    let ratio = (f64::from(x) / f64::from(width)).clamp(0.0, 1.0);
    let ms = (ratio * duration.0 as f64)
        .round()
        .clamp(0.0, duration.0 as f64) as u64;
    TimeMs(ms)
}

/// Picks a ruler tick interval that keeps consecutive labels at least 64 px apart.
pub fn ruler_step(duration: TimeMs, width: f32) -> TimeMs {
    if duration.0 == 0 || !width.is_finite() || width <= 0.0 {
        return TimeMs(0);
    }
    if width < MIN_LABEL_GAP_PX {
        return duration;
    }
    for &step in STEPS_MS {
        if x_of(TimeMs(step), width, duration) >= MIN_LABEL_GAP_PX {
            return TimeMs(step);
        }
    }
    let mut step = *STEPS_MS.last().unwrap_or(&86_400_000);
    while x_of(TimeMs(step), width, duration) < MIN_LABEL_GAP_PX {
        let Some(next) = step.checked_mul(2) else {
            return duration;
        };
        step = next;
    }
    TimeMs(step)
}

pub(super) fn render_ruler(
    active: bool,
    duration: TimeMs,
    unit: TimeUnit,
    cx: &App,
) -> impl IntoElement {
    let (tick_color, text_color) = (cx.theme().border, cx.theme().muted_foreground);
    div()
        .id("timeline-ruler")
        .test_support()
        .w_full()
        .h(px(RULER_HEIGHT_PX))
        .flex_shrink_0()
        .when(active && duration.0 > 0, |this| {
            this.child(
                canvas(
                    move |bounds, window, _| {
                        shape_ruler_ticks(bounds, duration, unit, text_color, window)
                    },
                    move |bounds, ticks, window, cx| {
                        let width = f32::from(bounds.size.width);
                        let line_height = window.rem_size() * 0.9;
                        let mut prev_right = f32::NEG_INFINITY;
                        for (x, shaped) in ticks {
                            let tick_x = bounds.origin.x + px(x.min((width - 1.0).max(0.0)));
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(tick_x, bounds.bottom() - px(6.)),
                                    size(px(1.), px(6.)),
                                ),
                                tick_color,
                            ));
                            let label_w = f32::from(shaped.width);
                            let label_x = (x + 3.0).min((width - label_w - 2.0).max(0.0)).max(0.0);
                            if label_x >= prev_right + 4.0 {
                                let _ = shaped.paint(
                                    point(bounds.origin.x + px(label_x), bounds.origin.y + px(2.)),
                                    line_height,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                                prev_right = label_x + label_w;
                            }
                        }
                    },
                )
                .size_full(),
            )
        })
}

fn shape_ruler_ticks(
    bounds: Bounds<Pixels>,
    duration: TimeMs,
    unit: TimeUnit,
    color: gpui_kit::Hsla,
    window: &mut Window,
) -> Vec<(f32, gpui_kit::ShapedLine)> {
    let width = f32::from(bounds.size.width);
    let raw_step = ruler_step(duration, width);
    let step = if unit == TimeUnit::Seconds && raw_step.0 > 0 && raw_step.0 < STEP_SMALL_MS {
        TimeMs(STEP_SMALL_MS)
    } else {
        raw_step
    };
    if step.0 == 0 || width <= 0.0 {
        return Vec::new();
    }
    let (font, font_size) = (window.text_style().font(), window.rem_size() * 0.72);
    let mut ticks = Vec::new();
    let mut t = 0_u64;
    while t <= duration.0 {
        let text: SharedString = TimeMs(t).format(unit).into();
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        ticks.push((
            x_of(TimeMs(t), width, duration),
            window
                .text_system()
                .shape_line(text, font_size, &[run], None),
        ));
        match t.checked_add(step.0) {
            Some(next) => t = next,
            None => break,
        }
    }
    ticks
}

/// Records track geometry and exposes disabled semantics to accessibility and UI tests.
pub(super) struct TrackSurface {
    pub(super) inner: Stateful<Div>,
    pub(super) disabled: bool,
    pub(super) bounds_out: Rc<Cell<Bounds<Pixels>>>,
}

impl InteractiveElement for TrackSurface {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl Element for TrackSurface {
    type RequestLayoutState = <Stateful<Div> as Element>::RequestLayoutState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.inner)
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        Element::source_location(&self.inner)
    }
    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector, window, cx)
    }
    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.bounds_out.set(bounds);
        self.inner
            .prepaint(id, inspector, bounds, layout, window, cx)
    }
    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner
            .paint(id, inspector, bounds, layout, prepaint, window, cx)
    }
    fn a11y_role(&self) -> Option<Role> {
        Element::a11y_role(&self.inner)
    }
    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        Element::write_a11y_info(&self.inner, node);
        if self.disabled {
            node.set_disabled();
        }
    }
    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui_kit::A11ySubtreeBuilder,
    ) {
        Element::a11y_synthetic_children(&mut self.inner, prepaint, builder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_zero_returns_zero() {
        assert_eq!(x_of(TimeMs(0), 600.0, TimeMs(0)), 0.0);
        assert_eq!(x_of(TimeMs(5_000), 600.0, TimeMs(0)), 0.0);
        assert_eq!(time_at(0.0, 600.0, TimeMs(0)), TimeMs(0));
        assert_eq!(time_at(250.0, 600.0, TimeMs(0)), TimeMs(0));
        assert_eq!(ruler_step(TimeMs(0), 600.0), TimeMs(0));

        assert_eq!(x_of(TimeMs(500), 0.0, TimeMs(1_000)), 0.0);
        assert_eq!(x_of(TimeMs(500), -50.0, TimeMs(1_000)), 0.0);
        assert_eq!(time_at(100.0, 0.0, TimeMs(1_000)), TimeMs(0));
        assert_eq!(time_at(100.0, -50.0, TimeMs(1_000)), TimeMs(0));
        assert_eq!(ruler_step(TimeMs(1_000), 0.0), TimeMs(0));
    }

    #[test]
    fn x_of_and_time_at_clamp_out_of_range() {
        let duration = TimeMs(10_000);
        let width = 800.0;

        assert_eq!(x_of(TimeMs(0), width, duration), 0.0);
        assert_eq!(x_of(TimeMs(10_000), width, duration), width);
        assert_eq!(x_of(TimeMs(25_000), width, duration), width);

        assert_eq!(time_at(-40.0, width, duration), TimeMs(0));
        assert_eq!(time_at(950.0, width, duration), duration);
        assert_eq!(time_at(f32::NAN, width, duration), TimeMs(0));
    }

    #[test]
    fn x_of_and_time_at_round_trip() {
        for (duration_ms, width) in [
            (1_000, 400.0),
            (10_000, 1_000.0),
            (60_000, 800.0),
            (3_600_000, 1_200.0),
        ] {
            let duration = TimeMs(duration_ms);
            for numerator in 0..=4 {
                let t = TimeMs(duration_ms * numerator / 4);
                let x = x_of(t, width, duration);
                assert_eq!(
                    time_at(x, width, duration),
                    t,
                    "round trip failed for t={t:?}, width={width}, duration={duration:?}"
                );
            }
        }
        assert_eq!(
            time_at(
                x_of(TimeMs(3_456), 1_000.0, TimeMs(10_000)),
                1_000.0,
                TimeMs(10_000)
            ),
            TimeMs(3_456)
        );
    }

    #[test]
    fn ruler_step_keeps_labels_at_least_64_px_apart() {
        for (duration_ms, width) in [
            (1_000, 200.0),
            (1_000, 800.0),
            (10_000, 640.0),
            (25_000, 900.0),
            (60_000, 300.0),
            (600_000, 1_000.0),
            (3_600_000, 800.0),
            (86_400_000, 500.0),
        ] {
            let duration = TimeMs(duration_ms);
            let step = ruler_step(duration, width);
            assert!(
                step.0 > 0,
                "step must be positive for {duration:?} at {width}"
            );
            let spacing = x_of(step, width, duration);
            assert!(
                spacing >= 64.0,
                "step {step:?} at width={width}, duration={duration:?} is only {spacing}px"
            );
            let mut prev = 0.0_f32;
            let mut t = step.0;
            while t <= duration_ms {
                let next = x_of(TimeMs(t), width, duration);
                assert!(
                    next - prev >= 64.0 - 1e-3,
                    "labels at {t}ms too close: {}px",
                    next - prev
                );
                prev = next;
                t = t.saturating_add(step.0);
            }
        }
        assert_eq!(ruler_step(TimeMs(10_000), 40.0), TimeMs(10_000));
    }
}
