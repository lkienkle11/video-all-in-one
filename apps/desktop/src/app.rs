use crate::{
    quit_guard::set_quit_menu,
    state::AppState,
    ui::{
        language_modal::LanguageModal, missing_tools::ensure_tools, settings::SettingsView, theme,
        uninstall, update_error::show_update_error, workspace::WorkspaceView,
    },
    update_wiring::{UpdateController, UpdateSetup},
};
use gpui_kit::{App, AppContext, Context, Entity, IntoElement, Render, Window};
use std::rc::Rc;
use vaio_core::update::UpdateState;
use vaio_platform::{channel::Channel, paths::data_dir, settings_store::SettingsStore};

pub struct AppView {
    workspace: Entity<WorkspaceView>,
    settings: Entity<SettingsView>,
    channel: Channel,
}

impl AppView {
    pub fn with_store(
        store: SettingsStore,
        channel: Channel,
        state: Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_updates(
            store,
            channel,
            state,
            UpdateSetup::disabled(),
            |cx| cx.quit(),
            window,
            cx,
        )
    }

    /// Like `with_store`, with the update service to run and what to do when an install asks
    /// the app to restart. Without a production channel the service is never touched.
    pub fn with_updates(
        store: SettingsStore,
        channel: Channel,
        state: Entity<AppState>,
        mut setup: UpdateSetup,
        on_restart: impl Fn(&mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The development channel never touches the update service.
        if !channel.updates_enabled() {
            setup.driver = None;
            setup.start_check = false;
        }
        let data_dir = setup.data_dir.take();
        let start_check = setup.start_check;
        let controller = UpdateController::new(&mut setup, &state, Rc::new(on_restart), cx);
        let callback = controller.clone();
        let settings = cx.new(|cx| {
            SettingsView::new(
                store,
                channel,
                UpdateState::Idle,
                move |command, window, cx| callback.command(command, window, cx),
                cx,
            )
        });
        controller.attach(settings.downgrade());
        theme::install(cx);
        theme::apply(settings.read(cx).theme(), Some(window), cx);
        let preferences = settings.clone();
        cx.observe_window_appearance(window, move |_, window, cx| {
            theme::follow_system(preferences.read(cx).theme(), window, cx);
        })
        .detach();
        let mut menu_language = settings.read(cx).language();
        cx.observe(&settings, move |_, settings, cx| {
            let language = settings.read(cx).language();
            if language != menu_language {
                set_quit_menu(language, cx);
                menu_language = language;
            }
        })
        .detach();
        if let Some(data_dir) = data_dir {
            // Settle an interrupted swap first, then tell the user what the helper left behind.
            vaio_platform::update::recover_interrupted_update(&data_dir);
            let settings = settings.clone();
            cx.defer_in(window, move |_, window, cx| {
                let language = settings.read(cx).language();
                show_update_error(&data_dir, language, window, cx);
            });
        }
        if start_check {
            cx.defer_in(window, move |_, window, cx| {
                controller.check_at_start(window, cx)
            });
        }
        window.set_window_title(vaio_core::i18n::tr(
            settings.read(cx).language(),
            vaio_core::i18n::Text::AppTitle,
        ));
        // Opened first, so the language choice, when needed, is shown on top of it.
        let (tool_state, tool_settings) = (state.clone(), settings.clone());
        cx.defer_in(window, move |_, window, cx| {
            ensure_tools(&tool_state, &tool_settings, window, cx);
        });
        if settings.read(cx).needs_language_choice() {
            let settings = settings.clone();
            cx.defer_in(window, move |_, window, cx| {
                LanguageModal::open(settings, window, cx)
            });
        }
        let workspace = cx.new(|cx| WorkspaceView::new(state, settings.clone(), window, cx));
        Self {
            workspace,
            settings,
            channel,
        }
    }

    /// Shows the Uninstall button in Settings. Only the real application calls this; the
    /// windows of tests never offer an uninstall.
    pub fn enable_uninstall(&mut self, state: Entity<AppState>, cx: &mut Context<Self>) {
        let channel = self.channel;
        let handler = Rc::new(move |language, window: &mut Window, cx: &mut App| {
            let running = state.read(cx).running_job_count();
            uninstall::open(
                window,
                cx,
                language,
                running,
                uninstall::real_runner(channel),
                |cx| cx.quit(),
            );
        });
        self.settings
            .update(cx, |settings, cx| settings.set_uninstall(handler, cx));
    }

    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let channel = Channel::current();
        Self::with_store(Self::settings_store(channel), channel, state, window, cx)
    }

    pub fn settings_store(channel: Channel) -> SettingsStore {
        data_base()
            .map(|base| SettingsStore::new(data_dir(channel, &base)))
            .unwrap_or_else(SettingsStore::in_memory)
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.workspace.clone()
    }
}

pub fn data_base() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|home| std::path::PathBuf::from(home).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        });
    base.filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::AppView;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{px, size, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions};

    #[gpui_kit::test]
    fn window_opens_with_app_view(cx: &mut TestAppContext) {
        struct Directory(std::path::PathBuf);
        impl Drop for Directory {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = Directory(std::env::temp_dir().join(
            format!("vaio-app-{}-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
        ));
        cx.update(gpui_kit::init);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (handle, _view) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(640.), px(480.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
                    let state = cx.new(|_| {
                        crate::state::AppState::new(runtime.handle().clone(), None, receiver)
                    });
                    cx.new(|cx| {
                        AppView::with_store(
                            vaio_platform::settings_store::SettingsStore::new(&dir.0),
                            vaio_platform::channel::Channel::Development,
                            state,
                            window,
                            cx,
                        )
                    })
                },
            )
            .expect("open app window")
        });

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("workspace-toolbar").visible());
        })
        .expect("render app window without panic");
        cx.update(|cx| assert_eq!(cx.windows().len(), 1));
    }
}
