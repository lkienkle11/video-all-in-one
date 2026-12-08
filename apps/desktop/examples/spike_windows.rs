//! Run with no arguments for the hidden handover, `--fallback` for the same-update
//! handover, or `--bounds` for the native bounds probe. Each run quits on its own.

use gpui_kit::{
    component::ActiveTheme, div, point, prelude::*, px, size, AnyWindowHandle, App, Bounds,
    Context, IntoElement, Pixels, QuitMode, Render, Rgba, Size, TitlebarOptions, Window,
    WindowBounds, WindowKind, WindowOptions,
};
use std::{cell::Cell, rc::Rc, time::Duration};
use vaio_core::i18n::{tr, Language, Text};

type ProbeResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Marker {
    splash: bool,
    logged: bool,
}

impl Render for Marker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = if self.splash {
            cx.theme().danger
        } else {
            cx.theme().success
        };
        if !self.logged {
            let Rgba { r, g, b, .. } = color.into();
            let name = if self.splash { "splash" } else { "main" };
            println!(
                "marker {name} {:.0} {:.0} {:.0}",
                r * 255.,
                g * 255.,
                b * 255.
            );
            self.logged = true;
        }
        div().size_full().bg(color)
    }
}

fn open(
    cx: &mut App,
    options: WindowOptions,
    splash: bool,
    observe: bool,
) -> ProbeResult<AnyWindowHandle> {
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            if observe {
                cx.observe_window_bounds(window, |_: &mut Marker, window, _| {
                    log_bounds("bounds-event", window);
                })
                .detach();
            }
            Marker {
                splash,
                logged: false,
            }
        })
    })?;
    Ok(handle)
}

fn initial_rect(x: f32, y: f32, dimensions: Size<Pixels>) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), dimensions)
}

fn main_options(bounds: WindowBounds, show: bool) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(tr(Language::English, Text::AppTitle).into()),
            ..Default::default()
        }),
        window_min_size: Some(size(px(960.), px(600.))),
        show,
        focus: show,
        ..Default::default()
    }
}

fn handover_start(cx: &mut App) -> ProbeResult<AnyWindowHandle> {
    cx.activate(true);
    open(
        cx,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(initial_rect(
                30.,
                90.,
                size(px(420.), px(240.)),
            ))),
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            kind: WindowKind::PopUp,
            ..Default::default()
        },
        true,
        false,
    )
}

fn open_main(cx: &mut App, show: bool) -> ProbeResult<AnyWindowHandle> {
    let content = WindowBounds::Windowed(initial_rect(480., 90., size(px(960.), px(600.))));
    open(cx, main_options(content, show), false, false)
}

async fn run_handover(cx: &mut gpui_kit::AsyncApp, fallback: bool) -> ProbeResult {
    let splash = cx.update(handover_start)?;
    pause(cx, 1000).await;
    let hidden = if fallback {
        None
    } else {
        let main = cx.update(|cx| open_main(cx, false))?;
        println!("hidden: main created with show=false, focus=false");
        Some(main)
    };
    let handover_complete = Rc::new(Cell::new(false));
    if let Some(main) = hidden {
        let handover_complete = Rc::clone(&handover_complete);
        cx.update(|cx| {
            main.update(cx, |_, window, _| {
                window.on_next_frame(move |window, cx| {
                    println!("hidden: Window::on_next_frame fired");
                    match splash.update(cx, |_, splash, _| splash.remove_window()) {
                        Ok(()) => {
                            window.activate_window();
                            window.refresh();
                            handover_complete.set(true);
                            println!(
                                "hidden: splash removed and main activated in the same update"
                            );
                        }
                        Err(error) => eprintln!("splash removal failed: {error:#}"),
                    }
                });
            })
        })?;
        pause(cx, 1000).await;
    }
    if !handover_complete.get() {
        cx.update(|cx| -> ProbeResult {
            if let Some(main) = hidden {
                println!("hidden: FAILED frame handover timed out after 1000 ms, running fallback");
                main.update(cx, |_, window, _| window.remove_window())?;
            }
            splash.update(cx, |_, window, _| window.remove_window())?;
            open_main(cx, true)?;
            println!("fallback: splash removed and visible main created in the same update");
            Ok(())
        })?;
    }
    pause(cx, 1800).await;
    Ok(())
}

fn log_bounds(stage: &str, window: &Window) {
    println!(
        "{stage}: bounds={:?} window_bounds={:?} maximized={} fullscreen={}",
        window.bounds(),
        window.window_bounds(),
        window.is_maximized(),
        window.is_fullscreen()
    );
}

fn bounds_start(cx: &mut App) -> ProbeResult<AnyWindowHandle> {
    cx.activate(true);
    let requested = initial_rect(80., 110., size(px(960.), px(600.)));
    println!("windowed requested={requested:?}");
    open(
        cx,
        main_options(WindowBounds::Windowed(requested), true),
        false,
        true,
    )
}

fn bounds_reopen(cx: &mut App, previous: AnyWindowHandle) -> ProbeResult<AnyWindowHandle> {
    let resized = previous.update(cx, |_, window, _| {
        log_bounds("after-resize-and-move-probe", window);
        let resized = window.bounds();
        window.remove_window();
        resized
    })?;
    // This is the public GPUI positioning request. start_window_move delegates
    // an interactive drag to the compositor and cannot restore coordinates.
    let requested = initial_rect(240., 160., resized.size);
    println!("reopen windowed requested={requested:?}");
    open(
        cx,
        main_options(WindowBounds::Windowed(requested), true),
        false,
        true,
    )
}

fn bounds_maximized(cx: &mut App, previous: AnyWindowHandle) -> ProbeResult<AnyWindowHandle> {
    let restore = previous.update(cx, |_, window, _| {
        log_bounds("reopened-windowed", window);
        let bounds = window.bounds();
        window.remove_window();
        bounds
    })?;
    println!("reopen maximized requested restore={restore:?}");
    open(
        cx,
        main_options(WindowBounds::Maximized(restore), true),
        false,
        true,
    )
}

async fn pause(cx: &gpui_kit::AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

async fn run_bounds(cx: &mut gpui_kit::AsyncApp) -> ProbeResult {
    let window = cx.update(bounds_start)?;
    pause(cx, 600).await;
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            log_bounds("initial-windowed", window);
            window.resize(size(px(1000.), px(640.)));
            println!("resize requested: 1000x640; move probe ready");
        })
    })?;
    // Leave time for a title bar drag or an X11 window-manager move command.
    pause(cx, 2500).await;
    let window = cx.update(|cx| bounds_reopen(cx, window))?;
    pause(cx, 800).await;
    let window = cx.update(|cx| bounds_maximized(cx, window))?;
    pause(cx, 800).await;
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            log_bounds("opened-maximized", window);
            if window.is_maximized() {
                window.zoom_window();
            }
        })
    })?;
    pause(cx, 800).await;
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            log_bounds("after-restore", window);
            window.minimize_window();
            println!("minimize requested");
        })
    })?;
    pause(cx, 1200).await;
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            log_bounds("after-minimize-request", window)
        })
    })?;
    Ok(())
}

fn main() {
    let mode = std::env::args().nth(1);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.spawn(async move |cx| {
                let result = match mode.as_deref() {
                    Some("--bounds") => run_bounds(cx).await,
                    mode => run_handover(cx, mode == Some("--fallback")).await,
                };
                if let Err(error) = result {
                    eprintln!("window spike failed: {error:#}");
                    std::process::exit(1);
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
