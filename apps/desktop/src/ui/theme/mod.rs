//! The app's appearance: the Lagoon themes and which of the two is shown.

mod lagoon;

use gpui_kit::component::{ActiveTheme, Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Hsla, Window};
use vaio_core::settings::ThemePreference;

/// Colour roles the app needs that the component theme has no field for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extra {
    pub accent_soft: Hsla,
    pub timeline_track: Hsla,
    pub timeline_segment: Hsla,
    /// The segment's outline; it is what separates a segment from the track.
    pub timeline_segment_edge: Hsla,
    pub timeline_playhead: Hsla,
}

/// Registers the Lagoon themes in place of the library's and follows the system appearance
/// until a preference is applied. Call it after `gpui_kit::init`.
pub fn install(cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let light = lagoon::theme(registry.default_light_theme());
    let dark = lagoon::theme(registry.default_dark_theme());
    let theme = Theme::global_mut(cx);
    theme.light_theme = light;
    theme.dark_theme = dark;
    apply(ThemePreference::System, None, cx);
}

/// Shows the theme `preference` asks for in every window. Without a `window` the system
/// appearance is read from the application.
pub fn apply(preference: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    let appearance = window
        .as_ref()
        .map(|window| window.appearance())
        .unwrap_or_else(|| cx.window_appearance());
    let system_is_dark = ThemeMode::from(appearance).is_dark();
    Theme::change(effective(preference, Some(system_is_dark)), window, cx);
}

/// Call it when the system appearance changes; a chosen light or dark theme stays.
pub fn follow_system(preference: ThemePreference, window: &mut Window, cx: &mut App) {
    if preference == ThemePreference::System {
        apply(preference, Some(window), cx);
    }
}

/// The mode to show; a system appearance that cannot be read means light.
pub fn effective(preference: ThemePreference, system_is_dark: Option<bool>) -> ThemeMode {
    match preference {
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
        ThemePreference::System if system_is_dark == Some(true) => ThemeMode::Dark,
        ThemePreference::System => ThemeMode::Light,
    }
}

/// The app's own colour roles in the theme now shown.
pub fn extra(cx: &App) -> Extra {
    lagoon::extra(cx.theme().mode)
}
