//! Lagoon colour values, the one place the app writes raw colours. The ramp comes from the
//! design skill's colour reference; the timeline roles follow the accepted mockup.

use super::Extra;
use gpui_kit::component::{ThemeConfig, ThemeConfigColors, ThemeMode};
use gpui_kit::{rgb, SharedString};
use std::rc::Rc;

/// One binding of the semantic roles, as `#rrggbb` (`scrim` also carries alpha).
struct Palette {
    background: &'static str,
    panel: &'static str,
    raised: &'static str,
    hover: &'static str,
    border: &'static str,
    text: &'static str,
    text_muted: &'static str,
    accent: &'static str,
    accent_hover: &'static str,
    accent_active: &'static str,
    on_accent: &'static str,
    scrim: &'static str,
    danger: &'static str,
    warning: &'static str,
    success: &'static str,
    info: &'static str,
}

const LIGHT: Palette = Palette {
    background: "#f7fbfb",
    panel: "#edf3f3",
    raised: "#ffffff",
    hover: "#dfe6e6",
    border: "#d2d9d9",
    text: "#151c1c",
    text_muted: "#4e5757",
    accent: "#007475",
    accent_hover: "#006869",
    accent_active: "#005b5c",
    on_accent: "#f8fdfd",
    // Alpha 0x91 is 0.57.
    scrim: "#02101091",
    danger: "#be2323",
    warning: "#825c00",
    success: "#00713e",
    info: "#2863ab",
};

const DARK: Palette = Palette {
    background: "#060f0f",
    panel: "#0f1818",
    raised: "#172221",
    hover: "#1f2c2b",
    border: "#293635",
    text: "#e5eded",
    text_muted: "#9ca7a7",
    accent: "#00cacb",
    accent_hover: "#4ddcdc",
    accent_active: "#00b5b5",
    on_accent: "#060f0f",
    // Alpha 0xb0 is 0.69.
    scrim: "#000303b0",
    danger: "#fb817a",
    warning: "#e7b643",
    success: "#5ccb89",
    info: "#7cb4fc",
};

/// The library theme `base` of one mode, repainted in Lagoon.
pub(super) fn theme(base: &ThemeConfig) -> Rc<ThemeConfig> {
    let mut theme = base.clone();
    let palette = if theme.mode.is_dark() {
        theme.name = "Lagoon Dark".into();
        &DARK
    } else {
        theme.name = "Lagoon Light".into();
        &LIGHT
    };
    theme.colors = colors(palette);
    Rc::new(theme)
}

/// Fields left unset are derived by the library from the ones set here.
fn colors(palette: &Palette) -> ThemeConfigColors {
    let set = |value: &'static str| Some(SharedString::from(value));
    let mut colors = ThemeConfigColors::default();

    colors.background = set(palette.background);
    colors.foreground = set(palette.text);
    colors.border = set(palette.border);
    colors.muted = set(palette.panel);
    colors.muted_foreground = set(palette.text_muted);
    colors.popover = set(palette.raised);
    colors.popover_foreground = set(palette.text);
    colors.sidebar = set(palette.panel);
    colors.title_bar = set(palette.panel);
    colors.tab_bar = set(palette.panel);

    // `accent` is the library's hover surface; the Lagoon accent is `primary`.
    colors.accent = set(palette.hover);
    colors.accent_foreground = set(palette.text);
    colors.secondary = set(palette.panel);
    colors.secondary_hover = set(palette.hover);
    colors.secondary_active = set(palette.border);
    colors.secondary_foreground = set(palette.text);

    colors.primary = set(palette.accent);
    colors.primary_hover = set(palette.accent_hover);
    colors.primary_active = set(palette.accent_active);
    colors.primary_foreground = set(palette.on_accent);
    colors.ring = set(palette.accent);
    colors.progress_bar = set(palette.accent);

    colors.scrollbar_thumb = set(palette.border);
    colors.scrollbar_thumb_hover = set(palette.text_muted);
    colors.overlay = set(palette.scrim);

    colors.danger = set(palette.danger);
    colors.warning = set(palette.warning);
    colors.success = set(palette.success);
    colors.info = set(palette.info);
    colors
}

