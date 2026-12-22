use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{px, size, AppContext, Bounds, Role, TestAppContext, WindowBounds, WindowOptions};
use vaio_core::{i18n::Language, settings::Settings};
use vaio_desktop::app::AppView;
use vaio_platform::{channel::Channel, settings_store::SettingsStore};

struct Directory(std::path::PathBuf);
impl std::ops::Deref for Directory {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl AsRef<std::path::Path> for Directory {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_file(&self.0);
    }
}
fn directory() -> Directory {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vaio-settings-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    Directory(dir)
}

fn open(cx: &mut TestAppContext, channel: Channel) -> (gpui_kit::AnyWindowHandle, Directory) {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(Language::English),
            ..Default::default()
        })
        .unwrap();
    let handle = cx.update(|cx| {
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
                    AppView::with_store(SettingsStore::new(&dir), channel, state, window, cx)
                })
            },
        )
        .unwrap()
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
    })
    .unwrap();
    (handle, dir)
}

#[gpui_kit::test]
fn language_can_be_changed_in_settings(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, dir) = open(cx, Channel::Production);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("settings-vi", cx);
        assert_eq!(window.find("modal-title").label(), Some("Cài đặt"));
        assert_eq!(window.find("language-label").label(), Some("Ngôn ngữ"));
        assert_eq!(
            window.find("update-action").label(),
            Some("Kiểm tra cập nhật")
        );
    })
    .unwrap();
    assert_eq!(
        SettingsStore::load(&dir).language,
        Some(Language::Vietnamese)
    );
}

#[gpui_kit::test]
fn failed_settings_save_shows_error_without_changing_language(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, dir) = open(cx, Channel::Production);
    // Block creation of temporary files without relying on permission bits.
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "blocked").unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("settings-vi", cx);
        assert!(window.find("settings-error").visible());
        assert_eq!(window.find("modal-title").label(), Some("Settings"));
        assert_eq!(window.find("settings-en").checked(), Some(true));
        assert_ne!(window.find("settings-vi").checked(), Some(true));
    })
    .unwrap();
    assert_eq!(std::fs::read(&dir).unwrap(), b"blocked");
    std::fs::remove_file(&dir).unwrap();
}

