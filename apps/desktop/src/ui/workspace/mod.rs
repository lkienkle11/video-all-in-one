//! The local-media workspace shell.
use crate::splash::{window_marker, Marker};
use crate::ui::{
    modal::{open_dynamic_modal, ModalAction},
    toast::{
        notify_grouped, notify_titled, FailedExports, FinishedExports, ToastCenter, ToastLevel,
    },
};
use crate::{state::AppState, ui::settings::SettingsView};
use gpui_kit::{
    component::{
        resizable::{h_resizable, resizable_panel, v_resizable},
        ActiveTheme,
    },
    div,
    prelude::*,
    px, AppContext, Context, Entity, FocusHandle, IntoElement, Render, Subscription, Task, Window,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        job::{JobId, JobState},
        media::MediaInfo,
        source_check::{check_extension, check_media, source_error_text},
    },
    i18n::{failure_text, tr, tr_fmt, Language, Text},
};
use vaio_media::analysis::{analyze_source, check_source, AnalyzeError};
use vaio_platform::file_dialog::pick_video_files;

pub mod details;
mod export_panel;
mod job_queue_panel;
mod preview;
mod segments;
mod source_list;
mod timeline;
mod toolbar;

pub struct WorkspaceView {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    preview: Entity<preview::PreviewView>,
    timeline: Entity<timeline::TimelineView>,
    editor: Entity<segments::SegmentEditor>,
    export: Entity<export_panel::ExportPanel>,
    queue_collapsed_override: Option<bool>,
    focus: FocusHandle,
    /// How many failed and finished jobs the toasts have already reported.
    /// Jobs that had already failed or finished when the window opened: history, never reported.
    old_failed: HashSet<JobId>,
    old_finished: HashSet<JobId>,
    /// How many failures and successes of this session already had a toast.
    reported_failed: usize,
    reported_finished: usize,
    cancel: CancellationToken,
    _subscriptions: Vec<Subscription>,
}
impl WorkspaceView {
    pub fn new(
        state: Entity<AppState>,
        settings: Entity<SettingsView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_audio(state, settings, true, window, cx)
    }
    /// Tests use null audio; the application constructor enables real audio.
    pub fn with_audio(
        state: Entity<AppState>,
        settings: Entity<SettingsView>,
        audio: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let runtime = state.read(cx).runtime().clone();
        let preview =
            cx.new(|cx| preview::PreviewView::new(runtime, audio, settings.clone(), window, cx));
        let (s, set, p) = (state.clone(), settings.clone(), preview.clone());
        let timeline = cx.new(|cx| timeline::TimelineView::new(s, set, p, window, cx));
        let editor = cx.new(|cx| {
            segments::SegmentEditor::new(
                state.clone(),
                settings.clone(),
                preview.clone(),
                window,
                cx,
            )
        });
        let export = cx.new(|cx| {
            export_panel::ExportPanel::new(
                state.clone(),
                settings.clone(),
                editor.clone(),
                window,
                cx,
            )
        });
        let focus = timeline::delete::init(&timeline, window, cx);
        ToastCenter::set_language(window, settings.read(cx).language(), cx);
        let subscriptions = vec![
            cx.observe_in(&state, window, |view, _, window, cx| {
                view.report_job_results(window, cx);
                cx.notify();
            }),
            cx.observe_in(&settings, window, |_, settings, window, cx| {
                ToastCenter::set_language(window, settings.read(cx).language(), cx);
                cx.notify();
            }),
        ];
        state.update(cx, |state, cx| state.observe_jobs(cx));
        // Jobs from earlier runs are already in the state; only new results get a toast.
        let (old_failed, old_finished) = job_results(&state, cx);
        Self {
            state,
            settings,
            preview,
            timeline,
            editor,
            export,
            queue_collapsed_override: None,
            focus,
            old_failed,
            old_finished,
            reported_failed: 0,
            reported_finished: 0,
            cancel: CancellationToken::new(),
            _subscriptions: subscriptions,
        }
    }
    fn language(&self, cx: &gpui_kit::App) -> Language {
        self.settings.read(cx).language()
    }

