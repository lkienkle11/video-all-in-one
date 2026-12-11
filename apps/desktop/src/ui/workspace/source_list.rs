use super::{layout::Layout, WorkspaceView};
use crate::ui::settings::label;
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{button::Button, Selectable, StyledExt},
    div,
    prelude::*,
    Context, IntoElement, SharedString,
};
use vaio_core::i18n::{tr, Text};

pub(super) fn render(
    view: &WorkspaceView,
    layout: Layout,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let unit = view.settings.read(cx).time_unit();
    let state = view.state.read(cx);
    let rail = layout.source_rail;
    div()
        .id("workspace-sources")
        .test_support()
        .v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .when(!rail, |this| {
            this.child(
                label("sources-title", tr(language, Text::SourcesTitle))
                    .min_w_0()
                    .truncate()
                    .p_3()
                    .font_semibold(),
            )
        })
        .child(
            div()
                .id("source-rows")
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .when(rail, |this| this.p_1())
                .when(!rail, |this| this.p_3())
                .when(state.sources().is_empty() && !rail, |this| {
                    this.child(
                        label("sources-empty", tr(language, Text::SourcesEmpty))
                            .min_w_0()
                            .truncate(),
                    )
                })
                .children(state.sources().iter().enumerate().map(|(index, source)| {
                    let path = source.path().to_owned();
                    let selected = state
                        .selected()
                        .is_some_and(|selected| selected.path() == source.path());
                    let title = format!(
                        "{} · {}",
                        source
                            .path()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                        source.info().duration.format(unit)
                    );
                    let visible_label = if rail {
                        format!("{}", index + 1)
                    } else {
                        title.clone()
                    };
                    Button::new(SharedString::from(format!(
                        "source:{}",
                        source.path().display()
                    )))
                    .w_full()
                    .min_w_0()
                    .label(visible_label)
                    .accessibility_label(title.clone())
                    .tooltip(title)
                    .selected(selected)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.select_source(path.clone(), window, cx)
                    }))
                })),
        )
}