#[gpui_kit::test]
fn update_section_hidden_in_development_channel(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (dev, _dev_dir) = open(cx, Channel::Development);
    let (prod, _prod_dir) = open(cx, Channel::Production);
    cx.update_window(dev, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("updates").is_none());
        assert!(window.try_find("update-action").is_none());
    })
    .unwrap();
    cx.update_window(prod, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("updates").visible());
        assert_eq!(
            window.find("update-action").label(),
            Some("Check for updates")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn update_states_show_localized_status_and_dispatch_only_requested_commands(
    cx: &mut TestAppContext,
) {
    update_states(cx, Language::English);
}

#[gpui_kit::test]
fn every_update_state_is_vietnamese(cx: &mut TestAppContext) {
    update_states(cx, Language::Vietnamese);
}

fn update_states(cx: &mut TestAppContext, language: Language) {
    use std::{cell::RefCell, rc::Rc};
    use vaio_core::update::{Asset, AvailableUpdate, StagedFile, UpdateError, UpdateState};
    use vaio_desktop::ui::settings::{SettingsView, UpdateCommand};
    cx.update(gpui_kit::init);
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let received = commands.clone();
    let (handle, settings) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(800.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|cx| {
                    SettingsView::new(
                        SettingsStore::new(&dir),
                        Channel::Production,
                        UpdateState::Idle,
                        move |command, _, _| received.borrow_mut().push(command),
                        cx,
                    )
                })
            },
        )
        .unwrap()
    });
    let staged = StagedFile {
        path: dir.join("installer"),
        size: 12_500_000,
        sha256: [0; 32],
    };
    let available = AvailableUpdate {
        version: "1.2.3".parse().unwrap(),
        size: 12_500_000,
        notes_en: "Fix".into(),
        notes_vi: "Sửa lỗi".into(),
        asset: Asset {
            url: "https://example.invalid/update".into(),
            size: 12_500_000,
            sha256: "0".repeat(64),
            signature: String::new(),
        },
    };
    let vietnamese = [
        "",
        "Đang kiểm tra cập nhật…",
        "Bạn đang dùng phiên bản mới nhất",
        "Có phiên bản 1.2.3 (12.5 MB)",
        "Đang tải 2.5 trên 12.5 MB",
        "Đang tải 2.5 MB",
        "Sẵn sàng cài đặt",
        "Không thể cài đặt bản cập nhật. Hãy thử lại.",
        "Đã cài đặt bản cập nhật",
        "Không thể cập nhật. Hãy thử lại.",
    ];
    for (index, (state, status, action)) in [
        (UpdateState::Idle, "", Some(UpdateCommand::Check)),
        (UpdateState::Checking, "Checking for updates…", None),
        (
            UpdateState::UpToDate,
            "You have the latest version",
            Some(UpdateCommand::Check),
        ),
        (
            UpdateState::Available(available),
            "Version 1.2.3 is available (12.5 MB)",
            Some(UpdateCommand::Download),
        ),
        (
            UpdateState::Downloading {
                done: 2_500_000,
                total: Some(12_500_000),
            },
            "Downloading 2.5 of 12.5 MB",
            None,
        ),
        (
            UpdateState::Downloading {
                done: 2_500_000,
                total: None,
            },
            "Downloading 2.5 MB",
            None,
        ),
        (
            UpdateState::Ready(staged.clone()),
            "Ready to install",
            Some(UpdateCommand::Install),
        ),
        (
            UpdateState::InstallFailed {
                staged,
                error: UpdateError::Install("technical English".into()),
            },
            "Couldn’t install the update. Try again.",
            Some(UpdateCommand::Install),
        ),
        (UpdateState::Installed, "Update installed", None),
        (
            UpdateState::Failed(UpdateError::Network("technical English".into())),
            "Couldn’t update. Try again.",
            Some(UpdateCommand::Check),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let status = if language == Language::Vietnamese {
            vietnamese[index]
        } else {
            status
        };
        cx.update(|cx| settings.update(cx, |view, cx| view.set_update_state(state, cx)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            if status.is_empty() {
                assert!(window.try_find("update-state").is_none());
            } else {
                assert_eq!(window.find("update-state").label(), Some(status));
            }
            let before = commands.borrow().len();
            if let Some(command) = action {
                window.click("update-action", cx);
                assert_eq!(commands.borrow().len(), before + 1);
                assert_eq!(commands.borrow().last(), Some(&command));
            } else {
                assert!(window.try_find("update-action").is_none());
                assert_eq!(commands.borrow().len(), before);
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn copy_diagnostics_button_puts_the_text_on_the_clipboard_and_shows_a_toast(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (handle, _dir) = open(cx, Channel::Production);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-copy-diagnostics").label(),
            Some("Copy information for support")
        );
        window.click("settings-copy-diagnostics", cx);
        assert!(
            cx.read_from_clipboard().is_none(),
            "OS version lookup and copy should run off the UI click handler"
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert!(copied.contains(env!("CARGO_PKG_VERSION")), "{copied}");
        assert!(copied.contains("no video loaded"), "{copied}");
        if cfg!(target_os = "macos") {
            assert!(copied.contains("OS version: "), "{copied}");
        }
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-message").label(),
            Some("Copied. Paste it into your message to us.")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn time_unit_and_theme_radios_exist_under_language_and_persist(cx: &mut TestAppContext) {
    use vaio_core::{domain::time::TimeUnit, settings::ThemePreference};
    cx.update(gpui_kit::init);
    let (handle, dir) = open(cx, Channel::Production);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        let lang_bottom = window.find("settings-vi").bounds().bottom();
        for id in [
            "settings-unit-seconds",
            "settings-unit-ms",
            "settings-theme-system",
            "settings-theme-light",
            "settings-theme-dark",
        ] {
            let radio = window.find(id);
            assert!(radio.visible(), "{id} should be visible");
            assert!(
                radio.bounds().origin.y >= lang_bottom,
                "{id} should sit under Language"
            );
        }

        assert_eq!(
            window.find("time-unit-label").label(),
            Some("Smallest time unit")
        );
        assert_eq!(
            window.find("settings-unit-seconds").label(),
            Some("Seconds")
        );
        assert_eq!(
            window.find("settings-unit-ms").label(),
            Some("Milliseconds")
        );
        assert_eq!(window.find("theme-label").label(), Some("Theme"));
        assert_eq!(window.find("settings-theme-system").label(), Some("System"));
        assert_eq!(window.find("settings-theme-light").label(), Some("Light"));
        assert_eq!(window.find("settings-theme-dark").label(), Some("Dark"));

        assert_eq!(window.find("settings-unit-seconds").checked(), Some(true));
        assert_ne!(window.find("settings-unit-ms").checked(), Some(true));
        assert_eq!(window.find("settings-theme-system").checked(), Some(true));

        window.click("settings-unit-ms", cx);
        assert_eq!(window.find("settings-unit-ms").checked(), Some(true));
        assert_ne!(window.find("settings-unit-seconds").checked(), Some(true));
        assert_eq!(SettingsStore::load(&dir).time_unit, TimeUnit::Milliseconds);

        window.click("settings-theme-dark", cx);
        assert_eq!(window.find("settings-theme-dark").checked(), Some(true));
        assert_eq!(SettingsStore::load(&dir).theme, ThemePreference::Dark);

        window.click("settings-vi", cx);
        assert_eq!(window.find("settings-unit-ms").checked(), Some(true));
        assert_eq!(window.find("settings-theme-dark").checked(), Some(true));
        assert_eq!(
            window.find("time-unit-label").label(),
            Some("Đơn vị thời gian nhỏ nhất")
        );
        assert_eq!(window.find("settings-unit-seconds").label(), Some("Giây"));
        assert_eq!(window.find("settings-unit-ms").label(), Some("Mili giây"));
        assert_eq!(window.find("theme-label").label(), Some("Giao diện"));
        assert_eq!(
            window.find("settings-theme-system").label(),
            Some("Theo hệ thống")
        );
        assert_eq!(window.find("settings-theme-light").label(), Some("Sáng"));
        assert_eq!(window.find("settings-theme-dark").label(), Some("Tối"));
    })
    .unwrap();
    let saved = SettingsStore::load(&dir);
    assert_eq!(saved.language, Some(Language::Vietnamese));
    assert_eq!(saved.time_unit, TimeUnit::Milliseconds);
    assert_eq!(saved.theme, ThemePreference::Dark);
}

#[gpui_kit::test]
fn settings_view_exposes_and_updates_time_unit_and_theme(cx: &mut TestAppContext) {
    use vaio_core::{domain::time::TimeUnit, settings::ThemePreference, update::UpdateState};
    use vaio_desktop::ui::settings::SettingsView;
    cx.update(gpui_kit::init);
    let dir = directory();
    let (handle, view) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(960.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|cx| {
                    SettingsView::new(
                        SettingsStore::new(&dir),
                        Channel::Development,
                        UpdateState::Idle,
                        |_, _, _| {},
                        cx,
                    )
                })
            },
        )
        .unwrap()
    });
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(view.read(cx).time_unit(), TimeUnit::Seconds);
        assert_eq!(view.read(cx).theme(), ThemePreference::System);
        assert!(view.update(cx, |v, cx| v.choose_time_unit(TimeUnit::Milliseconds, cx)));
        assert!(view.update(cx, |v, cx| v.choose_theme(
            ThemePreference::Light,
            window,
            cx
        )));
        assert_eq!(view.read(cx).time_unit(), TimeUnit::Milliseconds);
        assert_eq!(view.read(cx).theme(), ThemePreference::Light);
    })
    .unwrap();
    let saved = SettingsStore::load(&dir);
    assert_eq!(saved.time_unit, TimeUnit::Milliseconds);
    assert_eq!(saved.theme, ThemePreference::Light);
}

