//! Empty state and export queue bar, at the smallest and a large window.

use super::{open_with_state, runtime};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{px, AppContext, TestAppContext};
use vaio_core::{
    domain::job::{JobId, JobState},
    i18n::Language,
    ports::events::JobEvent,
};

const SIZES: [(f32, f32); 2] = [(960., 600.), (1440., 900.)];

#[gpui_kit::test]
fn empty_state_offers_add_files_in_the_middle(cx: &mut TestAppContext) {
    let _runtime = runtime().enter();
    for (width, height) in SIZES {
        let (handle, _, _, _) = open_with_state(cx, Language::Vietnamese, None, width, height);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let area = window.find("workspace-empty").bounds();
            let button = window.find("empty-add-files").bounds();
            assert!(area.size.width >= px(width - 2.), "{width}: {area:?}");
            assert!(button.left() >= area.left() && button.right() <= area.right());
            assert!(button.top() >= area.top() && button.bottom() <= area.bottom());
            let offset = f32::from(button.center().x - area.center().x).abs();
            assert!(offset <= 2., "{width}: button is off centre by {offset}");
            let queue = window.find("workspace-queue").bounds();
            assert!(area.bottom() <= queue.top() + px(1.), "{area:?} {queue:?}");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn running_job_shows_a_progress_bar_in_the_queue(cx: &mut TestAppContext) {
    let _runtime = runtime().enter();
    // 960x600 starts collapsed, 1440x900 starts expanded.
    for ((width, height), id) in SIZES.into_iter().zip(["queue-current-bar", "job-1-bar"]) {
        let (handle, _, state, _) = open_with_state(cx, Language::Vietnamese, None, width, height);
        cx.update(|cx| {
            state.update(cx, |state, cx| {
                state.apply_event(JobEvent::StateChanged(JobId(1), JobState::Running));
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let queue = window.find("workspace-queue").bounds();
            let bar = window.find(id).bounds();
            assert!(bar.size.width >= px(48.), "{id}: {bar:?}");
            assert!(bar.left() >= queue.left() && bar.right() <= queue.right());
            assert!(bar.top() >= queue.top() && bar.bottom() <= queue.bottom());
        })
        .unwrap();
    }
}