    pub fn export_folder_start_dir(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        self.export.read(cx).folder_start_dir(cx)
    }

    /// Starts analysis on Tokio and returns after the source or error modal has reached the UI.
    pub fn add_source_path(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<MediaInfo, String>> {
        let language = self.language(cx);
        if let Err(error) = check_extension(&path) {
            let reason = source_error_text(&error);
            self.show_source_error(&path, reason, window, cx);
            return Task::ready(Err(tr(language, reason).to_owned()));
        }
        let state = self.state.read(cx);
        let tools = state.tools();
        let cancel = self.cancel.child_token();
        let source = path.clone();
        let analysis = state.runtime().spawn(async move {
            let probe_failed = |message: String| (message, Text::SourceErrorProbeFailed);
            // The file itself is checked first, so a missing or unreadable file is named as such
            // and not blamed on FFprobe.
            check_source(&source).map_err(|error| {
                let reason = source_error_text(&error);
                (tr(language, reason).to_owned(), reason)
            })?;
            let tools = tools.ok_or_else(|| probe_failed("FFprobe is unavailable".to_owned()))?;
            let info =
                analyze_source(&source, &tools, cancel)
                    .await
                    .map_err(|error| match error {
                        AnalyzeError::Source(error) => {
                            let reason = source_error_text(&error);
                            (tr(language, reason).to_owned(), reason)
                        }
                        other => probe_failed(other.to_string()),
                    })?;
            check_media(&info).map_err(|error| {
                let reason = source_error_text(&error);
                (tr(language, reason).to_owned(), reason)
            })?;
            Ok(info)
        });
        cx.spawn_in(window, async move |view, cx| {
            let result = analysis
                .await
                .map_err(|error| (error.to_string(), Text::SourceErrorProbeFailed))
                .and_then(|result| result);
            let _ = view.update_in(cx, |view, window, cx| match &result {
                Ok(info) => {
                    view.state.update(cx, |state, cx| {
                        state.add_source(path.clone(), info.clone(), cx)
                    });
                    view.preview
                        .update(cx, |preview, cx| preview.load(path, window, cx));
                }
                Err((_, reason)) => view.show_source_error(&path, *reason, window, cx),
            });
            result.map_err(|(message, _)| message)
        })
    }
    fn select_source(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.state
            .update(cx, |state, cx| state.select(path.clone(), cx));
        self.preview
            .update(cx, |preview, cx| preview.load(path, window, cx));
    }
    /// Tells the user which file could not be opened and why, as an error toast.
    fn show_source_error(
        &self,
        path: &Path,
        reason: Text,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language(cx);
        let name = file_name(path);
        notify_titled(
            window,
            cx,
            ToastLevel::Error,
            tr_fmt(language, Text::ToastSourceFailedTitle, &[&name]),
            tr(language, reason),
        );
    }
    /// Reports the jobs that failed or finished in this session, as one toast per kind; a burst
    /// replaces the same toast and counts up. Jobs from earlier runs are never counted.
    fn report_job_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (failed, finished) = job_results(&self.state, cx);
        let language = self.language(cx);
        let session_failed: Vec<JobId> = failed.difference(&self.old_failed).copied().collect();
        if session_failed.len() > self.reported_failed {
            let (title, body) = if let [only] = session_failed.as_slice() {
                let state = self.state.read(cx);
                let row = state.jobs().iter().find(|row| row.id() == *only);
                (
                    row.and_then(|row| row.video_name())
                        .map(|name| tr_fmt(language, Text::ToastNamedJobFailedTitle, &[name]))
                        .unwrap_or_else(|| tr(language, Text::ToastJobFailedTitle).to_owned()),
                    tr(
                        language,
                        failure_text(row.and_then(|row| row.failure_kind())),
                    ),
                )
            } else {
                (
                    tr_fmt(
                        language,
                        Text::ToastJobsFailedTitle,
                        &[&session_failed.len().to_string()],
                    ),
                    tr(language, Text::ToastSeeQueue),
                )
            };
            notify_grouped::<FailedExports>(window, cx, ToastLevel::Error, title, body);
        }
        self.reported_failed = session_failed.len();
        let session_finished = finished.difference(&self.old_finished).count();
        if session_finished > self.reported_finished {
            let title = if session_finished == 1 {
                tr(language, Text::ToastExportDoneTitle).to_owned()
            } else {
                tr_fmt(
                    language,
                    Text::ToastExportsDoneTitle,
                    &[&session_finished.to_string()],
                )
            };
            notify_grouped::<FinishedExports>(
                window,
                cx,
                ToastLevel::Success,
                title,
                tr(language, Text::ToastExportDoneBody),
            );
        }
        self.reported_finished = session_finished;
    }
    fn open_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        open_dynamic_modal(window, cx, self.settings.clone(), move |cx| {
            let language = settings.read(cx).language();
            (
                tr(language, Text::SettingsTitle).into(),
                vec![ModalAction::new(
                    "settings-close",
                    tr(language, Text::Close),
                    |_, _| true,
                )],
            )
        });
    }
    fn prompt_for_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self
            .state
            .read(cx)
            .selected()
            .and_then(|source| source.path().parent())
            .map(Path::to_path_buf);
        cx.spawn_in(window, async move |view, cx| {
            if let Some(paths) = pick_video_files(start_dir.as_deref()).await {
                if let Some(path) = paths.into_iter().next() {
                    let task = view.update_in(cx, |view, window, cx| {
                        view.add_source_path(path, window, cx)
                    });
                    if let Ok(task) = task {
                        let _ = task.await;
                    }
                }
            }
        })
        .detach();
    }
}
impl Drop for WorkspaceView {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let compact_height = window.viewport_size().height <= px(640.);
        let queue_collapsed = self.queue_collapsed_override.unwrap_or(compact_height);
        timeline::delete::wire(div(), &self.focus, cx)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(toolbar::render(self, cx))
            .child(
                div().flex_1().min_h_0().min_w_0().child(
                    v_resizable("workspace-vertical")
                        .child(
                            resizable_panel().size_range(rem * 16. ..rem * 1000.).child(
                                h_resizable("workspace-horizontal")
                                    .child(
                                        resizable_panel()
                                            .size(rem * 14.)
                                            .size_range(rem * 10. ..rem * 28.)
                                            .child(source_list::render(self, cx)),
                                    )
                                    .child(
                                        resizable_panel()
                                            .size_range(rem * 16. ..rem * 1000.)
                                            .child(self.preview.clone()),
                                    )
                                    .child(
                                        resizable_panel()
                                            .size(rem * 19.)
                                            .size_range(rem * 14. ..rem * 28.)
                                            .child(details::render(self, window, cx)),
                                    ),
                            ),
                        )
                        .child(timeline::panel(self.timeline.clone(), compact_height))
                        .when(!queue_collapsed, |this| {
                            this.child(
                                resizable_panel()
                                    .size(rem * 10.)
                                    .size_range(rem * 6. ..rem * 24.)
                                    .child(job_queue_panel::render(self, queue_collapsed, cx)),
                            )
                        }),
                ),
            )
            .when(queue_collapsed, |this| {
                this.child(
                    div()
                        .h_12()
                        .child(job_queue_panel::render(self, queue_collapsed, cx)),
                )
            })
            .child(ToastCenter::for_window(window, cx))
            // Last, so that nothing in the workspace covers it.
            .children(window_marker(cx, Marker::Main))
    }
}

/// The file name of `path`, or the whole path when it has none.
pub(crate) fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The ids of the jobs of the state that have failed and of those that have finished.
fn job_results(state: &Entity<AppState>, cx: &gpui_kit::App) -> (HashSet<JobId>, HashSet<JobId>) {
    let jobs = state.read(cx).jobs();
    let ids = |w| {
        jobs.iter()
            .filter(|j| j.state() == Some(w))
            .map(|j| j.id())
            .collect()
    };
    (ids(JobState::Failed), ids(JobState::Succeeded))
}
