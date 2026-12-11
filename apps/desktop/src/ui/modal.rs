//! The application's common Dialog policy and actions.

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    dialog::DialogFooter,
    WindowExt,
};
use gpui_kit::prelude::*;
use gpui_kit::{div, App, IntoElement, SharedString, Window};
use std::{cell::Cell, rc::Rc};

type Callback = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

#[derive(Clone)]
pub struct ModalAction {
    id: &'static str,
    label: SharedString,
    callback: Callback,
    danger: bool,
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
            focused: false,
        }
    }

    /// Draws the button in the danger style, for an action that destroys something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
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
        body,
        content,
        Some(ModalAction::new("dismiss", "", |_, _| true)),
    );
}

fn open_with_content(
    window: &mut Window,
    cx: &mut App,
    body: impl IntoElement + Clone + 'static,
    content: impl Fn(&App) -> (SharedString, Vec<ModalAction>) + 'static,
    dismissal: Option<ModalAction>,
) {
    let focus = cx.focus_handle();
    let focus_pending = Rc::new(Cell::new(true));
    window.open_dialog(cx, move |dialog, window, cx| {
        let (title, actions) = content(cx);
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
                    .child(title.clone()),
            )
            .child(body.clone())
            .footer(DialogFooter::new().children(actions.iter().map(|action| {
                let callback = action.callback.clone();
                Button::new(action.id)
                    .label(action.label.clone())
                    .when(action.danger, |button| button.danger())
                    .when(action.focused, |button| button.track_focus(&focus))
                    .on_click(move |_, window, cx| {
                        if callback(window, cx) {
                            window.close_dialog(cx);
                        }
                    })
            })))
    });
}
