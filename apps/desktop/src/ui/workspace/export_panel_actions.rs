use super::*;
use crate::{
    commands::export::{repeat_action, request_payload, submit_export, RepeatAction, Submitted},
    ui::{
        icons::AppIcon,
        modal::{open_modal, ModalAction},
    },
};
use gpui_kit::RenderOnce;
use std::rc::Rc;
use vaio_core::domain::segment::normalize;

/// Replaces the system's "show this folder"; the application sets none, tests record the call.
#[derive(Clone)]
pub struct RevealFolder(pub Rc<RevealFn>);
pub type RevealFn = dyn Fn(&Path, &mut gpui_kit::App);
impl gpui_kit::Global for RevealFolder {}

fn reveal(folder: &Path, cx: &mut gpui_kit::App) {
    match cx.try_global::<RevealFolder>().cloned() {
        Some(replacement) => (replacement.0)(folder, cx),
        None => cx.reveal_path(folder),
    }
}

#[derive(IntoElement)]
struct ExportActions {
    export: Entity<ExportPanel>,
}

impl RenderOnce for ExportActions {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let export_to_observe = self.export.clone();
        window.use_keyed_state("export-actions-observer", cx, |_, cx| {
            cx.observe(&export_to_observe, |_, _, cx| cx.notify())
        });
        let panel = self.export.read(cx);
        let language = panel.settings.read(cx).language();
        let submitting = matches!(panel.status, Status::Submitting);
        let busy = submitting || panel.already_running(cx);
        let can_export = panel.editor.read(cx).segments(cx).is_some()
            && !busy
            && panel.default_folder_task.is_none();
        let videos = panel.state.read(cx).videos_with_cuts();
        let export_label = tr(
            language,
            match (busy, videos) {
                (true, _) => Text::ExportBusy,
                (false, 0 | 1) => Text::ExportButton,
                (false, _) => Text::ExportThisVideo,
            },
        );
        let can_process_all = !submitting && {
            let state = panel.state.read(cx);
            state.scheduler().is_some()
        };
        let status_el = match &panel.status {
            Status::Idle => None,
            Status::Submitting => Some(
                text_node("export-status", tr(language, Text::ExportSubmitting)).into_any_element(),
            ),
            Status::Queued(id) => Some(
                text_node(
                    "export-status",
                    tr_fmt(language, Text::ExportQueued, &[&id.0.to_string()]),
                )
                .into_any_element(),
            ),
            Status::Batch(outcome) => Some(
                text_node("batch-status", outcome_message(language, outcome)).into_any_element(),
            ),
        };
        let export_for_cut = self.export.clone();
        let export_for_batch = self.export;
        div()
            .id("export-actions")
            .test_support()
            .v_flex()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(
                        Button::new("export-button")
                            .primary()
                            .small()
                            .flex_1()
                            .min_w_0()
                            .h(px(42.))
                            .text_size(px(15.))
                            .icon(AppIcon::Export.icon())
                            .label(export_label)
                            .disabled(!can_export)
                            .on_click(move |_, window, cx| {
                                export_for_cut
                                    .update(cx, |this, cx| this.export(false, window, cx));
                            }),
                    )
                    .when(videos > 1, |this| {
                        this.child(
                            Button::new("process-all-button")
                                .small()
                                .flex_1()
                                .min_w_0()
                                .icon(AppIcon::Stack.icon())
                                .label(tr_fmt(
                                    language,
                                    Text::ProcessAllButton,
                                    &[&videos.to_string()],
                                ))
                                .disabled(!can_process_all)
                                .on_click(move |_, window, cx| {
                                    export_for_batch
                                        .update(cx, |this, cx| this.process_all(window, cx));
                                }),
                        )
                    }),
            )
            .when_some(status_el, |this, el| this.child(el))
    }
}

impl ExportPanel {
    fn options(&self, cx: &gpui_kit::App) -> ExportOptions {
        ExportOptions::new(
            self.cut,
            self.mode,
            self.format,
            PathBuf::from(self.folder.read(cx).value().trim()),
            self.stem.read(cx).value().trim().to_owned(),
        )
    }

    /// Whether the export the panel describes is already queued or running.
    fn already_running(&self, cx: &gpui_kit::App) -> bool {
        let state = self.state.read(cx);
        let (Some(source), Some(rows)) = (state.selected(), self.editor.read(cx).segments(cx))
        else {
            return false;
        };
        let Ok(segments) = normalize(&rows, source.info().duration) else {
            return false;
        };
        let request = request_payload(source.path(), &segments, &self.options(cx));
        repeat_action(&request, &state.export_jobs()) == RepeatAction::Busy
    }

    fn export(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        let store = state.job_store().cloned();
        let runtime = state.runtime().clone();
        let options = self.options(cx);
        let out_dir = options.out_dir().to_owned();
        let requested = path.clone();
        self.status = Status::Submitting;
        cx.notify();
        let job = runtime.spawn_blocking(move || {
            submit_export(
                &scheduler,
                store.as_deref(),
                &path,
                &info,
                &rows,
                &options,
                again,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job
                .await
                .map_err(|error| ExportCommandError::Submit(error.to_string()))
                .and_then(|result| result);
            let _ = this.update_in(cx, |this, window, cx| {
                this.status = match result {
                    Ok(Submitted::Queued(id)) => {
                        this.verified_folder = Some(out_dir);
                        this.folder_note = None;
                        Status::Queued(id)
                    }
                    Ok(Submitted::Busy) => Status::Idle,
                    Ok(Submitted::Exported { folder }) => {
                        // The question is about the video that was on screen at the press;
                        // after a switch the press is still answered, by name.
                        if this.source.as_ref() == Some(&requested) {
                            this.ask_again(folder, window, cx);
                        } else {
                            let language = this.settings.read(cx).language();
                            notify_titled(
                                window,
                                cx,
                                ToastLevel::Info,
                                tr(language, Text::ExportAgainTitle).to_owned(),
                                file_name(&requested),
                            );
                        }
                        Status::Idle
                    }
                    Err(error) => {
                        let name = file_name(&requested);
                        this.report_failure(Some(Path::new(&name)), &error, window, cx);
                        Status::Idle
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_again(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.settings.read(cx).language();
        let panel = cx.entity();
        ask_export_again(
            folder,
            language,
            move |window, cx| {
                panel.update(cx, |this, cx| this.export(true, window, cx));
            },
            window,
            cx,
        );
    }

    /// Returns the pinned export action bar (`export-button`, `process-all-button`, and status).
    pub(in crate::ui::workspace) fn actions(export: Entity<Self>) -> impl IntoElement {
        ExportActions { export }
    }
}

/// Asks whether to open the existing output folder or queue another copy.
pub(crate) fn ask_export_again(
    folder: PathBuf,
    language: Language,
    on_new: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let body = SharedString::from(folder.to_string_lossy().into_owned());
    open_modal(
        window,
        cx,
        tr(language, Text::ExportAgainTitle).into(),
        body,
        vec![
            ModalAction::new(
                "export-again-open",
                tr(language, Text::ExportAgainOpen),
                move |_, cx| {
                    reveal(&folder, cx);
                    true
                },
            ),
            ModalAction::new(
                "export-again-new",
                tr(language, Text::ExportAgainNew),
                move |window, cx| {
                    on_new(window, cx);
                    true
                },
            ),
        ],
    );
}
