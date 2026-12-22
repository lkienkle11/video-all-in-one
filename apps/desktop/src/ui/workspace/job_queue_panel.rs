use super::WorkspaceView;
use crate::{
    commands::{export::Reexport, repeat::effective_state},
    state::{spawn_reexport, AppState, FailureAction, PickReexportFolder},
    ui::{
        icons::AppIcon,
        settings::label,
        toast::{notify_actions, open_activity_log, ActionCallback, ToastLevel},
    },
};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    base::ElementExt as _,
    component::{
        button::{Button, ButtonVariants},
        Sizable, StyledExt,
    },
    div,
    prelude::*,
    relative, App, ClipboardItem, Context, Entity, IntoElement, SharedString, Window,
};
use std::{collections::HashSet, rc::Rc};
use vaio_core::{
    domain::job::{JobId, JobState},
    i18n::{failure_text, tr, Language, Text},
};
use vaio_platform::file_dialog::pick_folder;

pub fn row_percent(state: JobState, progress: f32) -> Option<u8> {
    match state {
        JobState::Failed => None,
        JobState::Succeeded => Some(100),
        JobState::Queued | JobState::Running | JobState::Cancelled => {
            Some(((progress * 100.).floor() as u8).min(99))
        }
    }
}

pub(super) fn render(
    view: &WorkspaceView,
    collapsed: bool,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let jobs = view.state.read(cx).jobs();
    if !collapsed {
        if let Some((reveal_id, _)) = view.reveal_job {
            if let Some(index) = jobs.iter().position(|row| row.id() == reveal_id) {
                view.queue_scroll.scroll_to_item(index);
            }
        }
    }
    let reveal_pending = !collapsed && view.reveal_job.is_some();
    let activity_log = tr(language, Text::ActivityLog);
    div()
        .id("workspace-queue")
        .test_support()
        .v_flex()
        .size_full()
        .min_h_0()
        .child(
            div()
                .h_flex()
                .min_w_0()
                .when(collapsed, |this| this.h_full().items_center())
                .p_2()
                .gap_3()
                .child(
                    label("queue-title", tr(language, Text::QueueTitle))
                        .min_w_0()
                        .truncate()
                        .font_semibold(),
                )
                .child(
                    Button::new("queue-toggle")
                        .ghost()
                        .flex_none()
                        .label(tr(
                            language,
                            if collapsed {
                                Text::QueueExpand
                            } else {
                                Text::QueueCollapse
                            },
                        ))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.queue_collapsed_override = Some(!collapsed);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("activity-log-button")
                        .ghost()
                        .flex_none()
                        .icon(AppIcon::Bell.icon())
                        .accessibility_label(activity_log)
                        .tooltip(activity_log)
                        .on_click(cx.listener(|view, _, window, cx| {
                            open_activity_log(view.settings.clone(), window, cx)
                        })),
                ),
        )
        .when(!collapsed, |this| {
            this.child(
                div()
                    .id("queue-rows")
                    .test_support()
                    .v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(&view.queue_scroll)
                    .p_3()
                    .when(jobs.is_empty(), |this| {
                        this.child(label("queue-empty", tr(language, Text::QueueEmpty)))
                    })
                    .children(jobs.iter().map(|row| {
                        let id = row.id();
                        let failed = row.state() == Some(JobState::Failed);
                        let key = match row.state() {
                            Some(JobState::Queued) => Text::JobQueued,
                            Some(JobState::Running) => Text::JobRunning,
                            Some(JobState::Succeeded) => Text::JobSucceeded,
                            Some(JobState::Failed) => Text::JobFailed,
                            Some(JobState::Cancelled) => Text::JobCancelled,
                            None => Text::JobUnknown,
                        };
                        let name = row
                            .video_name()
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("#{}", row.id().0));
                        let state = tr(language, key);
                        let percent =
                            row_percent(row.state().unwrap_or(JobState::Queued), row.progress());
                        let state_progress = match percent {
                            Some(percent) => format!("· {state} · {percent}%"),
                            None => format!("· {state}"),
                        };
                        let reason = failed.then(|| tr(language, failure_text(row.failure_kind())));
                        let status = match reason {
                            Some(reason) => format!("{state_progress} · {reason}"),
                            None => state_progress.clone(),
                        };
                        let text = format!("{name} {status}");
                        let raw_error = row.error().filter(|_| failed).map(str::to_owned);
                        let content = div()
                            .id(SharedString::from(format!("job-{}", row.id().0)))
                            .test_support()
                            .h_flex()
                            .w_full()
                            .min_w_0()
                            .items_start()
                            .gap_2()
                            .aria_label(text)
                            .child(
                                div()
                                    .h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_start()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "job-{}-name",
                                                row.id().0
                                            )))
                                            .test_support()
                                            .min_w_0()
                                            .truncate()
                                            .when(reason.is_some(), |this| {
                                                this.flex_shrink_0().max_w(relative(0.25))
                                            })
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "job-{}-status",
                                                row.id().0
                                            )))
                                            .test_support()
                                            .h_flex()
                                            .items_start()
                                            .gap_1()
                                            .when(reason.is_none(), |this| {
                                                this.flex_none().whitespace_nowrap()
                                            })
                                            .when(reason.is_some(), |this| this.flex_1().min_w_0())
                                            .aria_label(status)
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .whitespace_nowrap()
                                                    .child(state_progress),
                                            )
                                            .when_some(reason, |this, reason| {
                                                this.child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(format!("· {reason}")),
                                                )
                                            }),
                                    ),
                            )
                            .when_some(raw_error, |this, raw_error| {
                                this.child(
                                    Button::new(SharedString::from(format!(
                                        "job-{}-copy-details",
                                        row.id().0
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .flex_none()
                                    .label(tr(language, Text::QueueCopyDetails))
                                    .on_click(
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                raw_error.clone(),
                                            ));
                                        },
                                    ),
                                )
                            })
                            .when(failed, |this| {
                                this.child(
                                    Button::new(SharedString::from(format!("job-retry-{}", id.0)))
                                        .ghost()
                                        .xsmall()
                                        .flex_none()
                                        .label(tr(language, Text::ExportRetry))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if let Some(scheduler) = view.state.read(cx).scheduler()
                                            {
                                                scheduler.retry(id);
                                            }
                                        })),
                                )
                            });
                        div()
                            .id(SharedString::from(format!("job-row-{}", id.0)))
                            .test_support()
                            .flex_none()
                            .child(content)
                    })),
            )
        })
        .when(reveal_pending, |this| {
            let view = cx.weak_entity();
            this.on_prepaint(move |bounds, window, cx| {
                // Resizable panels adjust across frames when expanding from collapsed; re-apply
                // scroll_to_item until the container bounds settle.
                window.defer(cx, move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        let Some((id, prev_bounds)) = view.reveal_job else {
                            return;
                        };
                        if prev_bounds == Some(bounds) {
                            view.reveal_job = None;
                        } else {
                            view.reveal_job = Some((id, Some(bounds)));
                            cx.notify();
                        }
                    });
                });
            })
        })
}

