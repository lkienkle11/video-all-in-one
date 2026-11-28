//! Confirmation shown before quitting with unfinished exports.

use super::modal::{open_with_policy, ModalAction};
use gpui_kit::{App, Global, Window};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
use vaio_core::i18n::{tr, tr_fmt, Language, Text};

#[derive(Default)]
pub(crate) struct QuitDialog(Weak<Cell<bool>>);

impl Global for QuitDialog {}

impl QuitDialog {
    pub(crate) fn open(
        language: Language,
        running: usize,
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
        );
        open_with_policy(
            window,
            cx,
            title.into(),
            "",
            vec![keep_exporting.clone(), quit_anyway],
            Some(keep_exporting),
        );
    }
}