/// The timeline track is dark in both themes, like the picture above it. The dark theme's
/// segment fill is too close to the track, so its edge carries the 3:1 against both the track
/// and the playhead; the light fill needs no edge of its own.
pub(super) fn extra(mode: ThemeMode) -> Extra {
    let [accent_soft, segment, segment_edge, playhead] = if mode.is_dark() {
        [0x023536, 0x1b4b4b, 0x006c6d, 0x00cacb]
    } else {
        [0xd5f2f1, 0xa8cac9, 0xa8cac9, 0x007475]
    };
    Extra {
        accent_soft: rgb(accent_soft).into(),
        timeline_track: rgb(0x071111).into(),
        timeline_segment: rgb(segment).into(),
        timeline_segment_edge: rgb(segment_edge).into(),
        timeline_playhead: rgb(playhead).into(),
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::theme::{apply, effective, extra, follow_system, install, lagoon};
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
    use gpui_kit::{Hsla, Rgba, TestAppContext};
    use vaio_core::settings::ThemePreference;

    #[test]
    fn system_without_a_readable_appearance_is_light() {
        assert_eq!(effective(ThemePreference::System, None), ThemeMode::Light);
    }

    #[test]
    fn system_follows_a_readable_appearance() {
        let system = ThemePreference::System;
        assert_eq!(effective(system, Some(true)), ThemeMode::Dark);
        assert_eq!(effective(system, Some(false)), ThemeMode::Light);
    }

    #[test]
    fn a_chosen_theme_ignores_the_system() {
        let light = effective(ThemePreference::Light, Some(true));
        let dark = effective(ThemePreference::Dark, Some(false));
        assert_eq!(light, ThemeMode::Light);
        assert_eq!(dark, ThemeMode::Dark);
    }

    #[gpui_kit::test]
    fn the_scrim_is_strong_enough_in_both_themes(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(cx);
            for (preference, minimum) in
                [(ThemePreference::Light, 0.5), (ThemePreference::Dark, 0.6)]
            {
                apply(preference, None, cx);
                let alpha = cx.theme().overlay.a;
                assert!(alpha >= minimum, "{preference:?} scrim is {alpha}");
            }
        });
    }

    #[gpui_kit::test]
    fn the_accent_replaces_the_library_primary_in_both_themes(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let preferences = [ThemePreference::Light, ThemePreference::Dark];
            // Both library values are read before `install` replaces the themes.
            let library = preferences.map(|preference| {
                Theme::change(effective(preference, None), None, cx);
                cx.theme().primary
            });
            install(cx);
            for (preference, library) in preferences.into_iter().zip(library) {
                apply(preference, None, cx);
                assert_ne!(cx.theme().primary, library, "{preference:?}");
                assert_eq!(cx.theme().ring, cx.theme().primary, "{preference:?}");
                assert_ne!(cx.theme().accent, cx.theme().primary, "{preference:?}");
            }
        });
    }

    #[gpui_kit::test]
    fn the_extra_roles_follow_the_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(cx);
            apply(ThemePreference::Light, None, cx);
            let light = extra(cx);
            apply(ThemePreference::Dark, None, cx);
            let dark = extra(cx);
            assert!(light.accent_soft.l > 0.5, "{light:?}");
            assert!(dark.accent_soft.l < 0.5, "{dark:?}");
            assert_ne!(light.timeline_playhead, dark.timeline_playhead);
        });
    }

    /// The test platform's system appearance is always light, so a dark theme on screen
    /// stands for one the system has just moved away from.
    #[gpui_kit::test]
    fn a_system_change_is_followed_only_by_the_system_preference(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(install);
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            for (preference, shown, expected) in [
                (ThemePreference::System, ThemeMode::Dark, ThemeMode::Light),
                (ThemePreference::Dark, ThemeMode::Light, ThemeMode::Light),
                (ThemePreference::Light, ThemeMode::Dark, ThemeMode::Dark),
            ] {
                Theme::change(shown, None, cx);
                follow_system(preference, window, cx);
                assert_eq!(cx.theme().mode, expected, "{preference:?}");
            }
        });
    }

    /// WCAG contrast ratio of two opaque colours.
    fn contrast(first: Hsla, second: Hsla) -> f32 {
        let luminance = |colour: Hsla| {
            let rgb = Rgba::from(colour);
            let [r, g, b] = [rgb.r, rgb.g, rgb.b].map(|channel| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (first, second) = (luminance(first), luminance(second));
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    #[test]
    fn every_timeline_pair_that_must_be_told_apart_reaches_three_to_one() {
        let mut failures = Vec::new();
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let roles = lagoon::extra(mode);
            let (track, segment) = (roles.timeline_track, roles.timeline_segment);
            let (edge, playhead) = (roles.timeline_segment_edge, roles.timeline_playhead);
            for (pair, first, second) in [
                ("segment edge on track", edge, track),
                ("playhead on track", playhead, track),
                ("playhead on segment", playhead, segment),
                ("playhead on segment edge", playhead, edge),
            ] {
                let ratio = contrast(first, second);
                if ratio < 3.0 {
                    failures.push(format!("{mode:?} {pair}: {ratio:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
