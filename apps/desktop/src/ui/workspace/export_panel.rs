//! Cut mode, export mode, output location and the Export command.
#[path = "export_panel_actions.rs"]
mod actions;
#[path = "export_panel_folder.rs"]
mod folder;
#[path = "details/export_panel_keyframes.rs"]
mod keyframes;
#[path = "export_panel_view.rs"]
mod view;
use super::segments::SegmentEditor;
use crate::{
    commands::{
        batch::{
            first_invalid, outcome_message, process_all, BatchError, BatchOutcome, InvalidField,
        },
        export::{default_stem, error_key, ExportCommandError, ExportOptions},
    },
    state::AppState,
    ui::{
        missing_tools::ensure_tools,
        settings::{label, SettingsView},
        toast::{notify_titled, ToastLevel},
        workspace::file_name,
    },
};
pub(crate) use actions::ask_export_again;
pub use actions::RevealFolder;
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        radio::Radio,
        select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
        ActiveTheme, Disableable, IndexPath, Sizable, StyledExt,
    },
    div,
    prelude::*,
    px, AppContext, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Subscription,
    Task, Window,
};
use keyframes::ProbeGuard;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use vaio_core::{
    domain::{
        export::{format_for_cut, sync_format, CutMode, ExportMode, OutputFormat},
        job::JobId,
    },
    draft::list::Edge,
    i18n::{tr, tr_fmt, Language, Text},
};
use vaio_media::verification::{SourceKeys, VerifyFailure};
use view::{format_options, FormatOption};

enum Status {
    Idle,
    Submitting,
    Queued(JobId),
    Batch(BatchOutcome),
}

pub(super) struct ExportPanel {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    editor: Entity<SegmentEditor>,
    folder: Entity<InputState>,
    stem: Entity<InputState>,
    format_select: Entity<SelectState<SearchableVec<FormatOption>>>,
    format_language: Language,
    cut: CutMode,
    mode: ExportMode,
    format: OutputFormat,
    source: Option<PathBuf>,
    status: Status,
    /// What is wrong with the folder text, shown under the field.
    folder_note: Option<Text>,
    /// The folder last found usable; if it vanishes it is created again, with a toast.
    verified_folder: Option<PathBuf>,
    /// Counts checks, so the answer to an older check is dropped.
    check_generation: u64,
    default_folder_task: Option<Task<()>>,
    pub(super) keys: HashMap<PathBuf, Result<SourceKeys, VerifyFailure>>,
    source_revisions: HashMap<PathBuf, u64>,
    /// One per radio (fast, precise, separate, merged), to scroll the focused one into view.
    radio_focus: [FocusHandle; 4],
    probe_generation: u64,
    probe_task: Option<(PathBuf, ProbeGuard, Task<()>)>,
    last_ffprobe: Option<PathBuf>,
    _subscriptions: Vec<Subscription>,
}
impl ExportPanel {
    pub(super) fn new(
        state: Entity<AppState>,
        settings: Entity<SettingsView>,
        editor: Entity<SegmentEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let folder = cx.new(|cx| InputState::new(window, cx));
        let stem = cx.new(|cx| InputState::new(window, cx));
        let format_language = settings.read(cx).language();
        let format_select = cx.new(|cx| {
            SelectState::new(
                format_options(format_language),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let radio_focus: [FocusHandle; 4] = std::array::from_fn(|_| cx.focus_handle());
        let mut subscriptions = vec![
            cx.subscribe_in(
                &format_select,
                window,
                |this, _, event: &SelectEvent<SearchableVec<FormatOption>>, window, cx| {
                    if let SelectEvent::Confirm(Some(format)) = event {
                        this.apply_format(*format, window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &folder,
                window,
                |this, folder, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        if !folder.read(cx).value().is_empty() {
                            this.default_folder_task = None;
                        }
                        this.save_options(cx);
                        this.check_folder(true, window, cx);
                    }
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.check_folder(false, window, cx);
                }
            }),
            cx.subscribe(&stem, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.save_options(cx);
                }
            }),
            cx.observe_in(&state, window, |this, _, window, cx| {
                this.follow_source(window, cx)
            }),
            cx.observe(&editor, |_, _, cx| cx.notify()),
            cx.observe_in(&settings, window, |this, _, window, cx| {
                this.sync_format_labels(window, cx);
                this.ensure_keyframe_probe(window, cx);
                cx.notify();
            }),
        ];
        for focus in &radio_focus {
            subscriptions.push(cx.on_focus_in(focus, window, |this, _, cx| {
                this.editor.read(cx).reveal_scroll().request_focus_reveal();
                cx.notify();
            }));
        }
        let last_ffprobe = state.read(cx).tools().map(|t| t.ffprobe.clone());
        let mut panel = Self {
            state,
            settings,
            editor,
            folder,
            stem,
            format_select,
            format_language,
            cut: CutMode::Fast,
            mode: ExportMode::Separate,
            format: OutputFormat::Source,
            source: None,
            status: Status::Idle,
            folder_note: None,
            verified_folder: None,
            check_generation: 0,
            default_folder_task: None,
            keys: HashMap::new(),
            source_revisions: HashMap::new(),
            radio_focus,
            probe_generation: 0,
            probe_task: None,
            last_ffprobe,
            _subscriptions: subscriptions,
        };
        panel.follow_source(window, cx);
        panel
    }

    /// A newly selected source gets its own default folder and name.
    fn follow_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_reimported_sources(cx);
        let selected = self.state.read(cx).selected().map(|s| s.path().to_owned());
        if selected == self.source {
            self.ensure_keyframe_probe(window, cx);
            cx.notify();
            return;
        }
        self.source = selected.clone();
        self.status = Status::Idle;
        self.default_folder_task = None;
        self.clear_probe_task();
        self.check_generation += 1;
        self.folder_note = None;
        // The source's own draft wins; otherwise it starts from the defaults.
        let draft = selected
            .as_deref()
            .and_then(|path| self.state.read(cx).draft(path).cloned())
            .unwrap_or_default();
        self.cut = draft.cut;
        self.mode = draft.mode;
        self.format = draft.format;
        let format = self.format;
        self.format_select.update(cx, |select, cx| {
            select.set_selected_value(&format, window, cx)
        });
        let default_source = selected.filter(|_| draft.folder.is_empty());
        let stem = match draft.stem.as_str() {
            "" => self.source.as_deref().map(default_stem).unwrap_or_default(),
            text => text.to_owned(),
        };
        self.folder
            .update(cx, |input, cx| input.set_value(draft.folder, window, cx));
        self.stem
            .update(cx, |input, cx| input.set_value(stem, window, cx));
        if let Some(source) = default_source {
            self.load_default_folder(source, window, cx);
        }
        self.ensure_keyframe_probe(window, cx);
        cx.notify();
    }

