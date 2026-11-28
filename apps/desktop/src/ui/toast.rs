//! Toasts: short results and errors that appear at the top right of the window.
//!
//! The library notification already supports a placement, an autohide flag and a replace-by-id
//! rule, so the only custom code is the level mapping. Many failures are grouped by the caller
//! with one stable [`Notification::id`] per kind, so a new push replaces the old toast.
use gpui_kit::{
    component::{notification::Notification, ActiveTheme, Icon, IconName, StyledExt, WindowExt},
    div,
    prelude::*,
    Anchor, App, SharedString, TestSupportExt, Window,
};

/// Every toast appears in the top right corner of the window.
pub const TOAST_PLACEMENT: Anchor = Anchor::TopRight;

/// The importance of a toast. It decides the icon and whether the toast closes by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}
impl ToastLevel {
    /// Info and success close by themselves; warning and error stay until the user closes them.
    pub fn autohides(self) -> bool {
        matches!(self, Self::Info | Self::Success)
    }

    /// Each level has its own shape, so the level is never told by colour alone.
    pub fn icon(self) -> IconName {
        match self {
            Self::Info => IconName::Info,
            Self::Success => IconName::CircleCheck,
            Self::Warning => IconName::TriangleAlert,
            Self::Error => IconName::CircleX,
        }
    }
}

/// Shows `message` as a toast of `level`.
pub fn notify(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    message: impl Into<SharedString>,
) {
    push(window, cx, level, None, message.into(), None);
}

/// Shows a toast with a title that names what failed or finished, and a description below it.
pub fn notify_titled(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) {
    push(window, cx, level, Some(title.into()), message.into(), None);
}

/// Like [`notify_titled`], but a later toast with the same `key` replaces this one, so a burst
/// of the same kind of event never shows more than one toast.
pub fn notify_grouped<T: 'static>(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) {
    push(
        window,
        cx,
        level,
        Some(title.into()),
        message.into(),
        Some(Grouping::of::<T>()),
    );
}

/// How a toast is identified for replacement.
struct Grouping(fn(Notification) -> Notification);
impl Grouping {
    fn of<T: 'static>() -> Self {
        Self(|notification| notification.id::<T>())
    }
}

fn push(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: Option<SharedString>,
    message: SharedString,
    grouping: Option<Grouping>,
) {
    let theme = cx.theme();
    let color = match level {
        ToastLevel::Info => theme.info,
        ToastLevel::Success => theme.success,
        ToastLevel::Warning => theme.warning,
        ToastLevel::Error => theme.danger,
    };
    let mut notification = Notification::new()
        .placement(TOAST_PLACEMENT)
        .autohide(level.autohides())
        .icon(Icon::new(level.icon()).text_color(color))
        .content(move |_, _, _| {
            let message = message.clone();
            div()
                .v_flex()
                .when_some(title.clone(), |this, title| {
                    this.child(
                        div()
                            .id("toast-title")
                            .test_support()
                            .aria_label(title.clone())
                            .text_sm()
                            .font_semibold()
                            .child(title),
                    )
                })
                .child(
                    div()
                        .id("toast-message")
                        .test_support()
                        .aria_label(message.clone())
                        .text_sm()
                        .child(message),
                )
                .into_any_element()
        });
    if let Some(Grouping(apply)) = grouping {
        notification = apply(notification);
    }
    window.push_notification(notification, cx);
}

/// Marks the one toast that summarizes failed exports.
pub struct FailedExports;
/// Marks the one toast that summarizes finished exports.
pub struct FinishedExports;
