use super::WorkspaceView;
use crate::ui::{icons::AppIcon, settings::label, toast::open_activity_log};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Sizable, StyledExt,
    },
    div,
    prelude::*,
    ClipboardItem, Context, IntoElement, SharedString,
};
use vaio_core::{
    domain::job::JobState,
    i18n::{failure_text, tr, Text},
};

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
                .p_2()
                .gap_3()
                .child(label("queue-title", tr(language, Text::QueueTitle)).font_semibold())
                .child(
                    Button::new("queue-toggle")
                        .ghost()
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
                    .flex_1()
                    .min_h_0()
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
                        let reason = (row.state() == Some(JobState::Failed))
                            .then(|| tr(language, failure_text(row.failure_kind())));
                        let text = match reason {
                            Some(reason) => format!(
                                "{name} · {} · {:.0}% · {reason}",
                                tr(language, key),
                                row.progress() * 100.,
                            ),
                            None => format!(
                                "{name} · {} · {:.0}%",
                                tr(language, key),
                                row.progress() * 100.,
                            ),
                        };
                        let raw_error = (row.state() == Some(JobState::Failed))
                            .then(|| row.error().map(str::to_owned))
                            .flatten();
                        div()
                            .id(SharedString::from(format!("job-{}", row.id().0)))
                            .test_support()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .aria_label(text.clone())
                            .child(text)
                            .when_some(raw_error, |this, raw_error| {
                                this.child(
                                    Button::new(SharedString::from(format!(
                                        "job-{}-copy-details",
                                        row.id().0
                                    )))
                                    .ghost()
                                    .xsmall()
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