#[gpui_kit::test]
fn failed_save_keeps_previous_time_unit_and_theme(cx: &mut TestAppContext) {
    use vaio_core::{domain::time::TimeUnit, settings::ThemePreference, update::UpdateState};
    use vaio_desktop::ui::settings::SettingsView;
    cx.update(gpui_kit::init);
    let dir = directory();
    let (handle, view) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(960.), px(600.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|cx| {
                    SettingsView::new(
                        SettingsStore::new(&dir),
                        Channel::Development,
                        UpdateState::Idle,
                        |_, _, _| {},
                        cx,
                    )
                })
            },
        )
        .unwrap()
    });
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "blocked").unwrap();
    cx.update_window(handle, |_, window, cx| {
        assert!(!view.update(cx, |v, cx| v.choose_time_unit(TimeUnit::Milliseconds, cx)));
        assert_eq!(view.read(cx).time_unit(), TimeUnit::Seconds);
        assert!(!view.update(cx, |v, cx| v.choose_theme(
            ThemePreference::Dark,
            window,
            cx
        )));
        assert_eq!(view.read(cx).theme(), ThemePreference::System);
    })
    .unwrap();
    std::fs::remove_file(&dir).unwrap();
}

#[gpui_kit::test]
fn tab_scrolls_uninstall_button_into_view_at_minimum_window_and_150_zoom(cx: &mut TestAppContext) {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(Language::English),
            ..Default::default()
        })
        .unwrap();
    let handle = cx.update(|cx| {
        let zoomed = gpui_kit::component::Theme::global(cx).font_size * 1.5;
        gpui_kit::component::Theme::global_mut(cx).font_size = zoomed;
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(960.), px(600.)),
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
                    let mut view = AppView::with_store(
                        SettingsStore::new(&dir),
                        Channel::Production,
                        state.clone(),
                        window,
                        cx,
                    );
                    view.enable_uninstall(state, cx);
                    view
                })
            },
        )
        .unwrap()
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.render_frame(cx);
        assert!(
            !window.find("settings-uninstall").visible(),
            "uninstall button should start out of view at 960x600 and 150% zoom"
        );
        for _ in 0..20 {
            if window.find("settings-uninstall").focused() == Some(true) {
                break;
            }
            window.press("tab", cx);
        }
        let uninstall = window.find("settings-uninstall");
        let scroll_bounds = window.find("settings-scroll").bounds();
        assert_eq!(uninstall.focused(), Some(true));
        assert!(
            uninstall.visible(),
            "focused uninstall button must be scrolled into view"
        );
        assert!(
            uninstall.bounds().top() >= scroll_bounds.top()
                && uninstall.bounds().bottom() <= scroll_bounds.bottom(),
            "focused uninstall button ({:?}) must lie inside scroll viewport ({:?})",
            uninstall.bounds(),
            scroll_bounds
        );

        for _ in 0..20 {
            if window.find("settings-en").focused() == Some(true) {
                break;
            }
            window.press("tab", cx);
        }
        let en = window.find("settings-en");
        let scroll_bounds = window.find("settings-scroll").bounds();
        assert_eq!(en.focused(), Some(true));
        assert!(
            en.visible()
                && en.bounds().top() >= scroll_bounds.top()
                && en.bounds().bottom() <= scroll_bounds.bottom(),
            "tabbing back to top control must scroll it into view"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn time_unit_and_theme_are_exposed_as_named_radio_groups(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, _dir) = open(cx, Channel::Development);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let groups = window.find_all_by_role(Role::RadioGroup);
        let names: Vec<_> = groups.iter().filter_map(|group| group.label()).collect();
        assert_eq!(names, vec!["Smallest time unit", "Theme"]);

        assert!(window
            .within("settings-time-unit-group")
            .find("settings-unit-seconds")
            .visible());
        assert!(window
            .within("settings-time-unit-group")
            .find("settings-unit-ms")
            .visible());
        assert!(window
            .within("settings-theme-group")
            .find("settings-theme-system")
            .visible());
        assert!(window
            .within("settings-theme-group")
            .find("settings-theme-light")
            .visible());
        assert!(window
            .within("settings-theme-group")
            .find("settings-theme-dark")
            .visible());

        window.click("settings-vi", cx);
        let groups = window.find_all_by_role(Role::RadioGroup);
        let names: Vec<_> = groups.iter().filter_map(|group| group.label()).collect();
        assert_eq!(names, vec!["Đơn vị thời gian nhỏ nhất", "Giao diện"]);
    })
    .unwrap();
}

