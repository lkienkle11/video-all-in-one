use super::*;
use crate::ui::icons::AppIcon;

impl Render for ExportPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.settings.read(cx).language();
        let choose_folder = tr(language, Text::ExportChooseFolder);
        let compact = window.viewport_size().height <= px(640.);
        let submitting = matches!(self.status, Status::Submitting);
        let can_export = self.editor.read(cx).segments(cx).is_some()
            && !submitting
            && self.default_folder_task.is_none();
        let can_process_all = !submitting && {
            let state = self.state.read(cx);
            state.scheduler().is_some() && state.batch_ready()
        };
        let hint = match self.cut {
            CutMode::Fast => Text::ExportCutFastHint,
            CutMode::Precise => Text::ExportCutPreciseHint,
        };
        let field = |text: Text, input: &Entity<InputState>, id: &'static str| {
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().text_sm().child(tr(language, text)))
                .child(Input::new(input).id(id).small())
        };
        div()
            .id("export-panel")
            .test_support()
            .v_flex()
            .min_w_0()
            .gap_1()
            .when(!compact, |this| this.gap_2())
            .child(label("export-title", tr(language, Text::ExportTitle)).font_semibold())
            .child(
                div()
                    .h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                Radio::new("export-cut-fast")
                                    .label(tr(language, Text::ExportCutFast))
                                    .checked(self.cut == CutMode::Fast)
                                    .on_change(cx.listener(|this, _, _, cx| {
                                        this.cut = CutMode::Fast;
                                        this.save_options(cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Radio::new("export-cut-precise")
                                    .label(tr(language, Text::ExportCutPrecise))
                                    .checked(self.cut == CutMode::Precise)
                                    .on_change(cx.listener(|this, _, _, cx| {
                                        this.cut = CutMode::Precise;
                                        this.save_options(cx);
                                        cx.notify();
                                    })),
                            )
                            .when(!compact, |this| {
                                this.child(
                                    text_node("export-cut-hint", tr(language, hint))
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            }),
                    )
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                Radio::new("export-mode-separate")
                                    .label(tr(language, Text::ExportModeSeparate))
                                    .checked(self.mode == ExportMode::Separate)
                                    .on_change(cx.listener(|this, _, _, cx| {
                                        this.mode = ExportMode::Separate;
                                        this.save_options(cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Radio::new("export-mode-merged")
                                    .label(tr(language, Text::ExportModeMerged))
                                    .checked(self.mode == ExportMode::Merged)
                                    .on_change(cx.listener(|this, _, _, cx| {
                                        this.mode = ExportMode::Merged;
                                        this.save_options(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .child(tr(language, Text::ExportOutputFolder)),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .min_w_0()
                                    .gap_1()
                                    .items_center()
                                    .child(div().flex_1().min_w_0().child(
                                        Input::new(&self.folder).id("export-folder").small(),
                                    ))
                                    .child(
                                        Button::new("export-folder-pick")
                                            .small()
                                            .icon(AppIcon::Folder.icon())
                                            .accessibility_label(choose_folder)
                                            .tooltip(choose_folder)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.pick_output_folder(window, cx);
                                            })),
                                    ),
                            )
                            .when_some(self.folder_note, |this, note| {
                                this.child(
                                    text_node("export-folder-note", tr(language, note))
                                        .text_sm()
                                        .text_color(cx.theme().danger),
                                )
                            }),
                    )
                    .child(field(Text::ExportNameStem, &self.stem, "export-stem")),
            )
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
                            .icon(AppIcon::Export.icon())
                            .label(tr(language, Text::ExportButton))
                            .disabled(!can_export)
                            .on_click(cx.listener(|this, _, window, cx| this.export(window, cx))),
                    )
                    .child(
                        Button::new("process-all-button")
                            .small()
                            .flex_1()
                            .min_w_0()
                            .icon(AppIcon::Stack.icon())
                            .label(tr(language, Text::ProcessAllButton))
                            .disabled(!can_process_all)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.process_all(window, cx)),
                            ),
                    ),
            )
            .child(match &self.status {
                Status::Idle => div().into_any_element(),
                Status::Submitting => {
                    text_node("export-status", tr(language, Text::ExportSubmitting))
                        .into_any_element()
                }
                Status::Queued(id) => text_node(
                    "export-status",
                    tr_fmt(language, Text::ExportQueued, &[&id.0.to_string()]),
                )
                .into_any_element(),
                Status::Batch(outcome) => {
                    text_node("batch-status", outcome_message(language, outcome)).into_any_element()
                }
            })
    }
}
