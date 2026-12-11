use super::*;
use crate::ui::icons::AppIcon;
use gpui_kit::RenderOnce;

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
        let can_export = panel.editor.read(cx).segments(cx).is_some()
            && !submitting
            && panel.default_folder_task.is_none();
        let can_process_all = !submitting && {
            let state = panel.state.read(cx);
            state.scheduler().is_some() && state.batch_ready()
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
                            .flex_none()
                            .icon(AppIcon::Export.icon())
                            .label(tr(language, Text::ExportButton))
                            .disabled(!can_export)
                            .on_click(move |_, window, cx| {
                                export_for_cut.update(cx, |this, cx| this.export(window, cx));
                            }),
                    )
                    .child(
                        Button::new("process-all-button")
                            .small()
                            .flex_1()
                            .min_w_0()
                            .icon(AppIcon::Stack.icon())
                            .label(tr(language, Text::ProcessAllButton))
                            .disabled(!can_process_all)
                            .on_click(move |_, window, cx| {
                                export_for_batch
                                    .update(cx, |this, cx| this.process_all(window, cx));
                            }),
                    ),
            )
            .when_some(status_el, |this, el| this.child(el))
    }
}

impl ExportPanel {
    /// Returns the pinned export action bar (`export-button`, `process-all-button`, and status).
    pub(in crate::ui::workspace) fn actions(export: Entity<Self>) -> impl IntoElement {
        ExportActions { export }
    }
}
