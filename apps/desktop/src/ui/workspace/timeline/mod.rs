//! The video timeline: time ruler, segment track and playhead.

pub(super) mod delete;
mod filmstrip;
pub mod geometry;
mod header;
mod playhead;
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
    canvas, component::ActiveTheme, div, prelude::*, px, relative, App, Context, CursorStyle,
    Entity, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, SharedString, TestSupportExt, Window,
};
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    draft::list::{AddError, Edge},
    i18n::{tr, tr_fmt, Language, Text},
};
use view::DragTarget;

const STEP_SMALL_MS: u64 = 1_000;
const STEP_LARGE_MS: u64 = 10_000;

fn handle_playhead_key(
    view: &mut TimelineView,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<TimelineView>,
) {
    let mods = event.keystroke.modifiers;
    if mods.control || mods.alt || mods.platform {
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
    if view.step_playhead(forward, step, window, cx) {
        cx.stop_propagation();
    }
}

fn render_segments(
    state: &Entity<AppState>,
    active: bool,
    duration: TimeMs,
    language: Language,
    extra: theme::Extra,
    cx: &mut Context<TimelineView>,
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
            let number = id.0;
            let on_press = |target| {
                cx.listener(move |view, ev: &MouseDownEvent, _, cx| {
                    view.start_drag(ev, target, cx);
                })
            };
            let handle = |side, text, which, time| {
                div()
                    .id(SharedString::from(format!(
                        "timeline-segment-{number}-{side}"
                    )))
                    .test_support()
                    .aria_label(tr(language, text))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w_2()
                    .max_w(relative(0.33))
                    .when(which == Edge::Start, |this| this.left_0())
                    .when(which == Edge::End, |this| this.right_0())
                    .cursor(CursorStyle::ResizeLeftRight)
                    .bg(edge)
                    .hover(|style| style.bg(cx.theme().primary_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        on_press(DragTarget::Resize(id, which, time)),
                    )
            };
            div()
                .id(SharedString::from(format!("timeline-segment-{}", id.0)))
                .test_support()
                .aria_label(name.clone())
                .aria_selected(selected)
                .absolute()
                .top(px(4.))
                .bottom(px(4.))
                .left(relative(left))
                .w(relative(width))
                .rounded(cx.theme().radius)
                .bg(extra.timeline_segment.opacity(0.35))
                .border_1()
                .border_color(edge)
                .overflow_hidden()
                .flex()
                .items_center()
                .on_mouse_down(MouseButton::Left, on_press(DragTarget::Body(id)))
                .child(div().w_full().px_2().truncate().text_xs().child(name))
                .child(handle(
                    "start",
                    Text::SegmentStart,
                    Edge::Start,
                    seg.start(),
                ))
                .child(handle("end", Text::SegmentEnd, Edge::End, seg.end()))
        })
        .collect()
}

fn edit_segments(
    state: &Entity<AppState>,
    target: DragTarget,
    moved: bool,
    to: TimeMs,
    unit: TimeUnit,
    cx: &mut App,
) -> Option<AddError> {
    match target {
        DragTarget::Create(_) if !moved => return None,
        DragTarget::Body(_) if moved => return Some(AddError::Overlaps),
        _ => {}
    }
    let source = state.read(cx).selected()?;
    let (path, duration) = (source.path().to_owned(), source.info().duration);
    state
        .update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                let id = match target {
                    DragTarget::Create(anchor) => {
                        draft.times.create_drag(anchor, to, duration, unit)?
                    }
                    DragTarget::Resize(id, edge, _) if moved => {
                        draft.times.drag_edge(id, edge, to, duration, unit);
                        id
                    }
                    DragTarget::Resize(id, ..) | DragTarget::Body(id) => id,
                    DragTarget::Playhead => return Ok(()),
                };
                draft.selected = Some(id);
                Ok(())
            })
        })
        .err()
}

fn render_drag_listener(dragging_playhead: bool, cx: &Context<TimelineView>) -> impl IntoElement {
    let (move_view, up_view) = (cx.entity().clone(), cx.entity().clone());
    canvas(
        move |bounds, window, _| {
            dragging_playhead.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal))
        },
        move |_, hitbox, window, _| {
            if let Some(hitbox) = hitbox {
                window.set_cursor_style(CursorStyle::ClosedHand, &hitbox);
            }
            let move_view = move_view.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase.bubble() && move_view.read(cx).has_drag() {
                    move_view.update(cx, |this, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) {
                            this.update_drag(ev.position.x, false, window, cx);
                        } else {
                            this.cancel_drag(cx);
                        }
                    });
                }
            });
            let up_view = up_view.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                if phase.bubble() && ev.button == MouseButton::Left && up_view.read(cx).has_drag() {
                    up_view.update(cx, |this, cx| {
                        this.update_drag(ev.position.x, true, window, cx)
                    });
                }
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{settings::SettingsView, workspace::preview::PreviewView};
    use gpui_kit::{
        accesskit, AccessibleAction, AppContext, Element, Role, TestAppContext, WindowOptions,
    };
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
