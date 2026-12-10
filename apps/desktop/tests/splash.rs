use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    div, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, IntoElement, Render,
    TestAppContext, Window, WindowKind, WindowOptions,
};
use std::time::Duration;
use std::{cell::RefCell, rc::Rc, sync::mpsc};
use vaio_core::i18n::Language;
#[cfg(debug_assertions)]
use vaio_desktop::app::AppView;
use vaio_desktop::splash::{
    begin_startup, debug_delay, enable_window_markers, open_splash, splash_options,
    SPLASH_FRAME_TIMEOUT, SPLASH_MIN_VISIBLE, SPLASH_SLOW_HINT,
};
#[cfg(debug_assertions)]
use vaio_desktop::state::AppState;
use vaio_platform::channel::Channel;
#[cfg(debug_assertions)]
use vaio_platform::settings_store::SettingsStore;

#[test]
fn the_splash_window_has_no_title_bar_and_cannot_be_resized() {
    let options = splash_options(Bounds::new(Default::default(), size(px(420.), px(240.))));
    assert!(options.titlebar.is_none());
    assert!(!options.is_resizable);
    assert!(!options.is_minimizable);
    assert!(matches!(options.kind, WindowKind::PopUp));
}

#[gpui_kit::test]
fn splash_shows_the_product_name_the_version_and_a_status(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::English)))
        .expect("the splash opens");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("splash-title").label(),
            Some("Video All-in-One")
        );
        assert_eq!(
            window.find("splash-version").label(),
            Some(concat!("Version ", env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(window.find("splash-status").label(), Some("Starting…"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn splash_text_falls_back_to_english_when_no_language_is_saved(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, None))
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("splash-status").label(), Some("Starting…"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn splash_text_is_vietnamese_when_the_saved_language_is_vietnamese(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::Vietnamese)))
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("splash-status").label(),
            Some("Đang khởi động…")
        );
    })
    .unwrap();
}

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// What one start-up did, in order.
#[derive(Default)]
struct Seen {
    /// Windows already open when the main window was about to be created.
    opened_beside: Option<usize>,
    main: Option<AnyWindowHandle>,
    /// Windows open when `on_error` ran, and the error.
    failed: Option<(usize, String)>,
}

struct Start {
    seen: Rc<RefCell<Seen>>,
    splash: AnyWindowHandle,
    release: mpsc::Sender<Result<(), String>>,
    finished: mpsc::Receiver<()>,
}

/// Starts the app with work that stays unfinished until `finish` is called.
fn start(cx: &mut TestAppContext, main_opens: bool) -> Start {
    cx.update(gpui_kit::init);
    cx.executor().allow_parking();
    let (release, wait) = mpsc::channel::<Result<(), String>>();
    let (done, finished) = mpsc::channel::<()>();
    let seen: Rc<RefCell<Seen>> = Rc::default();
    let (opening, failing) = (seen.clone(), seen.clone());
    cx.update(|cx| {
        begin_startup(
            cx,
            Channel::Production,
            Some(Language::English),
            move || {
                let result = wait.recv().unwrap();
                done.send(()).unwrap();
                result
            },
            move |cx: &mut App, ()| {
                let mut seen = opening.borrow_mut();
                seen.opened_beside = Some(cx.windows().len());
                if main_opens {
                    let (window, _) =
                        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                            cx.new(|_| Empty)
                        })
                        .unwrap();
                    seen.main = Some(window);
                }
                seen.main
            },
            move |cx: &mut App, error: String| {
                failing.borrow_mut().failed = Some((cx.windows().len(), error));
            },
        )
    });
    let splash = cx.update(|cx| cx.windows()[0]);
    Start {
        seen,
        splash,
        release,
        finished,
    }
}

impl Start {
    /// Lets the work end and waits until its result has reached the interface thread.
    fn finish(&self, cx: &mut TestAppContext, result: Result<(), String>) {
        self.release.send(result).unwrap();
        self.finished.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
    }

    fn opened(&self) -> bool {
        self.seen.borrow().opened_beside.is_some()
    }
}

fn is_open(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
    cx.update(|cx| cx.windows().contains(&window))
}

