//! The activity log: every toast, also after it has closed.

use super::{level_color, ToastCenter, ToastLevel};
use crate::ui::{
    modal::{open_dynamic_modal, ModalAction},
    settings::SettingsView,
};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    App, Context, Entity, IntoElement, Render, Subscription, TestSupportExt, Window,
};
use vaio_core::i18n::{tr, Text};

/// The log as a dialog body; it follows the toast center and the language setting.
struct ActivityLogView {
    center: Entity<ToastCenter>,
    settings: Entity<SettingsView>,
    _subscriptions: [Subscription; 2],
}

impl Render for ActivityLogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.settings.read(cx).language();
        let entries: Vec<_> = self
            .center
            .read(cx)
            .queue()
            .log()
            .map(|spec| (spec.level, spec.title.clone(), spec.message.clone()))
            .collect();
        let theme = cx.theme();
        let empty = tr(language, Text::ActivityLogEmpty);
        div()
            .id("activity-log")
            .test_support()
            .v_flex()
            .gap_3()
            .max_h(window.rem_size() * 24.)
            .overflow_y_scroll()
            .when(entries.is_empty(), |this| {
                this.child(
                    div()
                        .id("activity-log-empty")
                        .test_support()
                        .aria_label(empty)
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(empty),
                )
            })
            .children(entries.into_iter().enumerate().map(|(index, entry)| {
                let (level, title, message) = entry;
                let label = match &title {
                    Some(title) => format!("{title}. {message}"),
                    None => message.clone(),
                };
                div()
                    .id(format!("activity-log-entry-{index}"))
                    .test_support()
                    .aria_label(label)
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        ToastLevel::from(level)
                            .icon()
                            .icon()
                            .text_color(level_color(level, cx)),
                    )
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .when_some(title, |this, title| {
                                this.child(div().font_semibold().child(title))
                            })
                            .child(div().child(message)),
                    )
            }))
    }
}

/// Opens the activity log in a dialog.
pub fn open_activity_log(settings: Entity<SettingsView>, window: &mut Window, cx: &mut App) {
    let center = ToastCenter::for_window(window, cx);
    let body = cx.new(|cx| ActivityLogView {
        _subscriptions: [
            cx.observe(&center, |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
        ],
        center,
        settings: settings.clone(),
    });
    open_dynamic_modal(window, cx, body, move |cx| {
        let language = settings.read(cx).language();
        (
            tr(language, Text::ActivityLog).into(),
            vec![ModalAction::new(
                "activity-log-close",
                tr(language, Text::Close),
                |_, _| true,
            )],
        )
    });
}