fn open_zoomed(
    cx: &mut TestAppContext,
    language: Language,
    zoom: f32,
    with_uninstall: bool,
) -> (gpui_kit::AnyWindowHandle, Directory) {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let handle = cx.update(|cx| {
        let zoomed = gpui_kit::component::Theme::default().font_size * zoom;
        gpui_kit::component::Theme::global_mut(cx).font_size = zoomed;
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(960.), px(600.)),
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
                    let mut view = AppView::with_store(
                        SettingsStore::new(&dir),
                        Channel::Production,
                        state.clone(),
                        window,
                        cx,
                    );
                    if with_uninstall {
                        view.enable_uninstall(state, cx);
                    }
                    view
                })
            },
        )
        .unwrap()
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.render_frame(cx);
    })
    .unwrap();
    (handle, dir)
}

fn block_save(dir: &Directory) {
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
    std::fs::write(dir, "blocked").unwrap();
}

#[gpui_kit::test]
fn failed_save_shows_error_visible_without_scrolling_at_min_window_and_150_zoom(
    cx: &mut TestAppContext,
) {
    for target in ["settings-en", "settings-unit-ms"] {
        cx.update(gpui_kit::init);
        let (handle, dir) = open_zoomed(cx, Language::Vietnamese, 1.5, false);
        block_save(&dir);
        cx.update_window(handle, |_, window, cx| {
            window.click(target, cx);
            let error = window.find("settings-error");
            let scroll = window.find("settings-scroll");
            assert!(
                error.visible(),
                "settings-error after clicking {target} must be visible without scrolling"
            );
            assert!(
                error.bounds().top() >= scroll.bounds().top()
                    && error.bounds().bottom() <= scroll.bounds().bottom(),
                "settings-error ({:?}) after clicking {target} must lie inside settings-scroll ({:?})",
                error.bounds(),
                scroll.bounds()
            );
        })
        .unwrap();
        std::fs::remove_file(&dir).unwrap();
    }
}

