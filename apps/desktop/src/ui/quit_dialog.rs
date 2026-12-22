//! Confirmation shown before quitting with unfinished exports.

use super::modal::{grouped_list, open_with_policy, progress_bar, ModalAction};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    px, App, Global, IntoElement, RenderOnce, Window,
};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
use vaio_core::i18n::{tr, tr_fmt, Language, Text};

/// One unfinished export shown in the quit confirmation dialog.
#[derive(Clone, Debug)]
pub(crate) struct QuitJobRow {
    pub(crate) name: String,
    pub(crate) progress: f32,
    pub(crate) percent: u8,
}

#[derive(Default)]
pub(crate) struct QuitDialog(Weak<Cell<bool>>);

impl Global for QuitDialog {}

impl QuitDialog {
    pub(crate) fn open(
        language: Language,
        running: usize,
        jobs: Vec<QuitJobRow>,
        quit: fn(&mut App),
        window: &mut Window,
        cx: &mut App,
    ) {
        let pending = cx.default_global::<Self>();
        if pending.0.upgrade().is_some_and(|open| open.get()) {
            return;
        }
        // The dialog owns this flag, so closing its window clears the pending question too.
        let open = Rc::new(Cell::new(true));
        pending.0 = Rc::downgrade(&open);
        let title = if running == 1 {
            Text::QuitOneExport
        } else {
            Text::QuitMultipleExports
        };
        let title = tr_fmt(language, title, &[&running.to_string()]);

        let keep_exporting = ModalAction::new(
            "keep-exporting",
            tr(language, Text::QuitKeepExporting),
            move |_, _| {
                open.set(false);
                true
            },
        );
        let quit_anyway = ModalAction::new(
            "quit-anyway",
            tr(language, Text::QuitAnyway),
            move |_, cx| {
                quit(cx);
                true
            },
        )
        .danger();
        open_with_policy(
            window,
            cx,
            title.into(),
            QuitBody { jobs },
            vec![keep_exporting.clone(), quit_anyway],
            Some(keep_exporting),
        );
    }
}

#[derive(Clone, IntoElement)]
struct QuitBody {
    jobs: Vec<QuitJobRow>,
}

impl RenderOnce for QuitBody {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let last = self.jobs.len().saturating_sub(1);
        div().v_flex().when(!self.jobs.is_empty(), |this| {
            this.child(
                grouped_list(cx).children(self.jobs.into_iter().enumerate().map(|(ix, job)| {
                    div()
                        .v_flex()
                        .gap_2()
                        .px_3()
                        .py(px(10.))
                        .when(ix < last, |this| {
                            this.border_b_1().border_color(cx.theme().border)
                        })
                        .child(
                            div()
                                .h_flex()
                                .min_w_0()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(job.name),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("{}%", job.percent)),
                                ),
                        )
                        .child(progress_bar(job.progress, cx).w_full())
                })),
            )
        })
    }
}
