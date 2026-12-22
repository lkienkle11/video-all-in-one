use super::WorkspaceView;
use crate::{
    commands::{export::Reexport, repeat::effective_state},
    state::{spawn_reexport, AppState, FailureAction, PickReexportFolder},
    ui::{
        icons::AppIcon,
        modal::{queue_current_bar, queue_progress_bar},
        settings::label,
        toast::{notify_actions, open_activity_log, ActionCallback, ToastLevel},
    },
};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    base::ElementExt as _,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Sizable, StyledExt,
    },
    div,
    prelude::*,
    px, relative, App, ClipboardItem, Context, Entity, IntoElement, SharedString, Window,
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

fn render_row(
    row: &crate::state::JobRow,
    language: Language,
    rem: gpui_kit::Pixels,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let id = row.id();
    let running = row.state() == Some(JobState::Running);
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
        .map_or_else(|| format!("#{}", id.0), str::to_owned);
    let state = tr(language, key);
    let percent = row_percent(row.state().unwrap_or(JobState::Queued), row.progress());
    let state_progress =
        percent.map_or_else(|| format!("· {state}"), |p| format!("· {state} · {p}%"));
    let reason = failed.then(|| tr(language, failure_text(row.failure_kind())));
    let status = reason.map_or_else(
        || state_progress.clone(),
        |r| format!("{state_progress} · {r}"),
    );
    let text = format!("{name} {status}");
    let raw_error = row.error().filter(|_| failed).map(str::to_owned);
    let bar_id: SharedString = format!("job-{}-bar", id.0).into();
    let name_el = div()
        .id(SharedString::from(format!("job-{}-name", id.0)))
        .test_support()
        .min_w_0()
        .truncate()
        .when(reason.is_some(), |this| {
            this.flex_shrink_0().max_w(relative(0.25))
        })
        .child(name);
    let reason_el = reason.map(|r| div().flex_1().min_w_0().child(format!("· {r}")));
    let status_el = div()
        .id(SharedString::from(format!("job-{}-status", id.0)))
        .test_support()
        .h_flex()
        .items_start()
        .gap_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .when(reason.is_none(), |t| t.flex_none().whitespace_nowrap())
        .when(reason.is_some(), |t| t.flex_1().min_w_0())
        .aria_label(status)
        .child(div().flex_none().whitespace_nowrap().child(state_progress))
        .children(reason_el);
    let copy_btn = raw_error.map(|raw| {
        Button::new(SharedString::from(format!("job-{}-copy-details", id.0)))
            .ghost()
            .xsmall()
            .flex_none()
            .label(tr(language, Text::QueueCopyDetails))
            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(raw.clone())))
    });
    let retry_btn = failed.then(|| {
        Button::new(SharedString::from(format!("job-retry-{}", id.0)))
            .ghost()
            .xsmall()
            .flex_none()
            .label(tr(language, Text::ExportRetry))
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(scheduler) = view.state.read(cx).scheduler() {
                    scheduler.retry(id);
                }
            }))
    });
    let bar = running.then(|| queue_progress_bar(bar_id, row.progress(), rem, cx));
    let content = div()
        .id(SharedString::from(format!("job-{}", id.0)))
        .test_support()
        .h_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .when(failed, |t| t.items_start())
        .gap_2()
        .aria_label(text)
        .child(
            div()
                .h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .when(failed, |t| t.items_start())
                .gap_2()
                .child(name_el)
                .children(bar)
                .child(status_el),
        )
        .children(copy_btn)
        .children(retry_btn);
    div()
        .id(SharedString::from(format!("job-row-{}", id.0)))
        .test_support()
        .flex_none()
        .child(content)
}

pub(super) fn render(
    view: &WorkspaceView,
    collapsed: bool,
    window: &Window,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let rem = window.rem_size();
    let jobs = view.state.read(cx).jobs();
    if !collapsed {
        if let Some((reveal_id, _)) = view.reveal_job {
            if let Some(index) = jobs.iter().position(|row| row.id() == reveal_id) {
                view.queue_scroll.scroll_to_item(index);
            }
        }
    }
    let activity_log = tr(language, Text::ActivityLog);
    let current = collapsed
        .then(|| jobs.iter().find(|r| r.state() == Some(JobState::Running)))
        .flatten()
        .map(|r| {
            let n = r
                .video_name()
                .map_or_else(|| format!("#{}", r.id().0), str::to_owned);
            (
                n,
                r.progress(),
                row_percent(JobState::Running, r.progress()).unwrap_or(0),
            )
        });
    div()
        .id("workspace-queue")
        .test_support()
        .v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().muted)
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .h_flex()
                .min_w_0()
                .when(collapsed, |this| this.h_full().items_center().px_3())
                .when(!collapsed, |this| this.p_2())
                .gap_3()
                .child(
                    label("queue-title", tr(language, Text::QueueTitle))
                        .min_w_0()
                        .flex_none()
                        .truncate()
                        .text_size(px(13.))
                        .font_semibold(),
                )
                .when_some(current, |this, (name, progress, percent)| {
                    this.child(queue_current_bar(name, progress, percent, rem, cx))
                })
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
                    .gap_2()
                    .when(jobs.is_empty(), |this| {
                        this.child(
                            label("queue-empty", tr(language, Text::QueueEmpty))
                                .text_color(cx.theme().muted_foreground),
                        )
                    })
                    .children(jobs.iter().map(|row| render_row(row, language, rem, cx))),
            )
        })
        .when(!collapsed, |this| {
            let view = cx.weak_entity();
            this.on_prepaint(move |bounds, window, cx| {
                // Keep empty-state above the queue on drag and settle scroll_to_item after expand.
                window.defer(cx, move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        let mut changed = view.queue_height != Some(bounds.size.height);
                        view.queue_height = Some(bounds.size.height);
                        if let Some((id, prev)) = view.reveal_job {
                            view.reveal_job = (prev != Some(bounds)).then_some((id, Some(bounds)));
                            changed |= view.reveal_job.is_some();
                        }
                        if changed {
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
