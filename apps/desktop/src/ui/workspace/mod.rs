//! The local-media workspace shell.
use crate::splash::{window_marker, Marker};
use crate::state::{plan_failure_notice, AppState, FailureNotice};
use crate::ui::settings::SettingsView;
use crate::ui::{
    modal::{open_dynamic_modal, ModalAction},
    toast::{
        notify_grouped, notify_titled, FailedExports, FinishedExports, ToastCenter, ToastLevel,
    },
};
use gpui_kit::{
    component::{
        resizable::{h_resizable, resizable_panel, v_resizable},
        ActiveTheme,
    },
    div,
    prelude::*,
    AppContext, Bounds, Context, Entity, FocusHandle, IntoElement, Pixels, Render, ScrollHandle,
    Subscription, Task, Window,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        job::JobId,
        media::MediaInfo,
        source_check::{check_extension, check_media, source_error_text},
    },
    i18n::{tr, tr_fmt, Language, Text},
};
use vaio_media::analysis::{analyze_source, check_source, AnalyzeError};
use vaio_platform::file_dialog::pick_video_files;

pub mod details;
mod export_panel;
pub use crate::state::{failure_action, newly_failed_sources, FailureAction, PickReexportFolder};
pub(crate) use export_panel::ask_export_again;
pub use export_panel::RevealFolder;
pub use job_queue_panel::row_percent;
mod job_queue_panel;
pub mod layout;
mod preview;
mod segments;
mod sources;
pub(crate) use sources::file_name;
mod timeline;
mod toolbar;

