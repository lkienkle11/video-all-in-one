#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{AnyWindowHandle, App, AppContext, Entity, Global, QuitMode};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tokio::{runtime::Runtime, sync::mpsc};
use vaio_core::i18n::{tr, Language, Text};
use vaio_core::{
    domain::tool::Tool,
    ports::{events::EventSender, JobStore},
    services::job_scheduler::{JobScheduler, Limits},
};
use vaio_desktop::app::AppView;
use vaio_desktop::quit_guard::{
    closing_last_window_quits, confirm_window_close, register_quit_action, should_open_on_reopen,
    Quit,
};
use vaio_desktop::splash;
use vaio_desktop::startup_error::{self, StartupFailure};
use vaio_desktop::state::{AppState, ToolSearch};
use vaio_desktop::update_wiring::UpdateSetup;
use vaio_desktop::window_options::main_window_options;
use vaio_media::{
    export_runner::{FfmpegExportRunner, ToolPathsCell},
    ffmpeg::FfmpegPaths,
};
use vaio_platform::channel::Channel;
use vaio_platform::{binary_resolver, paths::data_dir, settings_store::SettingsStore};
use vaio_storage::{Database, SqliteJobStore};

fn main() {
    if let Some(code) = vaio_platform::update::handle_apply_update(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    let channel = Channel::current();
    // The helper of an uninstall: it waits for the app that started it, deletes its data when
    // asked, removes the app and never opens a window.
    if let Some(code) = vaio_platform::uninstall::handle_finish_uninstall(
        std::env::args_os().skip(1),
        channel,
        vaio_desktop::app::data_base().as_deref(),
    ) {
        std::process::exit(code);
    }
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            let message = format!("Failed to start application runtime: {error}");
            eprintln!("{message}");
            startup_error::show(StartupFailure::other(None, message), channel);
            return;
        }
    };
    let state = match initialize(&runtime, channel) {
        Ok(state) => state,
        Err(failure) => {
            eprintln!("Failed to open application data: {}", failure.message());
            startup_error::show(failure, channel);
            return;
        }
    };
    let app = gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| {
        if should_open_on_reopen(cx.windows().len()) {
            open_main_window(cx);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        let state = cx.new(|_| state);
        cx.set_global(MainWindow {
            channel,
            state: state.clone(),
        });
        let store = AppView::settings_store(channel);
        register_quit_action(
            state,
            open_main_window,
            move || store.read().language.unwrap_or(Language::English),
            |cx| cx.quit(),
            cx,
        );
        if closing_last_window_quits() {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.dispatch_action(&Quit);
                }
            })
            .detach();
        }
        // The splash covers the start-up of this process only; it stays at least a second and
        // closes when the main window is open. A reopen from the Dock never shows it.
        let splash = splash::open_splash(
            cx,
            channel,
            AppView::settings_store(channel).read().language,
        );
        let shown = Instant::now();
        if open_main_window(cx).is_none() {
            if let Some(splash) = splash {
                let _ = splash.update(cx, |_, window, _| window.remove_window());
            }
            cx.quit();
        } else if let Some(splash) = splash {
            splash::close_after_minimum(cx, splash, shown.elapsed());
        }
    });
    // Keep the runtime alive until GPUI has released the workspace and its workers.
    drop(runtime);
}

struct MainWindow {
    channel: Channel,
    state: Entity<AppState>,
}

impl Global for MainWindow {}

fn open_main_window(cx: &mut App) -> Option<AnyWindowHandle> {
    let MainWindow { channel, state } = cx.try_global::<MainWindow>()?;
    let (channel, state) = (*channel, state.clone());
    let store = AppView::settings_store(channel);
    let language = store.read().language.unwrap_or(Language::English);
    let options = main_window_options(channel, tr(language, Text::AppTitle).into());
    match gpui_kit::open_window(options, cx, |window, cx| {
        if closing_last_window_quits() {
            let state = state.clone();
            let store = store.clone();
            window.on_window_should_close(cx, move |window, cx| {
                if cx.windows().len() > 1 {
                    return true;
                }
                let running_jobs = state.read(cx).running_job_count();
                let language = store.read().language.unwrap_or(Language::English);
                confirm_window_close(running_jobs, language, window, cx)
            });
        }
        let updates = match vaio_desktop::app::data_base() {
            Some(base) => UpdateSetup::for_app(channel, data_dir(channel, &base)),
            None => UpdateSetup::disabled(),
        };
        cx.new(|cx| {
            let mut view = AppView::with_updates(
                store,
                channel,
                state.clone(),
                updates,
                |cx| cx.quit(),
                window,
                cx,
            );
            view.enable_uninstall(state, cx);
            view
        })
    }) {
        Ok((window, _)) => Some(window),
        Err(error) => {
            eprintln!("Failed to open application window: {error:#}");
            None
        }
    }
}

fn initialize(runtime: &Runtime, channel: Channel) -> Result<AppState, StartupFailure> {
    let base = vaio_desktop::app::data_base()
        .ok_or_else(|| StartupFailure::other(None, "no absolute application data directory"))?;
    let directory = data_dir(channel, &base);
    runtime.block_on(async {
        let (store, tools) = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&directory).map_err(|error| {
                StartupFailure::other(Some(directory.clone()), error.to_string())
            })?;
            let database = Database::open(&directory.join("jobs.db"))
                .map_err(|error| StartupFailure::database(directory.clone(), error))?;
            let store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(database));
            // An empty executable is deliberately unusable. Missing tools must not block the shell.
            // The folder the user chose last time is searched before the PATH.
            let tool_dir = SettingsStore::load(&directory).tool_dir;
            let bundled = std::env::current_exe()
                .ok()
                .and_then(|exe| binary_resolver::bundled_tool_dir(&exe, std::env::consts::OS));
            let path = std::env::var_os("PATH");
            let find = |tool| {
                binary_resolver::resolve_in_with_bundled(
                    tool,
                    bundled.as_deref(),
                    tool_dir.as_deref(),
                    path.as_deref(),
                )
                .unwrap_or_else(|_| PathBuf::new())
            };
            let ffmpeg = find(Tool::Ffmpeg);
            let ffprobe = find(Tool::Ffprobe);
            Ok::<_, StartupFailure>((store, ToolPathsCell::new(FfmpegPaths { ffmpeg, ffprobe })))
        })
        .await
        .map_err(|error| StartupFailure::other(None, error.to_string()))??;
        let (sender, receiver) = mpsc::unbounded_channel();
        let runner = Arc::new(FfmpegExportRunner::with_shared_tools(
            store.clone(),
            tools.clone(),
        ));
        let scheduler = Arc::new(JobScheduler::new(
            store.clone(),
            runner,
            EventSender(sender),
            Limits::default(),
        ));
        if let Err(error) = scheduler.recover().await {
            eprintln!("Could not recover all jobs: {error}");
        }
        let list_folder = data_dir(channel, &base);
        let list_store = store.clone();
        let jobs = tokio::task::spawn_blocking(move || list_store.list())
            .await
            .map_err(|error| StartupFailure::other(None, error.to_string()))?
            .map_err(|error| StartupFailure::other(Some(list_folder), error.to_string()))?;
        let mut state = AppState::new(runtime.handle().clone(), None, receiver)
            .with_scheduler(scheduler)
            .with_job_store(store)
            .with_tool_search(tools, ToolSearch::from_env());
        for stored in jobs {
            state.apply_stored_job(&stored);
        }
        Ok(state)
    })
}
