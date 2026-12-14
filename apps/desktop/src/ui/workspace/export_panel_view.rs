#[path = "details/export_panel_output_fields.rs"]
mod output_fields;

use super::*;
use crate::ui::icons::AppIcon;
use gpui_kit::{Focusable, Pixels};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FormatOption {
    format: OutputFormat,
    label: &'static str,
}

impl SelectItem for FormatOption {
    type Value = OutputFormat;

    fn title(&self) -> SharedString {
        self.label.into()
    }

    fn value(&self) -> &Self::Value {
        &self.format
    }
}

pub(super) fn format_options(language: Language) -> SearchableVec<FormatOption> {
    SearchableVec::new(vec![
        FormatOption {
            format: OutputFormat::Source,
            label: tr(language, Text::ExportFormatSource),
        },
        FormatOption {
            format: OutputFormat::Mp4,
            label: tr(language, Text::ExportFormatMp4),
        },
        FormatOption {
            format: OutputFormat::Wav,
            label: tr(language, Text::ExportFormatWav),
        },
    ])
}

impl ExportPanel {
    pub(super) fn sync_format_labels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = self.settings.read(cx).language();
        if language == self.format_language {
            return;
        }
        self.format_language = language;
        self.format_select.update(cx, |select, cx| {
            select.set_items(format_options(language), window, cx)
        });
    }

    pub(super) fn apply_format(
        &mut self,
        format: OutputFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.format = format;
        if let Some(cut) = sync_format(format) {
            self.cut = cut;
        }
        self.save_options(cx);
        self.ensure_keyframe_probe(window, cx);
        cx.notify();
    }

    pub(super) fn apply_cut(&mut self, cut: CutMode, window: &mut Window, cx: &mut Context<Self>) {
        self.cut = cut;
        self.format = format_for_cut(self.format, cut);
        let format = self.format;
        self.format_select.update(cx, |select, cx| {
            select.set_selected_value(&format, window, cx)
        });
        self.save_options(cx);
        self.ensure_keyframe_probe(window, cx);
        cx.notify();
    }
}

impl Render for ExportPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.settings.read(cx).language();
        let choose_folder = tr(language, Text::ExportChooseFolder);
        let compact = super::super::layout::layout_for_window(window).details_tabs;
        let wav = self.format == OutputFormat::Wav;
        let format_label = tr(language, Text::ExportFormat);
        let hint = match self.cut {
            CutMode::Fast => Text::ExportCutFastHint,
            CutMode::Precise => Text::ExportCutPreciseHint,
        };
        let width_state = window.use_keyed_state("export-folder-width", cx, |_, _| None::<Pixels>);
        let scroll = self.editor.read(cx).reveal_scroll();
        let folder_focus = self.folder.read(cx).focus_handle(cx);
        let stem_focus = self.stem.read(cx).focus_handle(cx);
        let (reencoded, keyframe_error) = self.preview_reencode_state(cx);
        let folder_field = self.render_folder_field(&width_state, window, cx);
        let stem_field = self.render_stem_field(reencoded, window, cx);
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
                    .v_flex()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_sm().child(format_label))
                    .child(
                        Select::new(&self.format_select)
                            .id("export-format")
                            .small()
                            .w_full()
                            .accessibility_label(format_label),
                    ),
            )
            .child(
                if compact {
                    div().v_flex()
                } else {
                    div().h_flex()
                }
                .min_w_0()
                .gap_2()
                .items_start()
                .child(
                    div()
                        .v_flex()
                        .when(!compact, |this| this.flex_1())
                        .min_w_0()
                        .gap_1()
                        .child(
                            Radio::new("export-cut-fast")
                                .label(tr(language, Text::ExportCutFast))
                                .checked(self.cut == CutMode::Fast)
                                .disabled(wav)
                                .on_change(cx.listener(|this, _, window, cx| {
                                    this.apply_cut(CutMode::Fast, window, cx);
                                })),
                        )
                        .child(
                            Radio::new("export-cut-precise")
                                .label(tr(language, Text::ExportCutPrecise))
                                .checked(self.cut == CutMode::Precise)
                                .disabled(wav)
                                .on_change(cx.listener(|this, _, window, cx| {
                                    this.apply_cut(CutMode::Precise, window, cx);
                                })),
                        )
                        .when(wav, |this| {
                            this.child(
                                text_node(
                                    "export-wav-note",
                                    tr(language, Text::ExportWavAudioOnly),
                                )
                                .text_sm()
                                .text_color(cx.theme().muted_foreground),
                            )
                        })
                        .when(!wav && !compact, |this| {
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
                        .when(!compact, |this| this.flex_1())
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
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .on_children_prepainted({
                                                let width_state = width_state.clone();
                                                let view_id = cx.entity_id();
                                                move |parts, window, cx| {
                                                    let Some(bounds) = parts.first() else {
                                                        return;
                                                    };
                                                    let available =
                                                        (bounds.size.width - px(18.)).max(px(0.));
                                                    if available > px(0.)
                                                        && *width_state.read(cx) != Some(available)
                                                    {
                                                        width_state.update(cx, |width, _| {
                                                            *width = Some(available);
                                                        });
                                                        window.on_next_frame(move |_, cx| {
                                                            cx.notify(view_id);
                                                        });
                                                    }
                                                }
                                            })
                                            .child(folder_field),
                                    )
                                    .child(
                                        Button::new("export-folder-pick")
                                            .small()
                                            .flex_none()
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
                            })
                            .map(|el| scroll.reveal_focused(el, &folder_focus, window, cx)),
                    )
                    .child(
                        div()
                            .v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_sm().child(tr(language, Text::ExportNameStem)))
                            .child(stem_field)
                            .when(reencoded, |this| {
                                this.child(
                                    text_node(
                                        "export-reencode-note",
                                        tr(language, Text::ExportReencodeNote),
                                    )
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                                )
                            })
                            .when(keyframe_error, |this| {
                                this.child(
                                    text_node(
                                        "export-keyframe-error",
                                        tr(language, Text::ExportFailureKeyframeUnavailable),
                                    )
                                    .text_sm()
                                    .text_color(cx.theme().danger),
                                )
                            })
                            .map(|el| scroll.reveal_focused(el, &stem_focus, window, cx)),
                    ),
            )
    }
}
