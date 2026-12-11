use gpui_kit::{
    point, px, size, AppContext, Bounds, Empty, Size, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions,
};
use std::{fs, path::PathBuf, time::Duration};
use vaio_core::domain::window_state::{place, DisplayArea, Rect, WindowState};
use vaio_desktop::window_options::{main_window_options, remember_window_state};
use vaio_platform::{channel::Channel, window_state_store::WindowStateStore};

const PLACEMENT: (Rect, bool) = (rect(80, 90, 1000, 700), false);

const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn options(placement: (Rect, bool)) -> WindowOptions {
    main_window_options(Channel::Development, "Title".into(), placement)
}

/// A folder of its own for one test, removed afterwards.
struct Directory(PathBuf);

impl Directory {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("vaio-window-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn store(&self) -> WindowStateStore {
        WindowStateStore::new(&self.0)
    }

    fn forget(&self) {
        fs::remove_file(self.0.join("window_state.json")).unwrap();
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A window at `bounds` whose state is remembered in `directory`.
fn remembered_window(
    cx: &mut TestAppContext,
    directory: &Directory,
    bounds: Rect,
    may_close: bool,
) -> VisualTestContext {
    let store = directory.store();
    let window = cx.update(|cx| {
        cx.open_window(options((bounds, false)), |window, cx| {
            remember_window_state(store, (bounds, false), move |_, _| may_close, window, cx);
            cx.new(|_| Empty)
        })
        .unwrap()
    });
    let visual = VisualTestContext::from_window(window.into(), cx);
    visual.run_until_parked();
    visual
}

fn dimensions(width: f32, height: f32) -> Size<gpui_kit::Pixels> {
    size(px(width), px(height))
}

fn wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

#[test]
fn options_set_a_minimum_size() {
    let options = options(PLACEMENT);
    assert_eq!(options.window_min_size, Some(size(px(960.0), px(600.0))));
}

#[test]
fn options_use_the_channel_identifier_as_app_id() {
    let dev = options(PLACEMENT);
    let production = main_window_options(Channel::Production, "Title".into(), PLACEMENT);
    assert_eq!(dev.app_id.as_deref(), Some("app.videoallinone.dev"));
    assert_eq!(production.app_id.as_deref(), Some("app.videoallinone"));
}

#[test]
fn title_is_passed_through() {
    let options = main_window_options(Channel::Development, "Custom title".into(), PLACEMENT);
    assert_eq!(
        options.titlebar.unwrap().title.unwrap().as_ref(),
        "Custom title"
    );
}

#[test]
fn a_restart_restores_size_position_and_maximised() {
    let directory = Directory::new("restart");
    let displays = [DisplayArea {
        id: "primary".into(),
        usable: rect(0, 0, 1920, 1080),
    }];
    for maximized in [false, true] {
        let saved = WindowState {
            bounds: rect(120, 130, 1100, 720),
            maximized,
            display: Some("primary".into()),
        };
        directory.store().save(&saved).unwrap();

        let read = directory.store().read();
        let restored = options(place(read.as_ref(), &displays, (960, 600))).window_bounds;

        let bounds = Bounds::new(point(px(120.), px(130.)), dimensions(1100., 720.));
        // Only these two kinds exist: a saved state is never restored as full screen.
        let expected = if maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        assert_eq!(restored, Some(expected));
    }
}

#[gpui_kit::test]
fn two_resizes_within_the_delay_write_once(cx: &mut TestAppContext) {
    let directory = Directory::new("debounce");
    let mut window = remembered_window(cx, &directory, PLACEMENT.0, true);

    window.simulate_resize(dimensions(1100., 720.));
    wait(&mut window, 300);
    window.simulate_resize(dimensions(1200., 800.));
    wait(&mut window, 300);
    assert_eq!(
        directory.store().read(),
        None,
        "written before it was still"
    );

    wait(&mut window, 200);
    let saved = directory.store().read().expect("written after the delay");
    assert_eq!(saved.bounds, rect(80, 90, 1200, 800));
    assert!(!saved.maximized);
    assert!(saved.display.is_some());

    directory.forget();
    wait(&mut window, 2000);
    assert_eq!(directory.store().read(), None, "written a second time");
}

#[gpui_kit::test]
fn closing_writes_at_once(cx: &mut TestAppContext) {
    let directory = Directory::new("close");
    let mut window = remembered_window(cx, &directory, PLACEMENT.0, true);

    assert!(window.simulate_close());

    let saved = directory.store().read().expect("written on close");
    assert_eq!(saved.bounds, PLACEMENT.0);
}

#[gpui_kit::test]
fn remembering_keeps_the_answer_of_the_close_guard(cx: &mut TestAppContext) {
    let directory = Directory::new("guard");
    let mut window = remembered_window(cx, &directory, PLACEMENT.0, false);

    assert!(!window.simulate_close());
}

#[gpui_kit::test]
fn quitting_writes_the_pending_state(cx: &mut TestAppContext) {
    let directory = Directory::new("quit");
    let window = remembered_window(cx, &directory, PLACEMENT.0, true);

    window.simulate_resize(dimensions(1100., 720.));
    cx.quit();

    let saved = directory.store().read().expect("written on quit");
    assert_eq!(saved.bounds, rect(80, 90, 1100, 720));
}

#[gpui_kit::test]
fn full_screen_writes_nothing(cx: &mut TestAppContext) {
    let directory = Directory::new("fullscreen");
    let mut window = remembered_window(cx, &directory, PLACEMENT.0, true);

    window.update(|window, _| window.toggle_fullscreen());
    wait(&mut window, 600);
    window.simulate_close();

    assert_eq!(directory.store().read(), None);
}

#[gpui_kit::test]
fn a_window_under_the_minimum_writes_nothing(cx: &mut TestAppContext) {
    let directory = Directory::new("small");
    let mut window = remembered_window(cx, &directory, PLACEMENT.0, true);

    for small in [dimensions(959., 700.), dimensions(1000., 599.)] {
        window.simulate_resize(small);
        wait(&mut window, 600);
        window.simulate_close();
        assert_eq!(directory.store().read(), None);
    }
}

#[gpui_kit::test]
fn a_window_on_no_display_writes_nothing(cx: &mut TestAppContext) {
    let directory = Directory::new("offscreen");
    // Where Windows puts a minimised window.
    let away = rect(-32000, -32000, 1000, 700);
    let mut window = remembered_window(cx, &directory, away, true);

    window.simulate_resize(dimensions(1100., 720.));
    wait(&mut window, 600);
    window.simulate_close();

    assert_eq!(directory.store().read(), None);
}
