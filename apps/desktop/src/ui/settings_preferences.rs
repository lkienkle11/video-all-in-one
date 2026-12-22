//! Time unit and theme preference controls for Settings.

use super::{
    modal::{grouped_list, grouped_row, segmented_track, style_segmented_radio},
    settings::{label, SettingsView},
};
use crate::{
    diagnostics::{diagnostics_text, last_audio, os_version, Diagnostics},
    state::AppState,
    ui::{
        theme,
        toast::{notify, ToastLevel},
    },
};
use gpui_kit::base::{Radio, TestSupportExt};
use gpui_kit::component::{button::Button, ActiveTheme, StyledExt};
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
        let _ = self;
        1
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

const LANGUAGES: [(Language, &str, Text); 2] = [
    (Language::English, "settings-en", Text::LanguageEnglish),
    (
        Language::Vietnamese,
        "settings-vi",
        Text::LanguageVietnamese,
    ),
];

/// Renders one segmented radio option inside a pill track.
#[allow(clippy::too_many_arguments)]
fn segmented_option<T: Copy + PartialEq + 'static>(
    id: &'static str,
    text: &'static str,
    value: T,
    selected: T,
    position: Option<(usize, usize)>,
    on_select: impl Fn(&mut SettingsView, T, &mut Window, &mut Context<SettingsView>) + 'static,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> Radio {
    let active = selected == value;
    let focus = window
        .use_keyed_state(id, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let focused = focus.is_focused(window);
    let radio = Radio::new(id)
        .checked(active)
        .track_focus(&focus)
        .accessibility_label(text)
        .when_some(position, |radio, (pos, total)| {
            radio.set_position(pos, total)
        });
    style_segmented_radio(radio, active, focused, cx)
        .on_change({
            let listener = cx.listener(move |this, _, window, cx| {
                on_select(this, value, window, cx);
            });
            move |_, event, window, cx| listener(event, window, cx)
        })
        .child(text)
}

fn pref_row(
    label_id: &'static str,
    title: &'static str,
    control: impl IntoElement,
    error: Option<Text>,
    language: Language,
    divider: bool,
    cx: &App,
) -> impl IntoElement {
    let err = error.map(|text| error_label(language, text, cx).into_any_element());
    let title = label(label_id, title)
        .min_w_0()
        .text_color(cx.theme().muted_foreground);
    grouped_row(title, control, err, divider, cx)
}

/// Renders the inline settings save error label.
pub(crate) fn error_label(language: Language, text: Text, cx: &App) -> impl IntoElement {
    label("settings-error", tr(language, text))
        .text_xs()
        .text_color(cx.theme().danger)
}

/// Builds the top preference rows (title, grouped preferences list, and any inline error).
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
    let lang_items: Vec<_> = LANGUAGES
        .iter()
        .map(|&(value, id, text)| {
            segmented_option(
                id,
                tr(language, text),
                value,
                language,
                None,
                |this, chosen, window, cx| {
                    this.choose_language(chosen, window, cx);
                },
                window,
                cx,
            )
        })
        .collect();
    let unit_items: Vec<_> = TIME_UNITS
        .iter()
        .enumerate()
        .map(|(ix, &(value, id, text))| {
            segmented_option(
                id,
                tr(language, text),
                value,
                time_unit,
                Some((ix + 1, TIME_UNITS.len())),
                |this, unit, _, cx| {
                    this.choose_time_unit(unit, cx);
                },
                window,
                cx,
            )
        })
        .collect();
    let theme_items: Vec<_> = THEMES
        .iter()
        .enumerate()
        .map(|(ix, &(value, id, text))| {
            segmented_option(
                id,
                tr(language, text),
                value,
                theme,
                Some((ix + 1, THEMES.len())),
                |this, preference, window, cx| {
                    if this.choose_theme(preference, window, cx) {
                        theme::apply(preference, Some(window), cx);
                    }
                },
                window,
                cx,
            )
        })
        .collect();
    let grouped = grouped_list(cx)
        .child(pref_row(
            "language-label",
            tr(language, Text::SettingsLanguage),
            segmented_track(lang_items, cx),
            error_for(FailedSetting::Language),
            language,
            true,
            cx,
        ))
        .child(pref_row(
            "time-unit-label",
            tr(language, Text::SettingsTimeUnit),
            segmented_track(unit_items, cx)
                .id("settings-time-unit-group")
                .test_support()
                .role(Role::RadioGroup)
                .aria_label(tr(language, Text::SettingsTimeUnit))
                .aria_orientation(Orientation::Horizontal),
            error_for(FailedSetting::TimeUnit),
            language,
            true,
            cx,
        ))
        .child(pref_row(
            "theme-label",
            tr(language, Text::SettingsTheme),
            segmented_track(theme_items, cx)
                .id("settings-theme-group")
                .test_support()
                .role(Role::RadioGroup)
                .aria_label(tr(language, Text::SettingsTheme))
                .aria_orientation(Orientation::Horizontal),
            error_for(FailedSetting::Theme),
            language,
            false,
            cx,
        ));
    let mut rows: Vec<(Option<FocusHandle>, AnyElement)> = vec![
        (
            None,
            label("settings-title", tr(language, Text::SettingsTitle))
                .text_xl()
                .font_semibold()
                .into_any_element(),
        ),
        focus_row("settings-pref-group-row", grouped, window, cx),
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
        .outline()
        .w_full()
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
