//! The application's common Dialog policy and actions.

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    dialog::DialogFooter,
    ActiveTheme, StyledExt, WindowExt,
};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, relative, App, IntoElement, Pixels, SharedString, Window};
use std::{cell::Cell, rc::Rc};

type Callback = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

const DIALOG_WIDTH_REM: f32 = 27.;
const WIDE_DIALOG_WIDTH_REM: f32 = 36.;

#[derive(Clone)]
pub struct ModalAction {
    id: &'static str,
    label: SharedString,
    callback: Callback,
    danger: bool,
    primary: bool,
    focused: bool,
}

impl ModalAction {
    pub fn new(
        id: &'static str,
        label: impl Into<SharedString>,
        callback: impl Fn(&mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            callback: Rc::new(callback),
            danger: false,
            primary: false,
            focused: false,
        }
    }

    /// Draws the button in the danger style, for an action that destroys something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Draws the button in the primary style, for the main action of the dialog.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Gives the button the keyboard focus when the dialog opens.
    pub fn focused(mut self) -> Self {
        self.focused = true;
        self
    }
}

/// Opens a dismissible modal. Body values are cloned for each Dialog render.
pub fn open_modal(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    body: impl IntoElement + Clone + 'static,
    actions: Vec<ModalAction>,
) {
    open_with_policy(
        window,
        cx,
        title,
        body,
        actions,
        Some(ModalAction::new("dismiss", "", |_, _| true)),
    );
}

pub(crate) fn open_with_policy(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    body: impl IntoElement + Clone + 'static,
    actions: Vec<ModalAction>,
    dismissal: Option<ModalAction>,
) {
    open_with_content(
        window,
        cx,
        DIALOG_WIDTH_REM,
        body,
        move |_| (title.clone(), actions.clone()),
        dismissal,
    );
}

/// Recomputes title and actions with the body, so a language change also updates modal chrome.
pub fn open_dynamic_modal(
    window: &mut Window,
    cx: &mut App,
    body: impl IntoElement + Clone + 'static,
    content: impl Fn(&App) -> (SharedString, Vec<ModalAction>) + 'static,
) {
    open_with_content(
        window,
        cx,
        DIALOG_WIDTH_REM,
        body,
        content,
        Some(ModalAction::new("dismiss", "", |_, _| true)),
    );
}

/// Like [`open_dynamic_modal`], at the wider 36rem dialog width (used for Settings).
pub fn open_wide_dynamic_modal(
    window: &mut Window,
    cx: &mut App,
    body: impl IntoElement + Clone + 'static,
    content: impl Fn(&App) -> (SharedString, Vec<ModalAction>) + 'static,
) {
    open_with_content(
        window,
        cx,
        WIDE_DIALOG_WIDTH_REM,
        body,
        content,
        Some(ModalAction::new("dismiss", "", |_, _| true)),
    );
}

/// Rounded grouped list container with `panel` background and `1px` border.
pub(crate) fn grouped_list(cx: &App) -> gpui_kit::Div {
    div()
        .v_flex()
        .rounded(px(10.))
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted)
}

/// Shared 6px Lagoon progress bar used in the export queue and quit dialog.
pub(crate) fn progress_bar(progress: f32, cx: &App) -> gpui_kit::Div {
    div()
        .h(px(6.))
        .rounded(px(3.))
        .overflow_hidden()
        .bg(cx.theme().border)
        .child(
            div()
                .h_full()
                .w(relative(progress.clamp(0., 1.)))
                .bg(cx.theme().primary),
        )
}

/// One label-left / control-right row inside [`grouped_list`].
pub(crate) fn grouped_row(
    label: impl IntoElement,
    control: impl IntoElement,
    error: Option<gpui_kit::AnyElement>,
    divider: bool,
    cx: &App,
) -> impl IntoElement {
    div()
        .v_flex()
        .gap_1()
        .px_3()
        .py(px(10.))
        .when(divider, |this| {
            this.border_b_1().border_color(cx.theme().border)
        })
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap_2()
                .child(label)
                .child(control),
        )
        .children(error)
}

