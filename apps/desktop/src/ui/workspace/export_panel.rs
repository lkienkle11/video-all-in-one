//! Cut mode, export mode, output location and the Export command.
#[path = "export_panel_view.rs"]
mod view;
use super::segment_editor::{text_node, SegmentEditor};
use crate::{
    commands::{
        batch::{outcome_message, process_all, BatchError, BatchOutcome},
        export::{
            default_output_dir_or_videos, default_stem, error_key, recheck_output_folder,
            submit_export, user_videos_dir, ExportCommandError, ExportOptions,
        },
    },
    state::AppState,
    ui::{
        missing_tools::ensure_tools,
        settings::{label, SettingsView},
        toast::{notify_titled, ToastLevel},
        workspace::file_name,
    },
};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        radio::Radio,
        ActiveTheme, Disableable, IconName, StyledExt,
    },
    div,
    prelude::*,
    AppContext, Context, Entity, IntoElement, Render, Subscription, Window,
};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode},
        job::JobId,
    },
    i18n::{tr, tr_fmt, Language, Text},
};
use vaio_media::folder_check::FolderCheck;
use vaio_platform::file_dialog::pick_folder;

/// How long the folder text must stay unchanged before the folder is checked.
const CHECK_PAUSE: Duration = Duration::from_millis(300);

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
    cut: CutMode,
    mode: ExportMode,
    source: Option<PathBuf>,
    status: Status,
    /// What is wrong with the folder text, shown under the field.
    folder_note: Option<Text>,
    /// The folder last found usable; if it vanishes it is created again, with a toast.
    verified_folder: Option<PathBuf>,
    /// Counts checks, so the answer to an older check is dropped.
    check_generation: u64,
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
        let subscriptions = vec![
            cx.subscribe_in(
                &folder,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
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
            cx.observe(&settings, |_, _, cx| cx.notify()),
        ];
        let mut panel = Self {
            state,
            settings,
            editor,
            folder,
            stem,
            cut: CutMode::Fast,
            mode: ExportMode::Separate,
            source: None,
            status: Status::Idle,
            folder_note: None,
            verified_folder: None,
            check_generation: 0,
            _subscriptions: subscriptions,
        };
        panel.follow_source(window, cx);
        panel
    }

    /// A newly selected source gets its own default folder and name.
    fn follow_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.state.read(cx).selected().map(|s| s.path().to_owned());
        if selected == self.source {
            cx.notify();
            return;
        }
        self.source = selected.clone();
        self.status = Status::Idle;
        // The source's own draft wins; otherwise it starts from the defaults.
        let draft = selected
            .as_deref()
            .and_then(|path| self.state.read(cx).draft(path).cloned())
            .unwrap_or_default();
        self.cut = draft.cut;
        self.mode = draft.mode;
        // A stat per candidate name; the planner re-checks before anything is written.
        let folder = match draft.folder.as_str() {
            "" => selected
                .as_deref()
                .and_then(|path| {
                    default_output_dir_or_videos(
                        path,
                        &|candidate| candidate.exists(),
                        user_videos_dir().as_deref(),
                    )
                })
                .map(|dir| dir.to_string_lossy().into_owned())
                .unwrap_or_default(),
            text => text.to_owned(),
        };
        let stem = match draft.stem.as_str() {
            "" => selected.as_deref().map(default_stem).unwrap_or_default(),
            text => text.to_owned(),
        };
        self.folder
            .update(cx, |input, cx| input.set_value(folder, window, cx));
        self.stem
            .update(cx, |input, cx| input.set_value(stem, window, cx));
        cx.notify();
    }

    /// Checks the folder text, after a short pause when `pause` is set (the user is typing).
    /// The answer shows under the field; a folder that vanished and was created again says so.
    fn check_folder(&mut self, pause: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.check_generation += 1;
        let generation = self.check_generation;
        let text = self.folder.read(cx).value().trim().to_owned();
        if text.is_empty() {
            self.folder_note = None;
            cx.notify();
            return;
        }
        let runtime = self.state.read(cx).runtime().clone();
        let path = PathBuf::from(&text);
        let verified = self.verified_folder.clone();
        let (check_path, known) = (path.clone(), verified.clone());
        let task = runtime.spawn(async move {
            if pause {
                tokio::time::sleep(CHECK_PAUSE).await;
            }
            tokio::task::spawn_blocking(move || {
                recheck_output_folder(&check_path, known.as_deref())
            })
            .await
            .ok()
            .flatten()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update_in(cx, |this, window, cx| {
                if generation == this.check_generation {
                    this.apply_check(path, verified, result, window, cx);
                }
            });
        })
        .detach();
    }

    fn apply_check(
        &mut self,
        path: PathBuf,
        verified: Option<PathBuf>,
        result: Option<FolderCheck>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(result) = result else {
            self.folder_note = None;
            cx.notify();
            return;
        };
        self.folder_note = match &result {
            FolderCheck::Ready | FolderCheck::Created => None,
            FolderCheck::NotAbsolute => Some(Text::ExportErrorFolder),
            FolderCheck::IsAFile => Some(Text::ExportErrorFolderIsFile),
            FolderCheck::NotWritable => Some(Text::ExportErrorFolderNotWritable),
            FolderCheck::CannotCreate(_) => Some(Text::ExportErrorFolderCreate),
        };
        let usable = matches!(result, FolderCheck::Ready | FolderCheck::Created);
        self.verified_folder = usable.then(|| path.clone());
        if result == FolderCheck::Created && verified.as_deref() == Some(path.as_path()) {
            let language = self.settings.read(cx).language();
            notify_titled(
                window,
                cx,
                ToastLevel::Info,
                tr(language, Text::ToastFolderRecreatedTitle),
                tr_fmt(
                    language,
                    Text::ToastFolderRecreatedBody,
                    &[&path.to_string_lossy()],
                ),
            );
        }
        cx.notify();
    }

    /// Returns the trimmed folder input text as the file dialog's starting directory.
    pub(super) fn folder_start_dir(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        let text = self.folder.read(cx).value();
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    }

    fn pick_output_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self.folder_start_dir(cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = pick_folder(start_dir.as_deref()).await {
                let value = folder.to_string_lossy().into_owned();
                let _ = this.update_in(cx, |this, window, cx| {
                    this.folder
                        .update(cx, |input, cx| input.set_value(value, window, cx));
                    this.save_options(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Keeps the chosen options as the draft of the selected source, for Process All.
    fn save_options(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.source.clone() else {
            return;
        };
        let (cut, mode) = (self.cut, self.mode);
        let folder = self.folder.read(cx).value().trim().to_owned();
        let stem = self.stem.read(cx).value().trim().to_owned();
        self.state.update(cx, |state, _| {
            state.edit_draft(&path, |draft| {
                draft.cut = cut;
                draft.mode = mode;
                draft.folder = folder;
                draft.stem = stem;
            })
        });
    }

    /// Queues one job per source that has at least one valid segment row, all or none.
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
        let runtime = state.runtime().clone();
        self.status = Status::Submitting;
        cx.notify();
        let job = runtime.spawn_blocking(move || process_all(&scheduler, &inputs));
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

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !ensure_tools(&self.state, &self.settings, window, cx) {
            return;
        }
        let Some(rows) = self.editor.read(cx).segments(cx) else {
            return;
        };
        let state = self.state.read(cx);
        let Some(source) = state.selected() else {
            self.report_failure(None, &ExportCommandError::NoSource, window, cx);
            return;
        };
        let Some(scheduler) = state.scheduler().cloned() else {
            self.report_failure(None, &ExportCommandError::SchedulerUnavailable, window, cx);
            return;
        };
        let (path, info) = (source.path().to_owned(), source.info().clone());
        let path_for_toast = path.clone();
        let runtime = state.runtime().clone();
        let options = ExportOptions::new(
            self.cut,
            self.mode,
            PathBuf::from(self.folder.read(cx).value().trim()),
            self.stem.read(cx).value().trim().to_owned(),
        );
        let out_dir = options.out_dir().to_owned();
        self.status = Status::Submitting;
        cx.notify();
        let job = runtime
            .spawn_blocking(move || submit_export(&scheduler, &path, &info, &rows, &options));
        let name = file_name(&path_for_toast);
        cx.spawn_in(window, async move |this, cx| {
            let result = job
                .await
                .map_err(|error| ExportCommandError::Submit(error.to_string()))
                .and_then(|result| result);
            let _ = this.update_in(cx, |this, window, cx| {
                this.status = match result {
                    Ok(id) => {
                        this.verified_folder = Some(out_dir);
                        this.folder_note = None;
                        Status::Queued(id)
                    }
                    Err(error) => {
                        this.report_failure(Some(Path::new(&name)), &error, window, cx);
                        Status::Idle
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }
}
