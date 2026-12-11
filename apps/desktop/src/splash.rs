//! The small window shown while the app starts.
//!
//! It runs inside the app, so it can only cover the time after the program has started. It is
//! alone on screen for at least `SPLASH_MIN_VISIBLE`, counted from its first frame, so that it
//! never looks like a flash (owner decision, 2026-11-29). The main window is created only after
//! that and once the app data is open, and the splash goes as the main window appears.

use crate::{
    app::AppView,
    ui::{settings::label, theme},
};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div, img,
    prelude::*,
    px, rgb, size, AnyWindowHandle, App, Bounds, Context, Entity, Global, Image, ImageFormat,
    IntoElement, Render, TestSupportExt, Window, WindowBounds, WindowKind, WindowOptions,
};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};
use vaio_core::i18n::{tr, tr_fmt, Language, Text};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};

/// The shortest time the splash stays on screen.
pub const SPLASH_MIN_VISIBLE: Duration = Duration::from_secs(1);
/// After this long on screen the splash says that the start is slow.
pub const SPLASH_SLOW_HINT: Duration = Duration::from_secs(3);
/// How long a window may take to report its first frame before start-up goes on without it.
pub const SPLASH_FRAME_TIMEOUT: Duration = Duration::from_secs(3);

const WIDTH_PX: f32 = 420.0;
const HEIGHT_PX: f32 = 240.0;

const PRODUCTION_ICON: &[u8] =
    include_bytes!("../../../assets/icons/generated/production/icon.png");
const DEVELOPMENT_ICON: &[u8] =
    include_bytes!("../../../assets/icons/generated/development/icon.png");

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
    open_view(cx, channel, language).map(|(window, _)| window)
}

fn open_view(
    cx: &mut App,
    channel: Channel,
    language: Option<Language>,
) -> Option<(AnyWindowHandle, Entity<SplashView>)> {
    let language = language.unwrap_or(Language::English);
    let bounds = Bounds::centered(None, size(px(WIDTH_PX), px(HEIGHT_PX)), cx);
    let mut view = None;
    let opened = gpui_kit::open_window(splash_options(bounds), cx, |_, cx| {
        let splash = cx.new(|_| SplashView::new(channel, language));
        view = Some(splash.clone());
        splash
    });
    match opened {
        Ok((window, _)) => {
            log_window(cx, "splash", window);
            view.map(|view| (window, view))
        }
        Err(error) => {
            eprintln!("Failed to open the splash window: {error:#}");
            None
        }
    }
}

/// The line the app prints when a window is created (not when a frame is confirmed), so that a
/// window check that records nothing shows whether the window existed and where.
pub fn window_log_line(name: &str, bounds: Bounds<gpui_kit::Pixels>) -> String {
    format!(
        "INFO window {name} created: size {}x{} at {},{}",
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
    )
}

/// The line the app prints when start-up goes on after waiting `waited` for the first frame of a
/// window: `by_frame` tells whether the frame or the timeout released it.
pub fn first_frame_log_line(name: &str, waited: Duration, by_frame: bool) -> String {
    let millis = waited.as_millis();
    if by_frame {
        format!("INFO window {name} first frame after {millis} ms")
    } else {
        format!("WARN window {name} showed no frame after {millis} ms, starting anyway")
    }
}

/// Writes `line`; a diagnostic must never stop a start, so a closed pipe is ignored.
pub fn write_log(out: &mut impl std::io::Write, line: &str) {
    let _ = writeln!(out, "{line}");
}

/// Prints `window_log_line` for `window`, with the bounds it reports now.
fn log_window(cx: &mut App, name: &str, window: AnyWindowHandle) {
    let _ = window.update(cx, |_, window, _| {
        write_log(
            &mut std::io::stderr(),
            &window_log_line(name, window.bounds()),
        );
    });
}

/// The value of `VAIO_SPLASH_DELAY_MS`: a slower start for the window checks, in debug builds.
pub fn debug_delay(value: Option<&str>) -> Duration {
    value
        .filter(|_| cfg!(debug_assertions))
        .and_then(|value| value.parse().ok())
        .map_or(Duration::ZERO, Duration::from_millis)
}

struct WindowMarkers;

impl Global for WindowMarkers {}

