use super::{layout::Layout, WorkspaceView};
use crate::ui::icons::AppIcon;
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        StyledExt,
    },
    div,
    prelude::*,
    Context, IntoElement, Window,
};
use vaio_core::i18n::{tr, Text};

pub(super) fn render(
    view: &WorkspaceView,
    layout: Layout,
    window: &Window,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let settings = tr(language, Text::WorkspaceSettings);
    let rem = window.rem_size();
    let pad_x = if layout.toolbar_labels {
        rem * 0.75
    } else {
        rem * 0.5
    };
    let gap = if layout.toolbar_labels {
        rem * 0.5
    } else {
        rem * 0.25
    };
    div()
        .id("workspace-toolbar")
        .test_support()
        .h_flex()
        .h(rem * 3.5)
        .min_w_0()
        .items_center()
        .px(pad_x)
        .gap(gap)
        .child(
            Button::new("workspace-add")
                .min_w_0()
                .icon(AppIcon::Plus.icon())
                .label(tr(language, Text::WorkspaceAddFile))
                .on_click(cx.listener(|view, _, window, cx| view.prompt_for_source(window, cx))),
        )
        .child(
            Button::new("workspace-settings")
                .ghost()
                .flex_none()
                .icon(AppIcon::Gear.icon())
                .accessibility_label(settings)
                .tooltip(settings)
                .on_click(cx.listener(|view, _, window, cx| view.open_settings(window, cx))),
        )
}