/// One tick of the platform's frame loop for `window`.
fn tick(cx: &mut TestAppContext, window: AnyWindowHandle) {
    let _ = cx.update_window(window, |_, window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
}

/// A frame is on screen once the tick after the one that presented it has run.
fn draw(cx: &mut TestAppContext, window: AnyWindowHandle) {
    tick(cx, window);
    tick(cx, window);
}

fn advance(cx: &mut TestAppContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

fn hint(cx: &mut TestAppContext, splash: AnyWindowHandle) -> Option<String> {
    cx.update_window(splash, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find("splash-hint")
            .and_then(|hint| hint.label().map(str::to_owned))
    })
    .unwrap()
}

#[test]
fn the_splash_timings() {
    assert_eq!(SPLASH_MIN_VISIBLE, Duration::from_secs(1));
    assert_eq!(SPLASH_SLOW_HINT, Duration::from_secs(3));
    assert_eq!(SPLASH_FRAME_TIMEOUT, Duration::from_secs(3));
}

#[gpui_kit::test]
fn the_splash_is_open_before_the_start_up_work_has_finished(cx: &mut TestAppContext) {
    let app = start(cx, true);
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    assert!(!app.opened());
    app.finish(cx, Ok(()));
}

#[gpui_kit::test]
fn a_fast_start_opens_the_main_window_only_after_the_whole_second(cx: &mut TestAppContext) {
    let app = start(cx, true);
    draw(cx, app.splash);
    app.finish(cx, Ok(()));
    advance(cx, 990);
    assert!(!app.opened(), "opened before the minimum");
    advance(cx, 20);
    assert!(app.opened());
}

#[gpui_kit::test]
fn the_second_is_counted_from_when_the_splash_has_painted(cx: &mut TestAppContext) {
    let app = start(cx, true);
    app.finish(cx, Ok(()));
    advance(cx, 900);
    // One tick only presents the frame; the splash has not reported it yet.
    tick(cx, app.splash);
    tick(cx, app.splash);
    advance(cx, 990);
    assert!(!app.opened(), "the time before the first paint was counted");
    advance(cx, 20);
    assert!(app.opened());
}

#[gpui_kit::test]
fn a_splash_that_never_reports_a_frame_does_not_stop_the_start(cx: &mut TestAppContext) {
    let app = start(cx, true);
    app.finish(cx, Ok(()));
    advance(cx, 1_000);
    assert!(!app.opened(), "went on at 1 s without a frame");
    advance(cx, 1_900);
    assert!(!app.opened(), "went on at 2.9 s without a frame");
    advance(cx, 100);
    // The start goes on at 3 s, and the splash then has its minimum time.
    advance(cx, 990);
    assert!(!app.opened(), "went on before 3 s");
    advance(cx, 20);
    assert!(app.opened());
}

#[gpui_kit::test]
fn a_late_first_frame_still_gets_its_whole_second(cx: &mut TestAppContext) {
    let app = start(cx, true);
    app.finish(cx, Ok(()));
    advance(cx, 2_900);
    draw(cx, app.splash);
    advance(cx, 990);
    assert!(!app.opened(), "the minimum was not counted from the frame");
    advance(cx, 20);
    assert!(app.opened());
}

#[gpui_kit::test]
fn a_slow_start_shows_a_hint_after_three_seconds(cx: &mut TestAppContext) {
    let app = start(cx, true);
    draw(cx, app.splash);
    advance(cx, 2_990);
    assert_eq!(hint(cx, app.splash), None);
    advance(cx, 20);
    assert_eq!(
        hint(cx, app.splash).as_deref(),
        Some("Taking longer than usual…")
    );
    advance(cx, 2_000);
    assert!(!app.opened(), "opened before the work was done");
    app.finish(cx, Ok(()));
    assert!(app.opened(), "a slow start adds no wait");
}

#[gpui_kit::test]
fn the_splash_goes_in_the_same_update_the_main_window_opens(cx: &mut TestAppContext) {
    let app = start(cx, true);
    draw(cx, app.splash);
    app.finish(cx, Ok(()));
    advance(cx, 1_000);
    assert_eq!(app.seen.borrow().opened_beside, Some(0));
    assert!(!is_open(cx, app.splash));
}

#[gpui_kit::test]
fn a_failed_start_removes_the_splash_before_the_error_window(cx: &mut TestAppContext) {
    let app = start(cx, true);
    draw(cx, app.splash);
    app.finish(cx, Err("broken".into()));
    advance(cx, 990);
    assert!(app.seen.borrow().failed.is_none(), "the splash flashed");
    advance(cx, 20);
    assert_eq!(app.seen.borrow().failed, Some((0, "broken".into())));
    assert!(!app.opened());
}

#[gpui_kit::test]
fn no_main_window_removes_the_splash(cx: &mut TestAppContext) {
    let app = start(cx, false);
    draw(cx, app.splash);
    app.finish(cx, Ok(()));
    advance(cx, 1_000);
    assert!(app.opened());
    assert!(!is_open(cx, app.splash));
}

#[cfg(debug_assertions)]
#[test]
fn the_start_up_delay_is_read_in_milliseconds_and_ignores_nonsense() {
    assert_eq!(debug_delay(Some("4000")), Duration::from_secs(4));
    for value in [None, Some(""), Some("-1"), Some("4s")] {
        assert_eq!(debug_delay(value), Duration::ZERO);
    }
}

#[cfg(debug_assertions)]
#[gpui_kit::test]
fn the_splash_has_a_marker_only_when_asked(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let marked = |cx: &mut TestAppContext| {
        let splash = cx
            .update(|cx| open_splash(cx, Channel::Production, None))
            .unwrap();
        cx.update_window(splash, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("window-marker")
                .map(|marker| marker.bounds().size)
        })
        .unwrap()
    };
    cx.update(|cx| enable_window_markers(cx, Some("0")));
    assert_eq!(marked(cx), None);
    cx.update(|cx| enable_window_markers(cx, Some("1")));
    assert_eq!(marked(cx), Some(size(px(24.), px(24.))));
}