    /// Keeps the chosen options as the draft of the selected source, for Process All.
    fn save_options(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.source.clone() else {
            return;
        };
        let (cut, mode, format) = (self.cut, self.mode, self.format);
        let folder = self.folder.read(cx).value().trim().to_owned();
        let stem = self.stem.read(cx).value().trim().to_owned();
        self.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                draft.cut = cut;
                draft.mode = mode;
                draft.format = format;
                draft.folder = folder;
                draft.stem = stem;
            })
        });
    }

    /// Queues one job per source that has segments, all or none. A time field in error in any
    /// source stops the whole batch and is shown to the user.
    fn process_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !ensure_tools(&self.state, &self.settings, window, cx) {
            return;
        }
        let state = self.state.read(cx);
        let Some(scheduler) = state.scheduler().cloned() else {
            self.report_failure(None, &ExportCommandError::SchedulerUnavailable, window, cx);
            return;
        };
        let inputs = state.batch_inputs();
        if let Some(field) = first_invalid(&inputs) {
            self.show_invalid(&field, window, cx);
            return;
        }
        let runtime = state.runtime().clone();
        let store = state.job_store().cloned();
        self.status = Status::Submitting;
        cx.notify();
        let job =
            runtime.spawn_blocking(move || process_all(&scheduler, store.as_deref(), &inputs));
        cx.spawn_in(window, async move |this, cx| {
            let result = job
                .await
                .map_err(|error| BatchError {
                    source: None,
                    error: ExportCommandError::Submit(error.to_string()),
                })
                .and_then(|result| result);
            let _ = this.update_in(cx, |this, window, cx| {
                this.status = match result {
                    Ok(outcome) => Status::Batch(outcome),
                    Err(error) => {
                        this.report_failure(error.source.as_deref(), &error.error, window, cx);
                        Status::Idle
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the user to the field that stopped Process All and says what to fix.
    fn show_invalid(&mut self, field: &InvalidField, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.reveal(field, window, cx));
        let language: Language = self.settings.read(cx).language();
        let number = self
            .state
            .read(cx)
            .selected_times()
            .and_then(|times| {
                let rows = times.list().segments();
                rows.iter().find(|segment| segment.id() == field.segment)
            })
            .map(|segment| segment.number().to_string())
            .unwrap_or_default();
        let edge = match field.edge {
            Edge::Start => Text::SegmentStart,
            Edge::End => Text::SegmentEnd,
        };
        let segment = tr_fmt(language, Text::SegmentName, &[&number]);
        notify_titled(
            window,
            cx,
            ToastLevel::Error,
            tr_fmt(
                language,
                Text::ToastExportFailedTitle,
                &[&file_name(&field.source)],
            ),
            tr_fmt(
                language,
                Text::ProcessAllInvalidField,
                &[&segment, tr(language, edge)],
            ),
        );
        self.status = Status::Idle;
        cx.notify();
    }

    /// Tells the user what failed as an error toast; the panel shows no inline error.
    fn report_failure(
        &mut self,
        source: Option<&Path>,
        error: &ExportCommandError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language: Language = self.settings.read(cx).language();
        let title = match source {
            Some(path) => tr_fmt(language, Text::ToastExportFailedTitle, &[&file_name(path)]),
            None => tr(language, Text::ToastBatchFailedTitle).to_owned(),
        };
        notify_titled(
            window,
            cx,
            ToastLevel::Error,
            title,
            tr(language, error_key(error)),
        );
        self.status = Status::Idle;
        cx.notify();
    }
}

/// A text element with a runtime id that tests and assistive tools can find.
pub(super) fn text_node(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> impl IntoElement + gpui_kit::Styled {
    let text = text.into();
    div()
        .id(id.into())
        .test_support()
        .aria_label(text.clone())
        .child(text)
}

#[cfg(test)]
#[path = "export_panel_reencode_tests.rs"]
mod reencode_tests;
