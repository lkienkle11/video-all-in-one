//! Time unit and theme preference controls for Settings.

use super::settings::{label, SettingsView};
use crate::{
    diagnostics::{diagnostics_text, last_audio, os_version, Diagnostics},
    state::AppState,
    ui::{
        theme,
        toast::{notify, ToastLevel},
    },
};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{button::Button, radio::Radio, ActiveTheme, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, AnyElement, App, ClipboardItem, Context, FocusHandle, IntoElement, Orientation, Role,
    ScrollHandle, Window,
};
use vaio_core::{
    domain::time::TimeUnit,
    i18n::{tr, Language, Text},
    settings::ThemePreference,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailedSetting {
    Language,
    TimeUnit,
    Theme,
    Other,
}

impl FailedSetting {
    pub(crate) fn text(self) -> Text {
        match self {
            Self::Language => Text::SettingsSaveFailed,
            Self::TimeUnit => Text::SettingsTimeUnitSaveFailed,
            Self::Theme => Text::SettingsThemeSaveFailed,
            Self::Other => Text::SettingsOtherSaveFailed,
        }
    }

    pub(crate) fn row_index(self) -> usize {
        match self {
            Self::Language | Self::Other => 1,
            Self::TimeUnit => 2,
            Self::Theme => 3,
        }
    }
}

const TIME_UNITS: [(TimeUnit, &str, Text); 2] = [
    (
        TimeUnit::Seconds,
        "settings-unit-seconds",
        Text::SettingsTimeUnitSeconds,
    ),
    (
        TimeUnit::Milliseconds,
        "settings-unit-ms",
        Text::SettingsTimeUnitMilliseconds,
    ),
];

const THEMES: [(ThemePreference, &str, Text); 3] = [
    (
        ThemePreference::System,
        "settings-theme-system",
        Text::SettingsThemeSystem,
    ),
    (
        ThemePreference::Light,
        "settings-theme-light",
        Text::SettingsThemeLight,
    ),
    (
        ThemePreference::Dark,
        "settings-theme-dark",
        Text::SettingsThemeDark,
    ),
];

/// Renders the smallest time unit radio group.
pub(crate) fn time_unit_section(
    language: Language,
    selected: TimeUnit,
    error: Option<Text>,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    radio_group(
        "settings-time-unit-group",
        "time-unit-label",
        tr(language, Text::SettingsTimeUnit),
        &TIME_UNITS,
        selected,
        language,
        error,
        |this, unit, _, cx| {
            this.choose_time_unit(unit, cx);
        },
        cx,
    )
}

/// Renders the theme preference radio group.
pub(crate) fn theme_section(
    language: Language,
    selected: ThemePreference,
    error: Option<Text>,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    radio_group(
        "settings-theme-group",
        "theme-label",
        tr(language, Text::SettingsTheme),
        &THEMES,
        selected,
        language,
        error,
        |this, preference, window, cx| {
            if this.choose_theme(preference, window, cx) {
                theme::apply(preference, Some(window), cx);
            }
        },
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
fn radio_group<T: Copy + PartialEq + 'static>(
    group_id: &'static str,
    label_id: &'static str,
    title: &'static str,
    options: &[(T, &'static str, Text)],
    selected: T,
    language: Language,
    error: Option<Text>,
    on_select: impl Fn(&mut SettingsView, T, &mut Window, &mut Context<SettingsView>) + Clone + 'static,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    let total = options.len();
    let radios: Vec<_> = options
        .iter()
        .enumerate()
        .map(|(ix, &(value, id, text))| {
            let on_select = on_select.clone();
            Radio::new(id)
                .label(tr(language, text))
                .checked(selected == value)
                .aria_position_in_set(ix + 1)
                .aria_size_of_set(total)
                .on_change(cx.listener(move |this, _, window, cx| {
                    on_select(this, value, window, cx);
                }))
        })
        .collect();
    radio_section(group_id, label_id, title, radios, language, error, cx)
}

/// Renders the language radio controls.
pub(crate) fn language_section(
    language: Language,
    error: Option<Text>,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(label(
            "language-label",
            tr(language, Text::SettingsLanguage),
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_4()
                .child(
                    Radio::new("settings-en")
                        .label(tr(language, Text::LanguageEnglish))
                        .checked(language == Language::English)
                        .on_change(cx.listener(|this, _, window, cx| {
                            this.choose_language(Language::English, window, cx);
                        })),
                )
                .child(
                    Radio::new("settings-vi")
                        .label(tr(language, Text::LanguageVietnamese))
                        .checked(language == Language::Vietnamese)
                        .on_change(cx.listener(|this, _, window, cx| {
                            this.choose_language(Language::Vietnamese, window, cx);
                        })),
                ),
        )
        .when_some(error, |this, text| {
            this.child(error_label(language, text, cx))
        })
}

/// Renders the inline settings save error label.
pub(crate) fn error_label(language: Language, text: Text, cx: &App) -> impl IntoElement {
    label("settings-error", tr(language, text)).text_color(cx.theme().danger)
}

/// Builds the top preference rows (title, language, time unit, theme, and any inline error).
pub(crate) fn preference_rows(
    language: Language,
    time_unit: TimeUnit,
    theme: ThemePreference,
    save_failed: Option<FailedSetting>,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> Vec<(Option<FocusHandle>, AnyElement)> {
    let error_for = |target: FailedSetting| {
        save_failed
            .filter(|failed| *failed == target)
            .map(FailedSetting::text)
    };
    let mut rows: Vec<(Option<FocusHandle>, AnyElement)> = vec![
        (
            None,
            label("settings-title", tr(language, Text::SettingsTitle))
                .text_xl()
                .font_semibold()
                .into_any_element(),
        ),
        focus_row(
            "settings-lang-row",
            language_section(language, error_for(FailedSetting::Language), cx),
            window,
            cx,
        ),
        focus_row(
            "settings-time-unit-row",
            time_unit_section(language, time_unit, error_for(FailedSetting::TimeUnit), cx),
            window,
            cx,
        ),
        focus_row(
            "settings-theme-row",
            theme_section(language, theme, error_for(FailedSetting::Theme), cx),
            window,
            cx,
        ),
    ];
    if save_failed == Some(FailedSetting::Other) {
        rows.insert(
            1,
            (
                None,
                error_label(language, FailedSetting::Other.text(), cx).into_any_element(),
            ),
        );
    }
    rows
}

/// Inserts an inline error row for non-section save failures and scrolls any new error into view.
pub(crate) fn apply_error_scroll(
    rows: &[(Option<FocusHandle>, AnyElement)],
    scroll: &ScrollHandle,
    last_focused: &mut Option<FocusHandle>,
    reveal_error: &mut bool,
    save_failed: Option<FailedSetting>,
    window: &Window,
    cx: &App,
) {
    scroll_focused_row(rows, scroll, last_focused, window, cx);
    if *reveal_error {
        *reveal_error = false;
        if let Some(failed) = save_failed {
            scroll.scroll_to_item(failed.row_index());
        }
    }
}

/// Renders the support diagnostics copy button.
pub(crate) fn diagnostics_button(
    language: Language,
    state: Option<gpui_kit::WeakEntity<AppState>>,
) -> impl IntoElement {
    Button::new("settings-copy-diagnostics")
        .label(tr(language, Text::SettingsCopyDiagnostics))
        .on_click(move |_, window, cx| {
            let state = state.as_ref().and_then(|state| state.upgrade());
            let source = state.as_ref().and_then(|s| s.read(cx).support_source());
            let failure = state.as_ref().and_then(|s| s.read(cx).latest_failure());
            let audio = last_audio();
            let version = cx.background_executor().spawn(async {
                static OS_VERSION: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
                OS_VERSION.get_or_init(os_version).clone()
            });
            window
                .spawn(cx, async move |cx| {
                    let text = diagnostics_text(&Diagnostics {
                        version: env!("CARGO_PKG_VERSION"),
                        os: std::env::consts::OS,
                        os_version: version.await,
                        arch: std::env::consts::ARCH,
                        source,
                        audio: audio.as_ref(),
                        failure,
                    });
                    let _ = cx.update(|window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        notify(
                            window,
                            cx,
                            ToastLevel::Success,
                            tr(language, Text::SettingsDiagnosticsCopied),
                        );
                    });
                })
                .detach();
        })
}

/// Wraps a focusable row in a non-tab-stop focus scope so Tab can scroll it into view.
pub(crate) fn focus_row(
    id: &'static str,
    child: impl IntoElement,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> (Option<FocusHandle>, AnyElement) {
    let focus = window
        .use_keyed_state(id, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    (
        Some(focus.clone()),
        div()
            .py_0p5()
            .track_focus(&focus)
            .child(child)
            .into_any_element(),
    )
}

/// Scrolls the newly focused row into view without overriding manual scrolling.
pub(crate) fn scroll_focused_row(
    rows: &[(Option<FocusHandle>, AnyElement)],
    scroll: &ScrollHandle,
    last_focused: &mut Option<FocusHandle>,
    window: &Window,
    cx: &gpui_kit::App,
) {
    if let Some(ix) = rows.iter().position(|(focus, _)| {
        focus
            .as_ref()
            .is_some_and(|handle| handle.contains_focused(window, cx))
    }) {
        if !last_focused
            .as_ref()
            .is_some_and(|prev| prev.is_focused(window))
        {
            scroll.scroll_to_item(ix);
            *last_focused = window.focused(cx);
        }
    } else {
        *last_focused = None;
    }
}

fn radio_section(
    group_id: &'static str,
    label_id: &'static str,
    title: &'static str,
    radios: impl IntoIterator<Item = Radio>,
    language: Language,
    error: Option<Text>,
    cx: &App,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(label(label_id, title))
        .child(
            div()
                .id(group_id)
                .test_support()
                .role(Role::RadioGroup)
                .aria_label(title)
                .aria_orientation(Orientation::Horizontal)
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_4()
                .children(radios),
        )
        .when_some(error, |this, text| {
            this.child(error_label(language, text, cx))
        })
}
