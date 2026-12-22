//! Language and update settings.

use crate::ui::settings_preferences::{
    apply_error_scroll, diagnostics_button, focus_row, preference_rows, FailedSetting,
};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{button::Button, scroll::ScrollableElement as _, ActiveTheme};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, App, Context, FocusHandle, IntoElement, Render, ScrollHandle, SharedString, Window,
};
use std::rc::Rc;
use vaio_core::{
    domain::time::TimeUnit,
    i18n::{tr, tr_fmt, Language, Text},
    settings::{Settings, ThemePreference},
    update::UpdateState,
};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateCommand {
    Check,
    Download,
    Install,
    Later,
}

type UpdateCallback = Rc<dyn Fn(UpdateCommand, &mut Window, &mut App)>;
/// Opens the uninstall confirmation; set only by the real app.
pub(crate) type UninstallHandler = Rc<dyn Fn(Language, &mut Window, &mut App)>;

pub struct SettingsView {
    pub(crate) store: SettingsStore,
    settings: Settings,
    channel: Channel,
    state: UpdateState,
    callback: UpdateCallback,
    save_failed: Option<FailedSetting>,
    reveal_error: bool,
    updates_unavailable: bool,
    update_waiting: bool,
    uninstall: Option<UninstallHandler>,
    pub(crate) diagnostics_state: Option<gpui_kit::WeakEntity<crate::state::AppState>>,
    scroll: ScrollHandle,
    last_focused: Option<FocusHandle>,
}
impl SettingsView {
    /// Creates a view of caller-supplied update state. No update I/O is started.
    pub fn new(
        store: SettingsStore,
        channel: Channel,
        state: UpdateState,
        callback: impl Fn(UpdateCommand, &mut Window, &mut App) + 'static,
        _cx: &mut Context<Self>,
    ) -> Self {
        let settings = store.read();
        Self {
            store,
            settings,
            channel,
            state,
            callback: Rc::new(callback),
            save_failed: None,
            reveal_error: false,
            updates_unavailable: false,
            update_waiting: false,
            uninstall: None,
            diagnostics_state: None,
            scroll: ScrollHandle::new(),
            last_focused: None,
        }
    }
    /// Shows the Uninstall button; without a handler the section is hidden.
    pub(crate) fn set_uninstall(&mut self, handler: UninstallHandler, cx: &mut Context<Self>) {
        self.uninstall = Some(handler);
        cx.notify();
    }
    pub fn set_update_state(&mut self, state: UpdateState, cx: &mut Context<Self>) {
        self.state = state;
        self.updates_unavailable = false;
        cx.notify();
    }
    pub(crate) fn set_update_waiting(&mut self, waiting: bool, cx: &mut Context<Self>) {
        self.update_waiting = waiting;
        cx.notify();
    }
    /// This build cannot update (no public key or manifest URL): say so instead of a state.
    pub fn set_updates_unavailable(&mut self, cx: &mut Context<Self>) {
        self.updates_unavailable = true;
        cx.notify();
    }
    pub(crate) fn needs_language_choice(&self) -> bool {
        self.settings.needs_language_choice()
    }
    pub(crate) fn language(&self) -> Language {
        self.settings.language.unwrap_or(Language::English)
    }
    pub(crate) fn data_dir(&self) -> Option<&std::path::Path> {
        self.store.dir()
    }
    /// The folder the user chose for FFmpeg and FFprobe.
    pub(crate) fn tool_dir(&self) -> Option<&std::path::Path> {
        self.settings.tool_dir.as_deref()
    }
    /// The smallest unit times are shown and typed in.
    pub fn time_unit(&self) -> TimeUnit {
        self.settings.time_unit
    }
    /// The UI appearance theme preference.
    pub fn theme(&self) -> ThemePreference {
        self.settings.theme
    }
    pub(crate) fn save_failed(&self) -> bool {
        self.save_failed.is_some()
    }

    fn save_settings(
        &mut self,
        setting: FailedSetting,
        settings: Settings,
        cx: &mut Context<Self>,
    ) -> bool {
        let failed = self.store.save(&settings).is_err();
        if failed {
            self.save_failed = Some(setting);
            self.reveal_error = true;
        } else {
            self.save_failed = None;
            self.reveal_error = false;
            self.settings = settings;
        }
        cx.notify();
        !failed
    }