#[gpui_kit::test]
fn settings_scroll_draws_one_vertical_scrollbar_without_a_second_dialog_scrollbar(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestEventExt;
    for zoom in [1.25, 1.5] {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::component::Theme::set_scrollbar_mode(
                gpui_kit::component::scroll::ScrollbarMode::Always,
                cx,
            );
        });
        let (handle, _dir) = open_zoomed(cx, Language::English, zoom, true);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let scroll_bounds = window.find("settings-scroll").bounds();
            let surface_bounds = window.find("surface").bounds();
            let initial_top = window.find("language-label").bounds().top();

            // Clicking the trailing edge of the outer Dialog surface must not scroll a second scrollbar.
            let outer_edge = gpui_kit::point(
                surface_bounds.right() - px(5.),
                scroll_bounds.bottom() - px(20.),
            );
            window.pointer_down(outer_edge, gpui_kit::MouseButton::Left, cx);
            window.pointer_up(outer_edge, gpui_kit::MouseButton::Left, cx);
            assert_eq!(
                window.find("language-label").bounds().top(),
                initial_top,
                "enclosing Dialog must not draw a second scrollbar at {zoom}x zoom"
            );

            // Clicking the trailing edge of settings-scroll must drag/jump its vertical scrollbar.
            window.click_at(
                "settings-scroll",
                gpui_kit::point(
                    scroll_bounds.size.width - px(5.),
                    scroll_bounds.size.height - px(20.),
                ),
                cx,
            );
            assert!(
                window.find("language-label").bounds().top() < initial_top,
                "clicking settings-scroll trailing edge should scroll via its vertical scrollbar at {zoom}x zoom"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn failed_time_unit_and_theme_saves_show_setting_specific_messages_in_both_languages(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    for (language, lang_msg, unit_msg, theme_msg) in [
        (
            Language::English,
            "Couldn’t save your language. Try again.",
            "Couldn’t save the time unit. Try again.",
            "Couldn’t save the theme. Try again.",
        ),
        (
            Language::Vietnamese,
            "Không thể lưu ngôn ngữ. Hãy thử lại.",
            "Không thể lưu đơn vị thời gian. Hãy thử lại.",
            "Không thể lưu giao diện. Hãy thử lại.",
        ),
    ] {
        let (handle, dir) = open_zoomed(cx, language, 1.0, false);
        block_save(&dir);
        let lang_target = if language == Language::English {
            "settings-vi"
        } else {
            "settings-en"
        };
        cx.update_window(handle, |_, window, cx| {
            window.click(lang_target, cx);
            assert_eq!(window.find("settings-error").label(), Some(lang_msg));

            window.click("settings-unit-ms", cx);
            assert_eq!(window.find("settings-error").label(), Some(unit_msg));

            window.click("settings-theme-dark", cx);
            assert_eq!(window.find("settings-error").label(), Some(theme_msg));
        })
        .unwrap();
        std::fs::remove_file(&dir).unwrap();
    }
}

#[gpui_kit::test]
fn choosing_a_theme_in_settings_changes_the_appearance_at_once(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme, ThemeMode};
    cx.update(gpui_kit::init);
    let (handle, _dir) = open(cx, Channel::Development);
    for (radio, mode) in [
        ("settings-theme-dark", ThemeMode::Dark),
        ("settings-theme-light", ThemeMode::Light),
        ("settings-theme-dark", ThemeMode::Dark),
        // The test platform reports a light system.
        ("settings-theme-system", ThemeMode::Light),
    ] {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(radio, cx);
        })
        .unwrap();
        cx.update(|cx| assert_eq!(cx.theme().mode, mode, "after choosing {radio}"));
    }
}

