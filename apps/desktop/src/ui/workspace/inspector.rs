use super::WorkspaceView;
use crate::ui::settings::label;
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    Context, IntoElement,
};
use vaio_core::i18n::{tr, tr_fmt, Text};

pub(super) fn render(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> impl IntoElement {
    let language = view.language(cx);
    let source = view.state.read(cx).selected();
    let details = source.map(|source| {
        let info = source.info();
        let mut lines = vec![tr_fmt(
            language,
            Text::InspectorContainer,
            &[&info.container],
        )];
        if let Some(video) = &info.video {
            lines.push(tr_fmt(
                language,
                Text::InspectorVideo,
                &[
                    &video.codec,
                    &video.width.to_string(),
                    &video.height.to_string(),
                ],
            ));
        }
        for audio in &info.audio {
            lines.push(tr_fmt(
                language,
                Text::InspectorAudio,
                &[&audio.codec, &audio.channels.to_string()],
            ));
        }
        lines.join("\n")
    });
    div()
        .id("workspace-inspector")
        .test_support()
        .v_flex()
        .size_full()
        .min_w_0()
        .child(
            label("inspector-title", tr(language, Text::InspectorTitle))
                .px_3()
                .py_1()
                .font_semibold(),
        )
        .child(
            div()
                .id("inspector-content")
                .test_support()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .track_scroll(view.editor.read(cx).scroll_handle())
                .px_3()
                .py_1()
                .v_flex()
                .gap_1()
                .child(match details {
                    Some(text) => label("inspector-streams", text)
                        .text_sm()
                        .into_any_element(),
                    None => label("inspector-empty", tr(language, Text::InspectorEmpty))
                        .into_any_element(),
                })
                .child(view.editor.clone())
                .child(view.export.clone()),
        )
        .child(
            div()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(super::export_panel::ExportPanel::actions(
                    view.export.clone(),
                )),
        )
}