/// `VAIO_WINDOW_MARKERS=1` in a debug build paints a coloured square in the splash and in the
/// main window, so that a screen recording can tell them apart.
pub fn enable_window_markers(cx: &mut App, value: Option<&str>) {
    if cfg!(debug_assertions) && value == Some("1") {
        cx.set_global(WindowMarkers);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Marker {
    Splash,
    Main,
}

/// The square of `marker`, when markers are on. The colours are fixed on purpose: the frame
/// check looks for exactly these, whatever the theme.
pub(crate) fn window_marker(cx: &App, marker: Marker) -> Option<impl IntoElement> {
    let colour = match marker {
        Marker::Splash => 0xff00ff,
        Marker::Main => 0x00ff00,
    };
    cx.has_global::<WindowMarkers>().then(|| {
        div()
            .id("window-marker")
            .test_support()
            .absolute()
            .top_0()
            .left_0()
            .size(px(24.))
            .bg(rgb(colour))
    })
}

/// Start-up in the right order: the splash opens first and `work` (opening the app data) runs on
/// its own thread so the splash can paint. After the work is done and the splash has had its
/// time, `open_main` takes over, or `on_error` once the splash is gone.
pub fn begin_startup<T: Send + 'static, E: Send + 'static>(
    cx: &mut App,
    channel: Channel,
    language: Option<Language>,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
    open_main: impl FnOnce(&mut App, T) -> Option<AnyWindowHandle> + 'static,
    on_error: impl FnOnce(&mut App, E) + 'static,
) {
    apply_stored_theme(&AppView::settings_store(channel), cx);
    let opened = open_view(cx, channel, language);
    let splash = opened.as_ref().map(|(window, _)| *window);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    let painted = move |cx: &mut App| {
        let minimum = match opened {
            Some((_, view)) => {
                show_hint_later(cx, view);
                SPLASH_MIN_VISIBLE
            }
            None => Duration::ZERO,
        };
        let hold = cx.background_executor().timer(minimum);
        cx.spawn(async move |cx| {
            hold.await;
            let result = receiver.await;
            cx.update(|cx| match result {
                Ok(Ok(value)) => take_over(cx, splash, |cx| open_main(cx, value)),
                Ok(Err(error)) => {
                    remove(cx, splash);
                    on_error(cx, error);
                }
                Err(_) => {
                    eprintln!("The start-up work stopped without a result");
                    remove(cx, splash);
                    cx.quit();
                }
            });
        })
        .detach();
    };
    match splash {
        Some(splash) => once_shown(cx, "splash", splash, painted),
        None => painted(cx),
    }
}

/// The splash goes and the visible main window opens in the same update. A window cannot be
/// opened hidden and shown at its first frame on any system: on macOS and Windows the frame
/// callback of a hidden window never fires (measured in CI), and on X11 gpui ignores
/// `WindowParams::show` and maps the window at once, so it would appear beside the splash.
fn take_over(
    cx: &mut App,
    splash: Option<AnyWindowHandle>,
    open_main: impl FnOnce(&mut App) -> Option<AnyWindowHandle>,
) {
    remove(cx, splash);
    match open_main(cx) {
        Some(main) => log_window(cx, "main", main),
        None => cx.quit(),
    }
}

/// Runs `then` once: when `window` has shown a frame, or after `SPLASH_FRAME_TIMEOUT` when it
/// reports none, so that a silent splash never stops the start. It logs which of the two it was.
fn once_shown(
    cx: &mut App,
    name: &'static str,
    window: AnyWindowHandle,
    then: impl FnOnce(&mut App) + 'static,
) {
    let then: Box<dyn FnOnce(&mut App)> = Box::new(then);
    let then = Rc::new(Cell::new(Some(then)));
    let started = cx.background_executor().now();
    let run = move |cx: &mut App, by_frame: bool| {
        if let Some(then) = then.take() {
            let waited = cx.background_executor().now().duration_since(started);
            write_log(
                &mut std::io::stderr(),
                &first_frame_log_line(name, waited, by_frame),
            );
            then(cx);
        }
    };
    let by_frame = run.clone();
    // A next-frame callback runs before its tick presents, so only the second one means shown.
    let _ = window.update(cx, |_, window, _| {
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |_, cx| cx.defer(move |cx| by_frame(cx, true)));
        });
    });
    let timeout = cx.background_executor().timer(SPLASH_FRAME_TIMEOUT);
    cx.spawn(async move |cx| {
        timeout.await;
        cx.update(|cx| run(cx, false));
    })
    .detach();
}

fn show_hint_later(cx: &mut App, view: Entity<SplashView>) {
    let view = view.downgrade();
    let timer = cx.background_executor().timer(SPLASH_SLOW_HINT);
    cx.spawn(async move |cx| {
        timer.await;
        // The splash is usually gone by now.
        let _ = view.update(cx, |view, cx| {
            view.slow = true;
            cx.notify();
        });
    })
    .detach();
}

fn remove(cx: &mut App, splash: Option<AnyWindowHandle>) {
    if let Some(splash) = splash {
        let _ = splash.update(cx, |_, window, _| window.remove_window());
    }
}

struct SplashView {
    icon: Arc<Image>,
    title: &'static str,
    version: String,
    status: &'static str,
    hint: &'static str,
    slow: bool,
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
            hint: tr(language, Text::SplashSlow),
            slow: false,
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
            .when(self.slow, |this| {
                this.child(label("splash-hint", self.hint).text_color(cx.theme().muted_foreground))
            })
            .children(window_marker(cx, Marker::Splash))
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
}