#[gpui_kit::test]
fn a_theme_that_could_not_be_saved_is_not_applied(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme, ThemeMode};
    cx.update(gpui_kit::init);
    let (handle, dir) = open(cx, Channel::Development);
    block_save(&dir);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("settings-theme-dark", cx);
        assert_eq!(cx.theme().mode, ThemeMode::Light);
    })
    .unwrap();
    std::fs::remove_file(&dir).unwrap();
}

#[gpui_kit::test]
fn a_stored_dark_theme_is_applied_at_start_up(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme, ThemeMode};
    use vaio_core::settings::ThemePreference;
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(Language::English),
            theme: ThemePreference::Dark,
            ..Default::default()
        })
        .unwrap();
    cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
            let state = cx.new(|_| {
                vaio_desktop::state::AppState::new(runtime.handle().clone(), None, receiver)
            });
            cx.new(|cx| {
                AppView::with_store(
                    SettingsStore::new(&dir),
                    Channel::Development,
                    state,
                    window,
                    cx,
                )
            })
        })
        .unwrap();
    });
    cx.update(|cx| {
        assert_eq!(cx.theme().mode, ThemeMode::Dark);
        assert!(cx.theme().overlay.a >= 0.6, "{}", cx.theme().overlay.a);
    });
}

#[gpui_kit::test]
fn copy_diagnostics_includes_state_latest_failure(cx: &mut TestAppContext) {
    use vaio_core::{
        domain::job::{DurationEvidence, FailureKind, FailureStage, JobId, JobState},
        ports::events::{FailureReport, JobEvent},
    };

    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let dir = directory();
    SettingsStore::new(&dir)
        .save(&Settings {
            language: Some(Language::English),
            ..Default::default()
        })
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut rx = Some(rx);
    let handle = cx.update(|cx| {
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
                let state = cx.new(|_| {
                    vaio_desktop::state::AppState::new(
                        runtime.handle().clone(),
                        None,
                        rx.take().unwrap(),
                    )
                });
                cx.new(|cx| {
                    AppView::with_store(
                        SettingsStore::new(&dir),
                        Channel::Development,
                        state,
                        window,
                        cx,
                    )
                })
            },
        )
        .unwrap()
        .0
    });
    tx.send(JobEvent::StateChanged(JobId(1), JobState::Failed))
        .unwrap();
    tx.send(JobEvent::Failed(
        JobId(1),
        FailureReport {
            message: "export duration differs".into(),
            kind: FailureKind::DurationMismatch,
            stage: FailureStage::Verification,
            duration: Some(DurationEvidence {
                expected_ms: 15_000,
                measured_ms: 16_074,
                lower_ms: 14_866,
                upper_ms: 15_133,
            }),
            rejected_command: false,
        },
    ))
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.render_frame(cx);
        window.click("settings-copy-diagnostics", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert!(
            copied.contains(concat!(
                "stage: verification\nreason: duration_mismatch\n",
                "expected_ms: 15000\nmeasured_ms: 16074\nlower_ms: 14866\nupper_ms: 15133\n",
            )),
            "{copied}"
        );
    });
}

#[gpui_kit::test]
fn a_long_option_name_gets_its_own_width_and_settings_is_titled_once(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, _dir) = open(cx, Channel::Production);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("settings-vi", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let system = window.find("settings-theme-system").bounds();
        let light = window.find("settings-theme-light").bounds();
        assert!(system.size.width > light.size.width, "{system:?} {light:?}");
        assert!(system.right() <= light.left(), "{system:?} {light:?}");
        assert_eq!(window.find("modal-title").label(), Some("Cài đặt"));
        assert!(window.try_find("settings-title").is_none());
    })
    .unwrap();
}
