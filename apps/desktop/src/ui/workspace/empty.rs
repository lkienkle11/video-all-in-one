//! Full-width empty state drawn over the workspace regions when no videos are listed.

use super::WorkspaceView;
use crate::ui::icons::AppIcon;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, StyledExt,
    },
    div,
    prelude::*,
    px, Context, IntoElement, Pixels, TestSupportExt, Window,
};
use vaio_core::i18n::{tr, Text};

pub(super) fn wrap_body(
    view: &WorkspaceView,
    top_strip: Option<gpui_kit::AnyElement>,
    main_area: impl IntoElement,
    queue_collapsed: bool,
    window: &Window,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .children(top_strip)
        .child(main_area)
        .children(overlay(view, queue_collapsed, window, cx))
}

pub(super) fn overlay(
    view: &WorkspaceView,
    queue_collapsed: bool,
    window: &Window,
    cx: &Context<WorkspaceView>,
) -> Option<impl IntoElement> {
    if !view.state.read(cx).sources().is_empty() {
        return None;
    }
    let rem = window.rem_size();
    let bottom_inset = if queue_collapsed {
        px(0.)
    } else {
        view.queue_height.unwrap_or(rem * 10.)
    };
    Some(render(view, bottom_inset, window, cx))
}

pub(super) fn render(
    view: &WorkspaceView,
    bottom_inset: Pixels,
    window: &Window,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let rem = window.rem_size();
    let box_width = (window.viewport_size().width * 0.7).min(rem * 20.);
    let box_height = box_width * 0.5;
    div()
        .id("workspace-empty")
        .test_support()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom(bottom_inset)
        .occlude()
        .v_flex()
        .items_center()
        .justify_center()
        .p_6()
        .gap(rem * 0.9)
        .bg(cx.theme().background)
        .child(
            div()
                .w(box_width)
                .h(box_height)
                .border_2()
                .border_dashed()
                .border_color(cx.theme().border)
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().primary)
                .child(AppIcon::Film.icon().size(rem * 3.)),
        )
        .child(
            div()
                .text_size(rem * 1.25)
                .font_semibold()
                .child(tr(language, Text::PreviewEmpty)),
        )
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(tr(language, Text::EmptyStateBody)),
        )
        .child(
            Button::new("empty-add-files")
                .primary()
                .icon(AppIcon::Plus.icon())
                .label(tr(language, Text::WorkspaceAddFile))
                .on_click(cx.listener(|view, _, window, cx| view.prompt_for_source(window, cx))),
        )
}
