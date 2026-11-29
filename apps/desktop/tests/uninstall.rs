use gpui_kit::test::TestWindowExt;
use gpui_kit::{px, size, App, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use vaio_core::{i18n::Language, settings::Settings};
use vaio_desktop::{app::AppView, ui::uninstall};
use vaio_platform::{
    channel::Channel,
    settings_store::SettingsStore,
    uninstall::{UninstallError, UninstallRequest},
};

// Each test runs on its own thread, so each sees only its own quit request.
thread_local! {
    static QUIT: Cell<bool> = const { Cell::new(false) };
}
fn quit(_: &mut App) {
    QUIT.with(|quit| quit.set(true));
}
fn quit_requested() -> bool {
    QUIT.with(Cell::get)
}

type Requests = Rc<RefCell<Vec<UninstallRequest>>>;

fn window(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    window_with(cx, false)
}

fn window_with(cx: &mut TestAppContext, enable_uninstall: bool) -> gpui_kit::AnyWindowHandle {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    QUIT.with(|quit| quit.set(false));
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(800.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| {
                let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
                let state = cx.new(|_| {
                    vaio_desktop::state::AppState::new(runtime.handle().clone(), None, receiver)
                });
                cx.new(|cx| {
                    static NEXT: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let dir = std::env::temp_dir().join(format!(
                        "vaio-uninstall-{}-{}",
                        std::process::id(),
                        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    ));
                    std::fs::create_dir_all(&dir).unwrap();
                    let store = SettingsStore::new(&dir);
                    store
                        .save(&Settings {
                            language: Some(Language::English),
                            ..Default::default()
                        })
                        .unwrap();
                    let mut view =
                        AppView::with_store(store, Channel::Development, state.clone(), window, cx);
                    if enable_uninstall {
                        view.enable_uninstall(state, cx);
                    }
                    // The language was read when the view was built; nothing is saved later.
                    let _ = std::fs::remove_dir_all(&dir);
                    view
                })
            },
        )
        .unwrap()
        .0
    })
}

fn open_dialog(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    running: usize,
    fail: bool,
) -> Requests {
    let requests: Requests = Rc::default();
    let seen = requests.clone();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        uninstall::open(
            window,
            cx,
            Language::English,
            running,
            Rc::new(move |request| {
                seen.borrow_mut().push(request);
                if fail {
                    Err(UninstallError::NotInBundle)
                } else {
                    Ok(())
                }
            }),
            quit,
        );
        window.render_frame(cx);
    })
    .unwrap();
    requests
}

#[gpui_kit::test]
fn the_delete_data_box_is_off_by_default(cx: &mut TestAppContext) {
    let handle = window(cx);
    open_dialog(cx, handle, 0, false);
    cx.update_window(handle, |_, window, _| {
        assert_ne!(window.find("uninstall-delete-data").checked(), Some(true));
        assert_eq!(
            window.find("uninstall-delete-data").label(),
            Some("Also delete my settings and export list")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn confirming_with_the_box_off_requests_no_data_deletion(cx: &mut TestAppContext) {
    let handle = window(cx);
    let requests = open_dialog(cx, handle, 0, false);
    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-confirm", cx)
    })
    .unwrap();
    assert_eq!(
        *requests.borrow(),
        [UninstallRequest { remove_data: false }]
    );
    assert!(
        quit_requested(),
        "the app must quit after a successful start"
    );
}

#[gpui_kit::test]
fn confirming_with_the_box_on_requests_data_deletion(cx: &mut TestAppContext) {
    let handle = window(cx);
    let requests = open_dialog(cx, handle, 0, false);
    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-delete-data", cx);
        window.render_frame(cx);
        window.click("uninstall-confirm", cx);
    })
    .unwrap();
    assert_eq!(*requests.borrow(), [UninstallRequest { remove_data: true }]);
}

#[gpui_kit::test]
fn running_exports_are_named_and_cancel_keeps_them(cx: &mut TestAppContext) {
    let handle = window(cx);
    let requests = open_dialog(cx, handle, 2, false);
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(
            window.find("uninstall-running").label(),
            Some("2 exports are still going. Uninstalling stops them.")
        );
        window.click("uninstall-cancel", cx);
    })
    .unwrap();
    assert!(requests.borrow().is_empty());
    assert!(!quit_requested());
}

#[gpui_kit::test]
fn no_running_exports_means_no_warning_line(cx: &mut TestAppContext) {
    let handle = window(cx);
    open_dialog(cx, handle, 0, false);
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("uninstall-running").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_failed_start_shows_a_toast_and_keeps_the_app_open(cx: &mut TestAppContext) {
    let handle = window(cx);
    let requests = open_dialog(cx, handle, 0, true);
    cx.update_window(handle, |_, window, cx| {
        window.click("uninstall-confirm", cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 1);
    assert!(!quit_requested(), "a failed start must not quit the app");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-message").label(),
            Some("Couldn’t start the uninstall. Nothing was removed.")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_settings_button_is_hidden_until_the_app_enables_uninstall(cx: &mut TestAppContext) {
    let handle = window(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings-uninstall").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn an_enabled_settings_button_opens_the_confirmation(cx: &mut TestAppContext) {
    let handle = window_with(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-uninstall").label(),
            Some("Uninstall Video All-in-One…")
        );
        window.click("settings-uninstall", cx);
        window.render_frame(cx);
        assert!(window.find("uninstall-body").visible());
        assert_ne!(window.find("uninstall-delete-data").checked(), Some(true));
        window.click("uninstall-cancel", cx);
    })
    .unwrap();
    assert!(!quit_requested());
}
