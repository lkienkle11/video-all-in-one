//! The video timeline: time ruler, segment track and playhead.

pub mod geometry;
pub mod view;

pub use view::TimelineView;

pub const TIMELINE_MIN_PX: f32 = 96.0;
pub const TIMELINE_DEFAULT_PX: f32 = 140.0;

pub(super) fn panel(
    timeline: gpui_kit::Entity<TimelineView>,
    compact: bool,
) -> gpui_kit::component::resizable::ResizablePanel {
    let height = if compact {
        TIMELINE_MIN_PX
    } else {
        TIMELINE_DEFAULT_PX
    };
    gpui_kit::component::resizable::resizable_panel()
        .size(gpui_kit::px(height))
        .size_range(gpui_kit::px(TIMELINE_MIN_PX)..gpui_kit::px(240.))
        .child(timeline)
}

use crate::{state::AppState, ui::theme};
use gpui_kit::{
    accesskit, canvas, component::ActiveTheme, div, fill, point, prelude::*, px, relative, size,
    App, Bounds, Div, Element, ElementId, Entity, GlobalElementId, Hitbox, InspectorElementId,
    InteractiveElement, Interactivity, LayoutId, Pixels, Role, SharedString, Stateful,
    TestSupportExt, TextAlign, TextRun, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    i18n::{tr_fmt, Language, Text},
};

const RULER_HEIGHT_PX: f32 = 22.0;
const STEP_SMALL_MS: u64 = 1_000;

