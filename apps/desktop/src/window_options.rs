use gpui_kit::{
    point, px, size, App, AppContext, Bounds, Context, DisplayId, Pixels, SharedString, Task,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use std::time::Duration;
use vaio_core::domain::window_state::{place, target_display, DisplayArea, Rect, WindowState};
use vaio_platform::{channel::Channel, window_state_store::WindowStateStore};

pub const MIN_WINDOW_WIDTH_PX: f32 = 960.0;
pub const MIN_WINDOW_HEIGHT_PX: f32 = 600.0;
const MIN_SIZE: (i32, i32) = (MIN_WINDOW_WIDTH_PX as i32, MIN_WINDOW_HEIGHT_PX as i32);
/// How long the window must be still before its state is written.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// `placement` is the rectangle and the maximised flag. A window never opens in full screen.
pub fn main_window_options(
    channel: Channel,
    title: SharedString,
    placement: (Rect, bool),
) -> WindowOptions {
    let (rect, maximized) = placement;
    let bounds = Bounds::new(
        point(px(rect.x as f32), px(rect.y as f32)),
        size(px(rect.width as f32), px(rect.height as f32)),
    );
    WindowOptions {
        window_bounds: Some(if maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            ..Default::default()
        }),
        window_min_size: Some(size(px(MIN_WINDOW_WIDTH_PX), px(MIN_WINDOW_HEIGHT_PX))),
        app_id: Some(channel.identifier().to_owned()),
        ..Default::default()
    }
}

/// The placement for the saved state on the displays that exist now, and the display it belongs
/// to. The display matters on macOS, where a position is relative to its display.
pub fn restore_window(saved: Option<&WindowState>, cx: &App) -> ((Rect, bool), Option<DisplayId>) {
    let mut displays = cx.displays();
    let primary = cx.primary_display().map(|display| display.id());
    displays.sort_by_key(|display| Some(display.id()) != primary);
    let areas: Vec<DisplayArea> = displays
        .iter()
        .map(|display| DisplayArea {
            id: display
                .uuid()
                .map(|uuid| uuid.to_string())
                .unwrap_or_default(),
            usable: to_rect(display.visible_bounds()),
        })
        .collect();
    let display_id = target_display(saved, &areas)
        .and_then(|target| areas.iter().position(|area| std::ptr::eq(area, target)))
        .map(|index| displays[index].id());
    (place(saved, &areas, MIN_SIZE), display_id)
}

/// Writes the window's state to `store` once it has been still for `SAVE_DELAY`, and at once when
/// it closes or the app quits. A window has one close handler, so the caller's `may_close` runs
/// from here.
pub fn remember_window_state(
    store: WindowStateStore,
    placement: (Rect, bool),
    may_close: impl Fn(&mut Window, &mut App) -> bool + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let memory = cx.new(|cx: &mut Context<WindowMemory>| {
        cx.observe_window_bounds(window, |memory, window, cx| {
            if memory.look(window, cx) {
                memory.save_later(cx);
            }
        })
        .detach();
        cx.on_app_quit(|memory, _| {
            memory.write();
            std::future::ready(())
        })
        .detach();
        WindowMemory {
            store,
            last_windowed: placement.0,
            pending: None,
            delay: None,
        }
    });
    // The handler owns `memory`, so it lives as long as the window.
    window.on_window_should_close(cx, move |window, cx| {
        memory.update(cx, |memory, cx| {
            memory.look(window, cx);
            memory.write();
        });
        may_close(window, cx)
    });
}

struct WindowMemory {
    store: WindowStateStore,
    /// The rectangle to return to from maximised, for platforms that do not report it.
    last_windowed: Rect,
    pending: Option<WindowState>,
    delay: Option<Task<()>>,
}

impl WindowMemory {
    /// Takes note of the window. False when its present state must not be saved.
    fn look(&mut self, window: &Window, cx: &App) -> bool {
        let seen = Observed {
            frame: to_rect(window.bounds()),
            restore: window.window_bounds(),
            content_height: f32::from(window.viewport_size().height).round() as i32,
            maximized: window.is_maximized(),
            fullscreen: window.is_fullscreen(),
            display: window
                .display(cx)
                .and_then(|display| display.uuid().ok())
                .map(|uuid| uuid.to_string()),
        };
        let screens: Vec<Rect> = cx
            .displays()
            .iter()
            .map(|display| to_rect(display.visible_bounds()))
            .collect();
        let state = state_to_save(
            seen,
            self.last_windowed,
            &screens,
            cfg!(target_os = "macos"),
        );
        let usable = state.is_some();
        if usable {
            self.pending = state;
        }
        usable
    }

