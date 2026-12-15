//! Toasts: short results and errors drawn at the top right of the window.
//!
//! The library notification closes only on hover and has no countdown, so the app owns its
//! toast. Every toast closes by itself with a visible countdown, can always be closed with a
//! button, and is also kept in the activity log. The rules (timing, grouping, eviction) are in
//! `vaio_core::feedback`; [`ToastCenter`] runs them and draws the toasts.

mod center;
mod log;

use crate::ui::icons::AppIcon;
use gpui_kit::{
    component::{ActiveTheme, Theme},
    App, Hsla, SharedString, Window,
};
use std::rc::Rc;
use vaio_core::feedback::{Level, ToastId, ToastSpec};

pub use center::ToastCenter;
pub use log::open_activity_log;

/// The importance of a toast. It decides the icon, the colour and the minimum time on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}
impl ToastLevel {
    /// Each level has its own shape, so the level is never told by colour alone.
    pub fn icon(self) -> AppIcon {
        match self {
            Self::Info => AppIcon::Info,
            Self::Success => AppIcon::CheckCircle,
            Self::Warning => AppIcon::Warning,
            Self::Error => AppIcon::XCircle,
        }
    }

    /// The theme role that tints the icon and the countdown of this level.
    fn color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Info => theme.info,
            Self::Success => theme.success,
            Self::Warning => theme.warning,
            Self::Error => theme.danger,
        }
    }
}
impl From<ToastLevel> for Level {
    fn from(level: ToastLevel) -> Self {
        match level {
            ToastLevel::Info => Level::Info,
            ToastLevel::Success => Level::Success,
            ToastLevel::Warning => Level::Warning,
            ToastLevel::Error => Level::Error,
        }
    }
}
impl From<Level> for ToastLevel {
    fn from(level: Level) -> Self {
        match level {
            Level::Info => Self::Info,
            Level::Success => Self::Success,
            Level::Warning => Self::Warning,
            Level::Error => Self::Error,
        }
    }
}

/// What an action toast runs when a button is pressed.
pub type ActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Shows `message` as a toast of `level`.
pub fn notify(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    message: impl Into<SharedString>,
) {
    push(window, cx, level, None, message.into(), None, Vec::new());
}

/// Shows a toast with a title that names what failed or finished, and a description below it.
pub fn notify_titled(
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
        None,
        Vec::new(),
    );
}

/// Like [`notify_titled`], but a later toast with the same `T` replaces this one, so a burst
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
        Some(std::any::type_name::<T>()),
        Vec::new(),
    );
}

/// Shows a toast with a button. The toast stays at least 10 seconds, and pressing the button
/// runs `on_action` and closes the toast.
pub fn notify_action(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    action_label: impl Into<SharedString>,
    on_action: impl Fn(&mut Window, &mut App) + 'static,
) -> ToastId {
    notify_actions(
        window,
        cx,
        level,
        title,
        message,
        vec![(action_label.into(), Rc::new(on_action))],
    )
}

/// Shows buttons in order. Pressing one closes the toast and runs its callback.
pub fn notify_actions(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    actions: Vec<(SharedString, ActionCallback)>,
) -> ToastId {
    push(
        window,
        cx,
        level,
        Some(title.into()),
        message.into(),
        None,
        actions,
    )
}

fn push(
    window: &mut Window,
    cx: &mut App,
    level: ToastLevel,
    title: Option<SharedString>,
    message: SharedString,
    group: Option<&'static str>,
    actions: Vec<(SharedString, ActionCallback)>,
) -> ToastId {
    let (labels, callbacks) = actions
        .into_iter()
        .map(|(label, callback)| (label.to_string(), callback))
        .unzip();
    let spec = ToastSpec {
        level: level.into(),
        title: title.map(|title| title.to_string()),
        message: message.to_string(),
        group,
        actions: labels,
    };
    ToastCenter::for_window(window, cx)
        .update(cx, |center, cx| center.push(spec, callbacks, window, cx))
}

/// Marks the one toast that summarizes failed exports.
pub struct FailedExports;
/// Marks the one toast that summarizes finished exports.
pub struct FinishedExports;

/// The colour of `level` in the theme now shown.
fn level_color(level: Level, cx: &App) -> Hsla {
    ToastLevel::from(level).color(cx.theme())
}