fn render_ruler(active: bool, duration: TimeMs, unit: TimeUnit, cx: &App) -> impl IntoElement {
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
    let raw_step = geometry::ruler_step(duration, width);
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
            geometry::x_of(TimeMs(t), width, duration),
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

fn render_segments(
    state: &Entity<AppState>,
    active: bool,
    duration: TimeMs,
    language: Language,
    extra: theme::Extra,
    cx: &App,
) -> Vec<impl IntoElement> {
    if !active {
        return Vec::new();
    }
    let state = state.read(cx);
    let Some(times) = state.selected_times() else {
        return Vec::new();
    };
    let selected_id = state
        .selected()
        .and_then(|s| state.draft(s.path()))
        .and_then(|d| d.selected);
    times
        .list()
        .segments()
        .iter()
        .map(|seg| {
            let (id, selected) = (seg.id(), selected_id == Some(seg.id()));
            let left = geometry::x_of(seg.start(), 1.0, duration);
            let width = (geometry::x_of(seg.end(), 1.0, duration) - left).max(0.0);
            let name = tr_fmt(language, Text::SegmentName, &[&seg.number().to_string()]);
            let edge = if selected {
                cx.theme().primary
            } else {
                extra.timeline_segment_edge
            };
            div()
                .id(SharedString::from(format!("timeline-segment-{}", id.0)))
                .test_support()
                .aria_label(name)
                .aria_selected(selected)
                .absolute()
                .top(px(4.))
                .bottom(px(4.))
                .left(relative(left))
                .w(relative(width))
                .rounded(cx.theme().radius)
                .bg(extra.timeline_segment)
                .border_1()
                .border_color(edge)
                .overflow_hidden()
        })
        .collect()
}

/// Records track geometry and exposes disabled semantics to accessibility and UI tests.
struct TrackSurface {
    inner: Stateful<Div>,
    disabled: bool,
    bounds_out: Rc<Cell<Bounds<Pixels>>>,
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
    use crate::ui::{settings::SettingsView, workspace::preview::PreviewView};
    use gpui_kit::{AccessibleAction, AppContext, TestAppContext, WindowOptions};
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    };
    use tokio::{runtime::Runtime, sync::mpsc};
    use vaio_core::{settings::Settings, update::UpdateState::Idle};
    use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};

    fn rt() -> &'static Runtime {
        static RT: OnceLock<Runtime> = OnceLock::new();
        RT.get_or_init(|| Runtime::new().unwrap())
    }

    fn open_tl(
        cx: &mut TestAppContext,
    ) -> (
        gpui_kit::AnyWindowHandle,
        Entity<TimelineView>,
        Entity<PreviewView>,
    ) {
        cx.update(gpui_kit::init);
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vaio-tl-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SettingsStore::new(dir);
        let cfg = Settings {
            language: Some(Language::English),
            ..Default::default()
        };
        store.save(&cfg).unwrap();
        let out = cx.update(|cx| {
            let h = rt().handle().clone();
            let state = cx.new(|_| AppState::new(h.clone(), None, mpsc::unbounded_channel().1));
            let set = cx.new(|cx| SettingsView::new(store, Development, Idle, |_, _, _| {}, cx));
            let mut p_out = None;
            let (win, tl) = gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
                let p = cx.new(|cx| PreviewView::new(h, false, set.clone(), w, cx));
                p_out = Some(p.clone());
                cx.new(|cx| TimelineView::new(state, set, p, w, cx))
            })
            .unwrap();
            (win, tl, p_out.unwrap())
        });
        cx.run_until_parked();
        out
    }

    fn node(
        tl: &Entity<TimelineView>,
        d: TimeMs,
        p: TimeMs,
        w: &Window,
        cx: &mut App,
    ) -> accesskit::Node {
        tl.update(cx, |v, cx| {
            let mut n = accesskit::Node::new(Role::Unknown);
            v.render_playhead(d, p, w, cx)
                .into_element()
                .write_a11y_info(&mut n);
            n
        })
    }

    #[gpui_kit::test]
    fn playhead_exposes_increment_decrement_and_set_value_a11y_actions(cx: &mut TestAppContext) {
        let (handle, timeline, _) = open_tl(cx);
        cx.update_window(handle, |_, w, cx| {
            let n = node(&timeline, TimeMs(25_000), TimeMs(5_000), w, cx);
            for a in [
                AccessibleAction::Increment,
                AccessibleAction::Decrement,
                AccessibleAction::SetValue,
            ] {
                assert!(n.supports_action(a), "playhead must support {a:?}");
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn playhead_a11y_actions_seek_clamped(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (handle, timeline, preview) = open_tl(cx);
        let dir = std::env::temp_dir().join(format!("vaio-tl-a11y-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("clip.mp4");
        let fixture = clip.clone();
        rt().spawn_blocking(move || {
            let args = "-v error -y -f lavfi -i testsrc2=size=64x48:rate=10 -t 12 -c:v libx264 -preset ultrafast";
            assert!(std::process::Command::new("ffmpeg").args(args.split_whitespace()).arg(fixture).status().unwrap().success());
        }).await.unwrap();

        cx.update_window(handle, |_, w, cx| {
            preview.update(cx, |p, cx| p.load(clip, w, cx))
        })
        .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !cx.update(|cx| preview.read(cx).loaded() && preview.read(cx).duration().0 > 0) {
            cx.run_until_parked();
            assert!(std::time::Instant::now() < deadline, "preview did not load");
            rt().spawn(async { tokio::time::sleep(std::time::Duration::from_millis(20)).await })
                .await
                .unwrap();
        }

        cx.update_window(handle, |_, w, cx| {
            let dur = preview.read(cx).duration();
            let mut check = |action, val: Option<f64>, expected: f64| {
                let d = val.map(accesskit::ActionData::NumericValue);
                timeline.update(cx, |v, cx| {
                    v.handle_playhead_a11y_action(action, d.as_ref(), w, cx)
                });
                let pos = preview.read(cx).position();
                assert_eq!(
                    node(&timeline, dur, pos, w, cx).numeric_value(),
                    Some(expected)
                );
            };
            check(AccessibleAction::Increment, None, 1_000.0);
            check(AccessibleAction::Decrement, None, 0.0);
            check(AccessibleAction::Decrement, None, 0.0);
            check(AccessibleAction::SetValue, Some(7_500.0), 7_500.0);
            check(AccessibleAction::SetValue, Some(999_999.0), dur.0 as f64);
            check(AccessibleAction::SetValue, Some(f64::NAN), dur.0 as f64);
            check(AccessibleAction::SetValue, Some(-500.0), 0.0);
        })
        .unwrap();
    }
}
