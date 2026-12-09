use super::folder::{fit_folder_path, fitted_folder_text, middle_ellipsis, output_extension};
use super::*;
use crate::ui::icons::AppIcon;
use gpui_kit::{
    base::TestTextExt as _, component::tooltip::Tooltip, Focusable, Pixels, RenderOnce, TextRun,
};

/// Fallback character budget before the first prepaint measures the folder field width.
const INITIAL_FOLDER_MAX_CHARS: usize = 32;

impl Render for ExportPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.settings.read(cx).language();
        let choose_folder = tr(language, Text::ExportChooseFolder);
        let compact = window.viewport_size().height <= px(640.);
        let hint = match self.cut {
            CutMode::Fast => Text::ExportCutFastHint,
            CutMode::Precise => Text::ExportCutPreciseHint,
        };
        let folder_field = self.render_folder_field(window, cx);
        let stem_field = self.render_stem_field(window, cx);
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
                    .v_flex()
                    .min_w_0()
                    .gap_1()
                    .when(!compact, |this| this.gap_2())
                    .child(
                        div()
                            .v_flex()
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
                                    .child(div().flex_1().min_w_0().child(folder_field))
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
                    .child(
                        div()
                            .v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_sm().child(tr(language, Text::ExportNameStem)))
                            .child(stem_field),
                    ),
            )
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
                            .flex_1()
                            .min_w_0()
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
    fn render_folder_field(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let width_state = window.use_keyed_state("export-folder-width", cx, |_, _| None::<Pixels>);
        let folder_focus = self.folder.read(cx).focus_handle(cx);
        if folder_focus.is_focused(window) {
            return Input::new(&self.folder)
                .id("export-folder")
                .small()
                .into_any_element();
        }
        let full_path = self.folder.read(cx).value();
        let display: SharedString = match *width_state.read(cx) {
            Some(width) => {
                fit_folder_path(
                    &full_path,
                    width,
                    window.text_style().font(),
                    window.rem_size() * 0.875,
                    cx.theme().foreground,
                    window,
                )
                .0
            }
            None => middle_ellipsis(&full_path, INITIAL_FOLDER_MAX_CHARS).into(),
        };
        let tip = full_path.clone();
        div()
            .id("export-folder")
            .test_support()
            .tab_index(0)
            .track_focus(&folder_focus)
            .h_flex()
            .w_full()
            .min_w_0()
            .h_6()
            .px(px(8.))
            .py(px(2.))
            .text_sm()
            .bg(cx.theme().input_background())
            .border_1()
            .border_color(cx.theme().input)
            .rounded(cx.theme().radius)
            .text_color(cx.theme().foreground)
            .cursor_text()
            .items_center()
            .aria_label(display.clone())
            .aria_value(full_path.clone())
            .when(!full_path.is_empty(), |this| {
                let tip = tip.clone();
                this.aria_description(full_path.clone())
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.folder.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }))
            .child(
                div()
                    .id("export-folder-text")
                    .test_support()
                    .w_full()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .aria_label(display.clone())
                    .test_text(display)
                    .child(fitted_folder_text(full_path, width_state)),
            )
            .into_any_element()
    }

    fn render_stem_field(&self, window: &mut Window, cx: &gpui_kit::App) -> gpui_kit::AnyElement {
        let stem_text = self.stem.read(cx).value();
        let extension = output_extension(self.source.as_deref(), self.cut);
        let full_name = match &extension {
            Some(ext) => SharedString::from(format!("{stem_text}{ext}")),
            None => stem_text.clone(),
        };
        let truncated = is_stem_truncated(&stem_text, &self.stem, window, cx);
        let stem_input = Input::new(&self.stem)
            .id("export-stem-input")
            .small()
            .when_some(extension, |this, ext| {
                this.suffix(
                    text_node("export-stem-extension", ext)
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            });
        div()
            .id("export-stem")
            .test_support()
            .w_full()
            .min_w_0()
            .aria_value(stem_text)
            .when(truncated, |this| {
                let tip = full_name.clone();
                this.aria_description(full_name)
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .child(stem_input)
            .into_any_element()
    }
}

fn is_stem_truncated(
    stem: &str,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &gpui_kit::App,
) -> bool {
    if stem.is_empty() {
        return false;
    }
    let rem = window.rem_size();
    let font_size = rem * 0.875;
    let run = TextRun {
        len: stem.len(),
        font: window.text_style().font(),
        color: cx.theme().foreground,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text_width = window
        .text_system()
        .shape_line(SharedString::from(stem.to_owned()), font_size, &[run], None)
        .width;
    let available = input
        .read(cx)
        .text_bounds()
        .map(|bounds| bounds.size.width)
        .filter(|width| *width > px(0.))
        .unwrap_or_else(|| rem * 12.);
    text_width > available
}