pub(super) fn notify_failure(
    window: &mut Window,
    cx: &mut Context<WorkspaceView>,
    language: Language,
    id: JobId,
    title: String,
    body: &str,
    action: FailureAction,
) {
    let details_view = cx.weak_entity();
    let details: ActionCallback = Rc::new(move |_, cx| {
        let _ = details_view.update(cx, |view, cx| {
            if let Some(index) = view
                .state
                .read(cx)
                .jobs()
                .iter()
                .position(|row| row.id() == id)
            {
                view.queue_collapsed_override = Some(false);
                view.reveal_job = Some((id, None));
                view.queue_scroll.scroll_to_item(index);
                cx.notify();
            }
        });
    });
    let action_view = cx.weak_entity();
    let (action_label, action_cb): (SharedString, ActionCallback) = match action {
        FailureAction::RetryPrecise => (
            tr(language, Text::ExportFailureRetryPrecise).into(),
            Rc::new(move |window, cx| {
                let _ = action_view.update(cx, |view, cx| {
                    spawn_reexport(
                        &view.state,
                        id,
                        Reexport::Reencode,
                        false,
                        language,
                        window,
                        cx,
                    );
                });
            }),
        ),
        FailureAction::ChooseFolder => (
            tr(language, Text::ExportFailureChooseFolder).into(),
            Rc::new(move |window, cx| {
                let _ = action_view.update(cx, |view, cx| {
                    let start_dir = view.export_folder_start_dir(cx);
                    let picker = cx.try_global::<PickReexportFolder>().cloned();
                    cx.spawn_in(window, async move |view, cx| {
                        let chosen = match picker {
                            Some(override_fn) => (override_fn.0)(),
                            None => pick_folder(start_dir.as_deref()).await,
                        };
                        if let Some(folder) = chosen {
                            let _ = view.update_in(cx, |view, window, cx| {
                                spawn_reexport(
                                    &view.state,
                                    id,
                                    Reexport::Folder(folder),
                                    false,
                                    language,
                                    window,
                                    cx,
                                );
                            });
                        }
                    })
                    .detach();
                });
            }),
        ),
        FailureAction::Retry => (
            tr(language, Text::ExportRetry).into(),
            Rc::new(move |_, cx| {
                let _ = action_view.update(cx, |view, cx| {
                    if let Some(scheduler) = view.state.read(cx).scheduler() {
                        scheduler.retry(id);
                    }
                });
            }),
        ),
    };
    notify_actions(
        window,
        cx,
        ToastLevel::Error,
        title,
        body,
        vec![
            (tr(language, Text::ExportFailureDetails).into(), details),
            (action_label, action_cb),
        ],
    );
}

/// The ids of the jobs of the state that have failed (excluding pending retries) and succeeded.
pub(super) fn job_results(state: &Entity<AppState>, cx: &App) -> (HashSet<JobId>, HashSet<JobId>) {
    let state = state.read(cx);
    let retrying = state
        .scheduler()
        .map(|scheduler| scheduler.retrying())
        .unwrap_or_default();
    let jobs = state.jobs();
    let failed = jobs
        .iter()
        .filter(|j| {
            j.state()
                .is_some_and(|s| effective_state(j.id(), s, &retrying) == JobState::Failed)
                && !state.retry_report_pending(j.id())
        })
        .map(|j| j.id())
        .collect();
    let succeeded = jobs
        .iter()
        .filter(|j| j.state() == Some(JobState::Succeeded))
        .map(|j| j.id())
        .collect();
    (failed, succeeded)
}
