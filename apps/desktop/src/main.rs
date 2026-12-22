#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{AnyWindowHandle, App, AppContext, Entity, Global, QuitMode, Window};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    runtime::{Handle, Runtime},
    sync::mpsc,
};
use vaio_core::i18n::{tr, Language, Text};
use vaio_core::{
    domain::tool::Tool,
    ports::{events::EventSender, JobStore},
    services::job_scheduler::{JobScheduler, Limits},
};
use vaio_desktop::app::AppView;
use vaio_desktop::assets::AppAssets;
use vaio_desktop::quit_guard::{
    closing_last_window_quits, confirm_window_close, register_quit_action, should_open_on_reopen,
    Quit,
};
use vaio_desktop::splash;
use vaio_desktop::startup_error::{self, StartupFailure};
use vaio_desktop::state::{AppState, ToolSearch};
use vaio_desktop::update_wiring::UpdateSetup;
use vaio_desktop::window_options::{main_window_options, remember_window_state, restore_window};
use vaio_desktop::window_raise;
use vaio_media::{
    export_runner::{FfmpegExportRunner, ToolPathsCell},
    ffmpeg::FfmpegPaths,
};
use vaio_platform::channel::Channel;
use vaio_platform::{
    binary_resolver,
    paths::data_dir,
    settings_store::SettingsStore,
    single_instance::{self, Claim, Guard},
    window_state_store::WindowStateStore,
};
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
    // One copy per channel. A later one has asked the running copy to show itself and ends here,
    // before any window, splash or database. The guard lives until `main` returns.
    // Requests of later copies wait here until the UI thread serves them.
    let (show_sender, show_requests) = mpsc::unbounded_channel();
    let _instance = match claim_instance(channel, show_sender) {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => return,
        Err(error) => {
            eprintln!("Could not check for a running copy: {error}");
            None
        }
    };
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            let message = format!("Failed to start application runtime: {error}");
            eprintln!("{message}");
            startup_error::show(StartupFailure::other(None, message), channel);
            return;
        }
    };
    let app = gpui_kit::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| {
        if should_open_on_reopen(cx.windows().len()) {
            open_main_window(cx);
        }
    });
    let handle = runtime.handle().clone();
    app.run(move |cx| {
        gpui_kit::init(cx);
        window_raise::serve(show_requests, open_main_window, cx);
        // Both variables do nothing in a release build; the window checks use them.
        splash::enable_window_markers(cx, std::env::var("VAIO_WINDOW_MARKERS").ok().as_deref());
        let delay = splash::debug_delay(std::env::var("VAIO_SPLASH_DELAY_MS").ok().as_deref());
        // The splash opens first and the app data is opened behind it, so the customer sees the
        // start-up from the first moment this process can draw. A reopen from the Dock never
        // shows it.
        splash::begin_startup(
            cx,
            channel,
            AppView::settings_store(channel).read().language,
            move || {
                std::thread::sleep(delay);
                initialize(&handle, channel)
            },
            move |cx, state| finish_start(cx, state, channel),
            move |cx, failure: StartupFailure| {
                eprintln!("Failed to open application data: {}", failure.message());
                if startup_error::open_in(cx, failure, channel) {
                    cx.on_window_closed(|cx, _| {
                        if cx.windows().is_empty() {
                            cx.quit();
                        }
                    })
                    .detach();
                } else {
                    cx.quit();
                }
            },
        );
    });
    // Keep the runtime alive until GPUI has released the workspace and its workers.
    drop(runtime);
}

/// The guard of the only running copy, or `None` when another copy already runs.
fn claim_instance(
    channel: Channel,
    show: mpsc::UnboundedSender<Option<String>>,
) -> std::io::Result<Option<Guard>> {
    let base = vaio_desktop::app::data_base()
        .ok_or_else(|| std::io::Error::other("no absolute application data directory"))?;
    match single_instance::claim(&data_dir(channel, &base))? {
        // The listener runs on its own thread, so it only passes the request on.
        Claim::Primary(instance) => instance
            .listen(move |activation_token| {
                let _ = show.send(activation_token);
            })
            .map(Some),
        Claim::Secondary => Ok(None),
    }
}

/// The app data is open: register the global state and the quit behavior and open the main
/// window.
fn finish_start(cx: &mut App, state: AppState, channel: Channel) -> Option<AnyWindowHandle> {
    let state = cx.new(|_| state);
    cx.set_global(MainWindow {
        channel,
        state: state.clone(),
    });
    // Ending the process does not run the code that stops FFmpeg (on macOS the quit calls
    // `exit`), so running exports are asked to stop first, with a moment for the stop signal.
    let quitting = state.clone();
    cx.on_app_quit(move |cx| {
        quitting.read(cx).cancel_running_jobs();
        cx.background_executor().timer(Duration::from_millis(500))
    })
    .detach();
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
    open_main_window(cx)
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
    let window_store = window_state_store(channel);
    let (placement, display) = restore_window(window_store.read().as_ref(), cx);
    let mut options = main_window_options(channel, tr(language, Text::AppTitle).into(), placement);
    options.display_id = display;
    match gpui_kit::open_window(options, cx, |window, cx| {
        let guarded = state.clone();
        let languages = store.clone();
        let may_close = move |window: &mut Window, cx: &mut App| {
            if !closing_last_window_quits() || cx.windows().len() > 1 {
                return true;
            }
            let running_jobs = guarded.read(cx).running_job_count();
            let language = languages.read().language.unwrap_or(Language::English);
            confirm_window_close(running_jobs, language, window, cx)
        };
        remember_window_state(window_store, placement, may_close, window, cx);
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

fn window_state_store(channel: Channel) -> WindowStateStore {
    vaio_desktop::app::data_base()
        .map(|base| WindowStateStore::new(data_dir(channel, &base)))
        .unwrap_or_else(WindowStateStore::in_memory)
}

fn initialize(runtime: &Handle, channel: Channel) -> Result<AppState, StartupFailure> {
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
        let mut state = AppState::new(runtime.clone(), None, receiver)
            .with_scheduler(scheduler)
            .with_job_store(store)
            .with_tool_search(tools, ToolSearch::from_env());
        for stored in jobs {
            state.apply_stored_job(&stored);
        }
        Ok(state)
    })
}
