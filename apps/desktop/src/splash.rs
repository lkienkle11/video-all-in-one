//! The small window shown while the app starts.
//!
//! It runs inside the app, so it can only cover the time after the program has started (the
//! app data is opened while it is on screen; see `begin_startup`). It stays
//! visible for at least `SPLASH_MIN_VISIBLE` so that it never looks like a flash (owner decision,
//! 2026-11-29); when start-up takes longer, it closes as soon as the main window is open.

use crate::{
    app::AppView,
    ui::{settings::label, theme},
};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div, img,
    prelude::*,
    px, size, AnyWindowHandle, App, Bounds, Context, Image, ImageFormat, IntoElement, Render,
    Window, WindowBounds, WindowKind, WindowOptions,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use vaio_core::i18n::{tr, tr_fmt, Language, Text};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};

/// The shortest time the splash stays on screen.
pub const SPLASH_MIN_VISIBLE: Duration = Duration::from_secs(1);

const WIDTH_PX: f32 = 420.0;
const HEIGHT_PX: f32 = 240.0;

const PRODUCTION_ICON: &[u8] =
    include_bytes!("../../../assets/icons/generated/production/icon.png");
const DEVELOPMENT_ICON: &[u8] =
    include_bytes!("../../../assets/icons/generated/development/icon.png");

/// How much longer the splash must stay when it has been visible for `visible_for`.
pub fn remaining_wait(visible_for: Duration) -> Duration {
    SPLASH_MIN_VISIBLE.saturating_sub(visible_for)
}

/// No title bar, not resizable or minimizable, above other windows.
pub fn splash_options(bounds: Bounds<gpui_kit::Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        ..Default::default()
    }
}

/// Opens the splash in the middle of the screen. `language` is the saved one; without it the
/// splash is English (the language question has not been answered yet).
pub fn open_splash(
    cx: &mut App,
    channel: Channel,
    language: Option<Language>,
) -> Option<AnyWindowHandle> {
    let language = language.unwrap_or(Language::English);
    let bounds = Bounds::centered(None, size(px(WIDTH_PX), px(HEIGHT_PX)), cx);
    match gpui_kit::open_window(splash_options(bounds), cx, move |_, cx| {
        cx.new(|_| SplashView::new(channel, language))
    }) {
        Ok((window, _)) => Some(window),
        Err(error) => {
            eprintln!("Failed to open the splash window: {error:#}");
            None
        }
    }
}

/// Start-up in the right order: the splash opens first, `work` (opening the app data) runs on its
/// own thread so the splash can paint, and `ready` runs on the interface thread when `work` is
/// done. `ready` receives the splash and the moment it was shown, to pass to
/// `close_after_minimum` once the main window is open.
pub fn begin_startup<T: Send + 'static>(
    cx: &mut App,
    channel: Channel,
    language: Option<Language>,
    work: impl FnOnce() -> T + Send + 'static,
    ready: impl FnOnce(&mut App, T, Option<AnyWindowHandle>, Instant) + 'static,
) {
    apply_stored_theme(&AppView::settings_store(channel), cx);
    let splash = open_splash(cx, channel, language);
    let shown = Instant::now();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    cx.spawn(async move |cx| match receiver.await {
        Ok(value) => {
            cx.update(|cx| ready(cx, value, splash, shown));
        }
        Err(_) => {
            eprintln!("The start-up work stopped without a result");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Closes `splash` once it has been visible for the minimum time; `visible_for` is how long it
/// has been visible already.
pub fn close_after_minimum(cx: &mut App, splash: AnyWindowHandle, visible_for: Duration) {
    let timer = cx.background_executor().timer(remaining_wait(visible_for));
    cx.spawn(async move |cx| {
        timer.await;
        let _ = cx.update(|cx| splash.update(cx, |_, window, _| window.remove_window()));
    })
    .detach();
}

struct SplashView {
    icon: Arc<Image>,
    title: &'static str,
    version: String,
    status: &'static str,
}

impl SplashView {
    fn new(channel: Channel, language: Language) -> Self {
        let bytes = match channel {
            Channel::Production => PRODUCTION_ICON,
            Channel::Development => DEVELOPMENT_ICON,
        };
        Self {
            icon: Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())),
            title: channel.app_name(),
            version: tr_fmt(
                language,
                Text::SettingsVersion,
                &[env!("CARGO_PKG_VERSION")],
            ),
            status: tr(language, Text::SplashStarting),
        }
    }
}

impl Render for SplashView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .v_flex()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_1()
            .border_color(cx.theme().border)
            .child(img(self.icon.clone()).size(px(96.)))
            .child(label("splash-title", self.title).text_xl().font_semibold())
            .child(label("splash-version", self.version.clone()))
            .child(label("splash-status", self.status).text_color(cx.theme().muted_foreground))
    }
}

/// Dresses the app in the saved theme before the first window opens, so the main window does not
/// change colour after the splash.
fn apply_stored_theme(store: &SettingsStore, cx: &mut App) {
    theme::install(cx);
    theme::apply(store.read().theme, None, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[gpui_kit::test]
    fn the_splash_wears_the_stored_theme(cx: &mut gpui_kit::TestAppContext) {
        use vaio_core::settings::{Settings, ThemePreference};
        let dir = std::env::temp_dir().join(format!("vaio-splash-theme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SettingsStore::new(&dir);
        store
            .save(&Settings {
                theme: ThemePreference::Dark,
                ..Default::default()
            })
            .unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            apply_stored_theme(&store, cx);
            assert!(cx.theme().is_dark());
            assert!(cx.theme().overlay.a >= 0.6);
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fast_start_waits_for_the_rest_of_the_second() {
        assert_eq!(
            remaining_wait(Duration::from_millis(300)),
            Duration::from_millis(700)
        );
    }

    #[test]
    fn slow_start_adds_no_wait() {
        assert_eq!(remaining_wait(Duration::from_secs(2)), Duration::ZERO);
    }

    #[test]
    fn exactly_one_second_adds_no_wait() {
        assert_eq!(remaining_wait(SPLASH_MIN_VISIBLE), Duration::ZERO);
    }

    #[test]
    fn the_minimum_is_one_second() {
        assert_eq!(SPLASH_MIN_VISIBLE, Duration::from_secs(1));
    }
}
