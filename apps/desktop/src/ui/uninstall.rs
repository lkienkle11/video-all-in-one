//! The confirmation shown before the app uninstalls itself.
//!
//! The dialog never starts anything itself: it calls a `runner`, so tests can check the request
//! without removing anything. The real runner is `real_runner`.

use super::{
    modal::{open_with_policy, ModalAction},
    settings::label,
    toast::{notify, ToastLevel},
};
use crate::app::data_base;
use gpui_kit::{
    component::{checkbox::Checkbox, ActiveTheme, StyledExt},
    div,
    prelude::*,
    App, IntoElement, RenderOnce, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::i18n::{tr, tr_fmt, Language, Text};
use vaio_platform::{
    channel::Channel,
    uninstall::{start, UninstallError, UninstallRequest},
};

/// Starts an uninstall; `Ok` means the helper runs and the app should quit now.
pub type UninstallRunner = Rc<dyn Fn(UninstallRequest) -> Result<(), UninstallError>>;

/// The runner of the real app: checks the data folder and starts the helper.
pub fn real_runner(channel: Channel) -> UninstallRunner {
    Rc::new(move |request| {
        let base = data_base()
            .ok_or_else(|| UninstallError::Io("no application data directory".to_owned()))?;
        start(&request, channel, &base)
    })
}

/// Opens the confirmation. `running` is the number of unfinished exports; they are named in the
/// dialog because uninstalling stops them. Cancel and Escape change nothing.
pub fn open(
    window: &mut Window,
    cx: &mut App,
    language: Language,
    running: usize,
    runner: UninstallRunner,
    quit: fn(&mut App),
) {
    let delete_data = Rc::new(Cell::new(false));
    let body = UninstallBody {
        language,
        running,
        delete_data: delete_data.clone(),
    };
    let cancel = ModalAction::new(
        "uninstall-cancel",
        tr(language, Text::UninstallCancel),
        |_, _| true,
    );
    let confirm = ModalAction::new(
        "uninstall-confirm",
        tr(language, Text::UninstallConfirm),
        move |window, cx| {
            let request = UninstallRequest {
                remove_data: delete_data.get(),
            };
            match runner(request) {
                Ok(()) => quit(cx),
                Err(error) => {
                    eprintln!("Uninstall did not start: {error}");
                    notify(
                        window,
                        cx,
                        ToastLevel::Error,
                        tr(language, Text::UninstallFailed),
                    );
                }
            }
            true
        },
    );
    open_with_policy(
        window,
        cx,
        tr(language, Text::UninstallTitle).into(),
        body,
        vec![cancel.clone(), confirm.danger()],
        Some(cancel),
    );
}

#[derive(Clone, IntoElement)]
struct UninstallBody {
    language: Language,
    running: usize,
    delete_data: Rc<Cell<bool>>,
}

impl RenderOnce for UninstallBody {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let language = self.language;
        let delete_data = self.delete_data.clone();
        div()
            .v_flex()
            .gap_3()
            .child(
                label("uninstall-body", tr(language, Text::UninstallConfirmBody))
                    .text_color(cx.theme().muted_foreground),
            )
            .when(self.running > 0, |this| {
                this.child(
                    label(
                        "uninstall-running",
                        tr_fmt(
                            language,
                            Text::UninstallRunningJobs,
                            &[&self.running.to_string()],
                        ),
                    )
                    .text_color(cx.theme().warning),
                )
            })
            .child(
                Checkbox::new("uninstall-delete-data")
                    .label(tr(language, Text::UninstallDeleteData))
                    .checked(self.delete_data.get())
                    .on_click(move |checked, window, _| {
                        delete_data.set(*checked);
                        window.refresh();
                    }),
            )
    }
}
