use super::WorkspaceView;
use crate::{
    state::AppState,
    ui::{icons::AppIcon, settings::label, toast::open_activity_log},
};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Sizable, StyledExt,
    },
    div,
    prelude::*,
    relative, App, ClipboardItem, Context, Entity, IntoElement, SharedString,
};
use std::collections::HashSet;
use vaio_core::{
    domain::job::{JobId, JobState},
    i18n::{failure_text, tr, Text},
};

pub fn row_percent(state: JobState, progress: f32) -> Option<u8> {
    match state {
        JobState::Failed => None,
        JobState::Succeeded => Some(100),
        JobState::Queued | JobState::Running | JobState::Cancelled => {
            Some(((progress * 100.).floor() as u8).min(99))
        }
    }
}

#[cfg(test)]
#[test]
fn row_percent_hides_failures() {
    assert_eq!(row_percent(JobState::Failed, 0.9999999), None);
    assert_eq!(row_percent(JobState::Failed, 0.0), None);
}

#[cfg(test)]
#[test]
fn row_percent_reserves_completion_for_success() {
    assert_eq!(row_percent(JobState::Running, 0.999999), Some(99));
    assert_eq!(row_percent(JobState::Running, 1.0), Some(99));
    assert_eq!(row_percent(JobState::Succeeded, 1.0), Some(100));
}

#[cfg(test)]
#[tokio::test]
async fn row_percent_is_absent_while_failure_evidence_is_retained() {
    use vaio_core::{
        domain::job::{DurationEvidence, FailureKind, FailureStage},
        ports::events::{FailureReport, JobEvent},
    };

    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, rx);
    let id = JobId(91);
    let report = FailureReport {
        message: "export duration differs from expected".into(),
        kind: FailureKind::DurationMismatch,
        stage: FailureStage::Verification,
        duration: Some(DurationEvidence {
            expected_ms: 15_000,
            measured_ms: 16_074,
            lower_ms: 14_866,
            upper_ms: 15_133,
        }),
    };
    state.apply_event(JobEvent::Progress(id, 0.999999));
    state.apply_event(JobEvent::StateChanged(id, JobState::Failed));
    state.apply_event(JobEvent::Failed(id, report.clone()));

    let row = &state.jobs()[0];
    assert_eq!(row_percent(row.state().unwrap(), row.progress()), None);
    assert_eq!(row.failure(), Some(&report));
    assert_eq!(row.failure_kind(), Some(FailureKind::DurationMismatch));
    state.apply_event(JobEvent::StateChanged(id, JobState::Queued));
    assert_eq!(state.jobs()[0].failure(), None);
}

pub(super) fn render(
    view: &WorkspaceView,
    collapsed: bool,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let jobs = view.state.read(cx).jobs();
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
                    .v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p_3()
                    .when(jobs.is_empty(), |this| {
                        this.child(label("queue-empty", tr(language, Text::QueueEmpty)))
                    })
                    .children(jobs.iter().map(|row| {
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
                        let reason = (row.state() == Some(JobState::Failed))
                            .then(|| tr(language, failure_text(row.failure_kind())));
                        let status = match reason {
                            Some(reason) => format!("{state_progress} · {reason}"),
                            None => state_progress.clone(),
                        };
                        let text = format!("{name} {status}");
                        let raw_error = (row.state() == Some(JobState::Failed))
                            .then(|| row.error().map(str::to_owned))
                            .flatten();
                        div()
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
                    })),
            )
        })
}

/// The ids of the jobs of the state that have failed and of those that have finished.
pub(super) fn job_results(state: &Entity<AppState>, cx: &App) -> (HashSet<JobId>, HashSet<JobId>) {
    let jobs = state.read(cx).jobs();
    let ids = |w| {
        jobs.iter()
            .filter(|j| j.state() == Some(w))
            .map(|j| j.id())
            .collect()
    };
    (ids(JobState::Failed), ids(JobState::Succeeded))
}