#[cfg(debug_assertions)]
#[gpui_kit::test]
fn the_main_window_has_its_own_marker_only_when_asked(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let marked = |cx: &mut TestAppContext| {
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
                let state = cx.new(|_| AppState::new(runtime.handle().clone(), None, receiver));
                cx.new(|cx| {
                    AppView::with_store(
                        SettingsStore::in_memory(),
                        Channel::Development,
                        state,
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("workspace-toolbar").visible());
            window
                .try_find("window-marker")
                .map(|marker| marker.bounds().size)
        })
        .unwrap()
    };
    assert_eq!(marked(cx), None);
    cx.update(|cx| enable_window_markers(cx, Some("1")));
    assert_eq!(marked(cx), Some(size(px(24.), px(24.))));
}

#[cfg(not(debug_assertions))]
#[gpui_kit::test]
fn the_debug_switches_do_nothing_in_a_release_build(cx: &mut TestAppContext) {
    assert_eq!(debug_delay(Some("4000")), Duration::ZERO);
    cx.update(gpui_kit::init);
    cx.update(|cx| enable_window_markers(cx, Some("1")));
    let splash = cx
        .update(|cx| open_splash(cx, Channel::Production, None))
        .unwrap();
    let marker = cx
        .update_window(splash, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("window-marker").is_some()
        })
        .unwrap();
    assert!(!marker);
}

#[test]
fn a_window_log_line_names_the_window_its_size_and_its_position() {
    let bounds = Bounds::new(
        gpui_kit::point(px(590.), px(330.)),
        size(px(420.), px(240.)),
    );
    assert_eq!(
        vaio_desktop::splash::window_log_line("splash", bounds),
        "INFO window splash created: size 420x240 at 590,330"
    );
}

#[test]
fn a_log_line_that_cannot_be_written_does_not_panic() {
    struct Closed;
    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    vaio_desktop::splash::write_log(&mut Closed, "INFO window splash created");
}

#[test]
fn a_first_frame_log_line_says_how_long_the_frame_took() {
    assert_eq!(
        vaio_desktop::splash::first_frame_log_line("splash", Duration::from_millis(412), true),
        "INFO window splash first frame after 412 ms"
    );
}

#[test]
fn a_first_frame_log_line_warns_when_the_timeout_released_the_start() {
    assert_eq!(
        vaio_desktop::splash::first_frame_log_line("splash", Duration::from_secs(3), false),
        "WARN window splash showed no frame after 3000 ms, starting anyway"
    );
}