    fn save_later(&mut self, cx: &mut Context<Self>) {
        // Replacing the task cancels the one before it.
        self.delay = Some(cx.spawn(async move |memory, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // The window may be gone by now; closing it has already written.
            let _ = memory.update(cx, |memory, _| memory.write());
        }));
    }

    fn write(&mut self) {
        let Some(state) = self.pending.take() else {
            return;
        };
        // Only a settled state counts: zooming passes through other sizes on the way.
        if !state.maximized {
            self.last_windowed = state.bounds;
        }
        if let Err(error) = self.store.save(&state) {
            eprintln!("Could not save the window state: {error}");
        }
    }
}

fn to_rect(bounds: Bounds<Pixels>) -> Rect {
    let whole = |value: Pixels| f32::from(value).round() as i32;
    Rect {
        x: whole(bounds.origin.x),
        y: whole(bounds.origin.y),
        width: whole(bounds.size.width),
        height: whole(bounds.size.height),
    }
}

/// What the platform says about the window right now.
struct Observed {
    /// Where the window is on screen.
    frame: Rect,
    /// What the platform would reopen it with.
    restore: WindowBounds,
    content_height: i32,
    maximized: bool,
    fullscreen: bool,
    display: Option<String>,
}

/// `None` for full screen, a window on no display (how Windows shows a minimised one) and a
/// window under the minimum size.
fn state_to_save(
    seen: Observed,
    last_windowed: Rect,
    screens: &[Rect],
    bounds_include_title_bar: bool,
) -> Option<WindowState> {
    if seen.fullscreen || !screens.iter().any(|screen| screen.overlap(&seen.frame) > 0) {
        return None;
    }
    let (bounds, maximized) = match seen.restore {
        WindowBounds::Fullscreen(_) => return None,
        WindowBounds::Maximized(restore) => (to_rect(restore), true),
        WindowBounds::Windowed(_) if seen.maximized => (last_windowed, true),
        WindowBounds::Windowed(current) => {
            let mut current = to_rect(current);
            // Reopening asks for the content size, so the title bar must not be part of it.
            if bounds_include_title_bar {
                current.height = seen.content_height;
            }
            (current, false)
        }
    };
    (bounds.width >= MIN_SIZE.0 && bounds.height >= MIN_SIZE.1).then_some(WindowState {
        bounds,
        maximized,
        display: seen.display,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    const LAST: Rect = Rect {
        x: 80,
        y: 90,
        width: 1000,
        height: 700,
    };

    fn bounds(rect: Rect) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        gpui_kit::Bounds::new(
            gpui_kit::point(px(rect.x as f32), px(rect.y as f32)),
            size(px(rect.width as f32), px(rect.height as f32)),
        )
    }

    fn seen(frame: Rect) -> Observed {
        Observed {
            frame,
            restore: WindowBounds::Windowed(bounds(frame)),
            content_height: frame.height,
            maximized: false,
            fullscreen: false,
            display: Some("primary".into()),
        }
    }

    /// macOS: `window_bounds()` says windowed while the window is maximised.
    #[test]
    fn a_maximised_window_keeps_the_last_windowed_rectangle() {
        let mut window = seen(SCREEN);
        window.maximized = true;
        let state = state_to_save(window, LAST, &[SCREEN], false).unwrap();
        assert_eq!((state.bounds, state.maximized), (LAST, true));
    }

    /// Windows: `window_bounds()` is the restore rectangle while the window is maximised.
    #[test]
    fn a_reported_restore_rectangle_is_saved() {
        let restore = Rect {
            x: 200,
            y: 120,
            width: 1100,
            height: 720,
        };
        let mut window = seen(SCREEN);
        window.restore = WindowBounds::Maximized(bounds(restore));
        window.maximized = true;
        let state = state_to_save(window, LAST, &[SCREEN], false).unwrap();
        assert_eq!((state.bounds, state.maximized), (restore, true));
    }

    /// macOS: the bounds include the title bar but the requested size does not.
    #[test]
    fn the_title_bar_is_not_added_on_every_restart() {
        let mut window = seen(Rect {
            height: 732,
            ..LAST
        });
        window.content_height = 700;
        let state = state_to_save(window, LAST, &[SCREEN], true).unwrap();
        assert_eq!(state.bounds, LAST);
        assert_eq!(state.display.as_deref(), Some("primary"));
    }
}