pub struct WorkspaceView {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    preview: Entity<preview::PreviewView>,
    timeline: Entity<timeline::TimelineView>,
    editor: Entity<segments::SegmentEditor>,
    export: Entity<export_panel::ExportPanel>,
    thumbnails: Entity<crate::thumbnails::Thumbnails>,
    queue_collapsed_override: Option<bool>,
    queue_scroll: ScrollHandle,
    reveal_job: Option<(JobId, Option<Bounds<Pixels>>)>,
    focus: FocusHandle,
    /// Jobs that have already been toasted as failed, and jobs that had finished at startup.
    seen_failed: HashSet<JobId>,
    seen_failed_seq: HashMap<JobId, u64>,
    old_finished: HashSet<JobId>,
    /// How many successes of this session already had a toast.
    reported_finished: usize,
    cancel: CancellationToken,
    /// The analysis tokens of each path; removing the source cancels them.
    probes: HashMap<PathBuf, Vec<CancellationToken>>,
    source_focus: HashMap<PathBuf, sources::SourceFocus>,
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
        let timeline =
            cx.new(|cx| timeline::TimelineView::new(s.clone(), set.clone(), p.clone(), window, cx));
        let editor =
            cx.new(|cx| segments::SegmentEditor::new(s.clone(), set.clone(), p, window, cx));
        let export =
            cx.new(|cx| export_panel::ExportPanel::new(s, set, editor.clone(), window, cx));
        let focus = timeline::delete::init(&timeline, window, cx);
        settings.update(cx, |settings, _| {
            settings.diagnostics_state = Some(state.downgrade());
        });
        ToastCenter::set_language(window, settings.read(cx).language(), cx);
        let (thumbnails, observe_thumbs) = sources::thumbnails(&state, &settings, window, cx);
        let subscriptions = vec![
            observe_thumbs,
            cx.observe_in(&state, window, |view, _, window, cx| {
                view.report_job_results(window, cx);
                cx.notify();
            }),
            cx.observe_in(&settings, window, |_, settings, window, cx| {
                ToastCenter::set_language(window, settings.read(cx).language(), cx);
                cx.notify();
            }),
            cx.subscribe(&editor, |_, _, _: &segments::DetailsTabChanged, cx| {
                cx.notify()
            }),
            details::restore_focus_on_loss(window, cx),
        ];
        state.update(cx, |state, cx| state.observe_jobs(cx));
        // Jobs from earlier runs are already in the state; only new results get a toast.
        let (seen_failed, old_finished) = job_queue_panel::job_results(&state, cx);
        let seen_failed_seq = state.read(cx).failed_seqs(&seen_failed);
        Self {
            state,
            settings,
            preview,
            timeline,
            editor,
            export,
            thumbnails,
            queue_collapsed_override: None,
            queue_scroll: ScrollHandle::new(),
            reveal_job: None,
            focus,
            seen_failed,
            seen_failed_seq,
            old_finished,
            reported_finished: 0,
            cancel: CancellationToken::new(),
            probes: HashMap::new(),
            source_focus: HashMap::new(),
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
        let probe = cancel.clone();
        self.track_probe(&path, probe.clone());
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
            if probe.is_cancelled() {
                // Removed while it was analysed: neither the list nor the preview changes.
                return result.map_err(|(message, _)| message);
            }
            let _ = view.update_in(cx, |view, window, cx| match &result {
                Ok(info) => {
                    view.state.update(cx, |state, cx| {
                        state.add_source(path.clone(), info.clone(), cx)
                    });
                    view.ensure_source_focus(&path, cx);
                    view.preview
                        .update(cx, |preview, cx| preview.load(path, window, cx));
                }
                Err((_, reason)) => view.show_source_error(&path, *reason, window, cx),
            });
            result.map_err(|(message, _)| message)
        })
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
    /// Reports newly failed distinct videos (with action buttons for one) and finished exports.
    fn report_job_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (failed, finished) = job_queue_panel::job_results(&self.state, cx);
        {
            let current_seqs = self.state.read(cx).failed_seqs(&failed);
            self.seen_failed
                .retain(|id| current_seqs.get(id) == self.seen_failed_seq.get(id));
        }
        let language = self.language(cx);
        match plan_failure_notice(self.state.read(cx), &failed, &self.seen_failed, language) {
            FailureNotice::Single {
                id,
                title,
                body,
                action,
            } => job_queue_panel::notify_failure(window, cx, language, id, title, body, action),
            FailureNotice::Multiple { title, body } => {
                notify_grouped::<FailedExports>(window, cx, ToastLevel::Error, title, body);
            }
            FailureNotice::None => {}
        }
        self.seen_failed = failed;
        self.seen_failed_seq = self.state.read(cx).failed_seqs(&self.seen_failed);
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
        let (layout, width_rem, _) = layout::window_metrics(window);
        let (source_rem, details_rem) = layout::column_defaults_rem(width_rem, layout);
        let top_range = layout::top_range(layout, rem);
        let queue_collapsed = self
            .queue_collapsed_override
            .unwrap_or(layout.queue_collapsed);
        timeline::delete::wire(div(), &self.focus, cx)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(toolbar::render(self, layout, window, cx))
            .when(layout.source_strip, |this| {
                this.child(sources::render(self, layout, window, cx))
            })
            .child(
                div().flex_1().min_h_0().min_w_0().overflow_hidden().child(
                    v_resizable("workspace-vertical")
                        .child(
                            resizable_panel().size_range(top_range).child(
                                h_resizable("workspace-horizontal")
                                    .when(!layout.source_strip, |this| {
                                        this.child(
                                            resizable_panel()
                                                .size(rem * source_rem)
                                                .size_range(rem * 10. ..rem * 28.)
                                                .child(sources::render(self, layout, window, cx)),
                                        )
                                    })
                                    .child(
                                        resizable_panel()
                                            .size_range(rem * 16. ..rem * 1000.)
                                            .child(self.preview.clone()),
                                    )
                                    .child(
                                        resizable_panel()
                                            .size(rem * details_rem)
                                            .size_range(rem * 14. ..rem * 28.)
                                            .child(details::render(self, layout, window, cx)),
                                    ),
                            ),
                        )
                        .child(timeline::panel(
                            self.timeline.clone(),
                            layout.queue_collapsed,
                        ))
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
                this.child(div().h(gpui_kit::px(48.)).child(job_queue_panel::render(
                    self,
                    queue_collapsed,
                    cx,
                )))
            })
            .child(ToastCenter::for_window(window, cx))
            // Last, so that nothing in the workspace covers it.
            .children(window_marker(cx, Marker::Main))
    }
}