    pub(crate) fn choose_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let saved = self.save_settings(
            FailedSetting::Language,
            Settings {
                language: Some(language),
                ..self.settings.clone()
            },
            cx,
        );
        if saved {
            window.set_window_title(tr(language, Text::AppTitle));
        }
        saved
    }

    /// Saves the time unit preference; keeps the previous unit when saving fails.
    pub fn choose_time_unit(&mut self, unit: TimeUnit, cx: &mut Context<Self>) -> bool {
        self.save_settings(
            FailedSetting::TimeUnit,
            Settings {
                time_unit: unit,
                ..self.settings.clone()
            },
            cx,
        )
    }

    /// Saves the theme preference; keeps the previous preference when saving fails.
    pub fn choose_theme(
        &mut self,
        theme: ThemePreference,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.save_settings(
            FailedSetting::Theme,
            Settings {
                theme,
                ..self.settings.clone()
            },
            cx,
        )
    }

    /// Remembers the tool folder; the settings in memory change only when the file was written.
    pub(crate) fn set_tool_dir(&mut self, dir: std::path::PathBuf, cx: &mut Context<Self>) {
        self.save_settings(
            FailedSetting::Other,
            Settings {
                tool_dir: Some(dir),
                ..self.settings.clone()
            },
            cx,
        );
    }

    fn update_section(&self, language: Language) -> impl IntoElement {
        let (status, action) = match &self.state {
            UpdateState::Idle => (
                String::new(),
                Some((Text::UpdateCheck, UpdateCommand::Check)),
            ),
            UpdateState::Checking => (tr(language, Text::UpdateChecking).to_owned(), None),
            UpdateState::UpToDate => (
                tr(language, Text::UpdateUpToDate).to_owned(),
                Some((Text::UpdateCheck, UpdateCommand::Check)),
            ),
            UpdateState::Available(update) => (
                tr_fmt(
                    language,
                    Text::UpdateAvailable,
                    &[&update.version.to_string(), &megabytes(update.size)],
                ),
                Some((Text::UpdateDownload, UpdateCommand::Download)),
            ),
            UpdateState::Downloading {
                done,
                total: Some(total),
            } => (
                tr_fmt(
                    language,
                    Text::UpdateDownloading,
                    &[&megabytes(*done), &megabytes(*total)],
                ),
                None,
            ),
            UpdateState::Downloading { done, total: None } => (
                tr_fmt(
                    language,
                    Text::UpdateDownloadingUnknown,
                    &[&megabytes(*done)],
                ),
                None,
            ),
            UpdateState::Ready(_) => (
                tr(language, Text::UpdateReady).to_owned(),
                Some((Text::UpdateInstall, UpdateCommand::Install)),
            ),
            UpdateState::InstallFailed { .. } => (
                tr(language, Text::UpdateInstallFailed).to_owned(),
                Some((Text::UpdateRetry, UpdateCommand::Install)),
            ),
            UpdateState::Installed => (tr(language, Text::UpdateInstalled).to_owned(), None),
            UpdateState::Failed(_) => (
                tr(language, Text::UpdateFailed).to_owned(),
                Some((Text::UpdateRetry, UpdateCommand::Check)),
            ),
        };
        let (status, action) = if self.update_waiting {
            (
                tr(language, Text::UpdateWaitingForJobs).to_owned(),
                Some((Text::UpdateLater, UpdateCommand::Later)),
            )
        } else {
            (status, action)
        };
        let status = if self.updates_unavailable {
            tr(language, Text::UpdateNotSetUp).to_owned()
        } else {
            status
        };
        let callback = self.callback.clone();
        div()
            .id("updates")
            .test_support()
            .flex()
            .flex_col()
            .gap_3()
            .child(label("updates-title", tr(language, Text::SettingsUpdates)))
            .when(!status.is_empty(), |this| {
                this.child(label("update-state", status))
            })
            .when_some(action, |this, (text, command)| {
                this.child(
                    Button::new("update-action")
                        .label(tr(language, text))
                        .on_click(move |_, window, cx| callback(command, window, cx)),
                )
            })
    }
}
impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.language();
        let rem = window.rem_size();
        // Keep SettingsView's scroll viewport within the enclosing Dialog body so this view owns scrolling and can reveal focused controls.
        let max_h = (window.viewport_size().height
            - cx.theme().spacing_tokens().lg * 2.
            - px(52.)
            - rem * 4.)
            .max(rem * 8.);
        let mut rows = preference_rows(
            language,
            self.time_unit(),
            self.theme(),
            self.save_failed,
            window,
            cx,
        );
        rows.push((
            None,
            label(
                "version",
                tr_fmt(
                    language,
                    Text::SettingsVersion,
                    &[env!("CARGO_PKG_VERSION")],
                ),
            )
            .into_any_element(),
        ));
        if self.channel.updates_enabled() {
            rows.push(focus_row(
                "settings-updates-row",
                self.update_section(language),
                window,
                cx,
            ));
        }
        if let Some(uninstall) = self.uninstall.clone() {
            rows.push(focus_row(
                "settings-uninstall-row",
                Button::new("settings-uninstall")
                    .label(tr(language, Text::UninstallButton))
                    .on_click(move |_, window, cx| uninstall(language, window, cx)),
                window,
                cx,
            ));
        }
        rows.push(focus_row(
            "settings-diagnostics-row",
            diagnostics_button(language, self.diagnostics_state.clone()),
            window,
            cx,
        ));
        let history_focus = window
            .use_keyed_state("settings-release-history-focus", cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let focus_on_open = history_focus.clone();
        rows.push(focus_row(
            "settings-release-history-row",
            Button::new("settings-release-history")
                .label(tr(language, Text::SettingsReleaseHistory))
                .track_focus(&history_focus)
                .on_click(move |_, window, cx| {
                    focus_on_open.focus(window, cx);
                    super::release_history::open(language, window, cx);
                }),
            window,
            cx,
        ));
        apply_error_scroll(
            &rows,
            &self.scroll,
            &mut self.last_focused,
            &mut self.reveal_error,
            self.save_failed,
            window,
            cx,
        );
        div()
            .relative()
            .w_full()
            .max_h(max_h)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("settings-scroll")
                    .test_support()
                    .w_full()
                    .max_h(max_h)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .p_4()
                    .gap_3()
                    .children(rows.into_iter().map(|(_, row)| row)),
            )
            .vertical_scrollbar(&self.scroll)
    }
}

pub(crate) fn label(id: &'static str, text: impl Into<SharedString>) -> impl IntoElement + Styled {
    let text = text.into();
    div()
        .id(id)
        .test_support()
        .aria_label(text.clone())
        .child(text)
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.)
}