/// Applies segmented pill styling to a [`gpui_kit::base::Radio`].
pub(crate) fn style_segmented_radio(
    radio: gpui_kit::base::Radio,
    active: bool,
    focused: bool,
    cx: &App,
) -> gpui_kit::base::Radio {
    let bg = if active {
        cx.theme().popover
    } else {
        cx.theme().background.opacity(0.)
    };
    let fg = if active {
        cx.theme().foreground
    } else {
        cx.theme().muted_foreground
    };
    // Each option starts from the width of its own text and shares what is left, so a long
    // name ("Theo hệ thống") is not cut into an equal third.
    radio
        .flex_auto()
        .min_h(px(32.))
        .px_2()
        .py_1()
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(13.))
        .whitespace_nowrap()
        .bg(bg)
        .text_color(fg)
        .border_2()
        .border_color(if focused {
            cx.theme().ring
        } else {
            bg.opacity(0.)
        })
        .when(active, |r| r.font_semibold().shadow_xs())
        .hover(|s| s.text_color(cx.theme().foreground))
}

/// Pill track holding segmented radio options.
pub(crate) fn segmented_track(
    children: impl IntoIterator<Item = gpui_kit::base::Radio>,
    cx: &App,
) -> gpui_kit::Div {
    div()
        .h_flex()
        .flex_none()
        .min_w(px(196.))
        .p(px(3.))
        .gap(px(3.))
        .rounded(px(9.))
        .bg(cx.theme().background)
        .children(children)
}

/// Collapsed queue summary: truncated job name, 6px progress bar, and muted percent.
pub(crate) fn queue_current_bar(
    name: String,
    progress: f32,
    percent: u8,
    rem: Pixels,
    cx: &App,
) -> impl IntoElement {
    div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(rem * 0.6)
        .child(div().min_w_0().truncate().text_sm().child(name))
        .child(queue_progress_bar(
            "queue-current-bar".into(),
            progress,
            rem,
            cx,
        ))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .whitespace_nowrap()
                .child(format!("{percent}%")),
        )
}

/// Queue-sized 6px progress bar (`3rem` to `16rem`) with a test-support element id.
pub(crate) fn queue_progress_bar(
    id: SharedString,
    progress: f32,
    rem: Pixels,
    cx: &App,
) -> impl IntoElement {
    progress_bar(progress, cx)
        .id(id)
        .flex_1()
        .min_w(rem * 3.)
        .max_w(rem * 16.)
        .test_support()
}

fn open_with_content(
    window: &mut Window,
    cx: &mut App,
    width_rem: f32,
    body: impl IntoElement + Clone + 'static,
    content: impl Fn(&App) -> (SharedString, Vec<ModalAction>) + 'static,
    dismissal: Option<ModalAction>,
) {
    let focus = cx.focus_handle();
    let focus_pending = Rc::new(Cell::new(true));
    window.open_dialog(cx, move |dialog, window, cx| {
        let (title, actions) = content(cx);
        let rem = window.rem_size();
        if focus_pending.get() && actions.iter().any(|action| action.focused) {
            focus_pending.set(false);
            let focus = focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        let dismissal = dismissal.clone();
        let dismissible = dismissal.is_some();
        dialog
            .overlay(true)
            .overlay_closable(dismissible)
            .keyboard(dismissible)
            .close_button(false)
            .centered()
            .width(rem * width_rem)
            .bg(cx.theme().popover)
            .rounded(px(18.))
            .p(rem * 1.25)
            .gap(rem * 0.85)
            .on_cancel(move |_, window, cx| {
                dismissal
                    .as_ref()
                    .is_some_and(|action| (action.callback)(window, cx))
            })
            .title(
                div()
                    .id("modal-title")
                    .test_support()
                    .aria_label(title.clone())
                    .text_size(rem * 1.25)
                    .line_height(relative(1.25))
                    .font_semibold()
                    .child(title.clone()),
            )
            .child(body.clone())
            .when(!actions.is_empty(), |dialog| {
                dialog.footer(
                    DialogFooter::new()
                        .gap(rem * 0.5)
                        .children(actions.iter().map(|action| {
                            let callback = action.callback.clone();
                            let button_height = (rem * 2.75).max(px(44.));
                            div().flex_1().min_w_0().child(
                                Button::new(action.id)
                                    .w_full()
                                    .min_h(button_height)
                                    .label(action.label.clone())
                                    .when(action.danger, |button| button.danger())
                                    .when(action.primary, |button| button.primary())
                                    .when(action.focused, |button| button.track_focus(&focus))
                                    .on_click(move |_, window, cx| {
                                        if callback(window, cx) {
                                            window.close_dialog(cx);
                                        }
                                    }),
                            )
                        })),
                )
            })
    });
}
