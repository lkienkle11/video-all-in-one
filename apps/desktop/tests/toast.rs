use gpui_kit::component::{IconNamed, WindowExt};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    px, size, Anchor, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc};
use vaio_core::{
    domain::job::{JobId, JobState},
    i18n::{tr, tr_fmt, Language, Text},
    ports::{
        events::{EventSender, JobEvent},
        JobStore,
    },
    services::job_scheduler::{JobScheduler, Limits},
    settings::Settings,
    update::UpdateState,
};
use vaio_desktop::{
    state::AppState,
    ui::{
        settings::SettingsView,
        toast::{notify, notify_titled, ToastLevel, TOAST_PLACEMENT},
        workspace::WorkspaceView,
    },
};
use vaio_media::{export_runner::FfmpegExportRunner, ffmpeg::FfmpegPaths};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};
use vaio_storage::{Database, SqliteJobStore};

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| Runtime::new().unwrap())
}

fn tools() -> FfmpegPaths {
    FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    }
}

fn directory(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vaio-toast-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Harness {
    handle: gpui_kit::AnyWindowHandle,
    view: Entity<WorkspaceView>,
    state: Entity<AppState>,
    events: mpsc::UnboundedSender<JobEvent>,
    store: Arc<dyn JobStore>,
    dir: PathBuf,
}

/// A workspace window with a real job store, a scheduler that never runs jobs, and tools.
fn open(cx: &mut TestAppContext, language: Language) -> Harness {
    open_with(cx, language, |_| {})
}

/// Like `open`, but `prepare` changes the state before the window exists.
fn open_with(
    cx: &mut TestAppContext,
    language: Language,
    prepare: impl FnOnce(&mut AppState),
) -> Harness {
    cx.update(gpui_kit::init);
    let dir = directory("work");
    let store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let (tx, rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        Arc::new(JobScheduler::new(
            store.clone(),
            Arc::new(FfmpegExportRunner::new(store.clone(), tools())),
            EventSender(tx.clone()),
            Limits {
                downloads: 0,
                encodes: 0,
            },
        ))
    };
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let (handle, view, state) = cx.update(|cx| {
        let state = cx.new(|_| {
            let mut state = AppState::new(runtime().handle().clone(), Some(tools()), rx)
                .with_scheduler(scheduler)
                .with_job_store(store.clone());
            prepare(&mut state);
            state
        });
        let settings = cx.new(|cx| {
            SettingsView::new(
                settings_store,
                Channel::Development,
                UpdateState::Idle,
                |_, _, _| {},
                cx,
            )
        });
        let shared = state.clone();
        let (handle, view) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1400.), px(1600.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| WorkspaceView::with_audio(state, settings, false, window, cx)),
        )
        .unwrap();
        (handle, view, shared)
    });
    cx.run_until_parked();
    Harness {
        handle,
        view,
        state,
        events: tx,
        store,
        dir,
    }
}

fn show(cx: &mut TestAppContext, harness: &Harness, level: ToastLevel, message: &'static str) {
    cx.update_window(harness.handle, |_, window, cx| {
        notify(window, cx, level, message)
    })
    .unwrap();
    cx.run_until_parked();
}

fn toast_count(cx: &mut TestAppContext, harness: &Harness) -> usize {
    cx.update_window(harness.handle, |_, window, cx| {
        window.notifications(cx).len()
    })
    .unwrap()
}

fn label(cx: &mut TestAppContext, harness: &Harness, id: &str) -> Option<String> {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(id.to_owned())
            .map(|element| element.label().unwrap_or_default().to_owned())
    })
    .unwrap()
}

async fn sleep(ms: u64) {
    runtime()
        .spawn(async move { tokio::time::sleep(Duration::from_millis(ms)).await })
        .await
        .unwrap();
}

async fn wait_label(cx: &mut TestAppContext, harness: &Harness, id: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if let Some(text) = label(cx, harness, id) {
            return text;
        }
        assert!(Instant::now() < deadline, "no element {id}");
        sleep(10).await;
    }
}

fn click(cx: &mut TestAppContext, harness: &Harness, id: &'static str) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_into(cx: &mut TestAppContext, harness: &Harness, id: String, text: &str) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.press("secondary-a", cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Creates a short fixture and adds it as the selected source with one valid row.
async fn add_source_with_row(cx: &mut TestAppContext, harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.join(name);
    let target = path.clone();
    runtime()
        .spawn_blocking(move || {
            let output = std::process::Command::new(tools().ffmpeg)
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x240:rate=25",
                    "-t",
                    "4",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&target)
                .output()
                .unwrap();
            assert!(output.status.success());
        })
        .await
        .unwrap();
    let task = cx
        .update_window(harness.handle, |_, window, cx| {
            harness.view.update(cx, |view, cx| {
                view.add_source_path(path.clone(), window, cx)
            })
        })
        .unwrap();
    task.await.unwrap();
    cx.run_until_parked();
    click(cx, harness, "segment-add");
    type_into(cx, harness, "segment-1-start".into(), "0");
    type_into(cx, harness, "segment-1-end".into(), "1");
    path
}

#[test]
fn each_level_has_its_own_icon() {
    let paths: Vec<_> = [
        ToastLevel::Info,
        ToastLevel::Success,
        ToastLevel::Warning,
        ToastLevel::Error,
    ]
    .map(|level| level.icon().path().to_string())
    .into();
    for (index, path) in paths.iter().enumerate() {
        assert!(!path.is_empty());
        assert!(
            !paths[..index].contains(path),
            "icon {path} is used by two levels"
        );
    }
}

#[test]
fn info_and_success_close_by_themselves() {
    assert!(ToastLevel::Info.autohides());
    assert!(ToastLevel::Success.autohides());
}

#[test]
fn warning_and_error_do_not_close_by_themselves() {
    assert!(!ToastLevel::Warning.autohides());
    assert!(!ToastLevel::Error.autohides());
}

#[gpui_kit::test]
fn toasts_appear_at_the_top_right(cx: &mut TestAppContext) {
    assert_eq!(TOAST_PLACEMENT, Anchor::TopRight);
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Info, "Saved");
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let toast = window.find("toast-message");
        assert_eq!(toast.label(), Some("Saved"));
        let bounds = toast.bounds();
        assert!(bounds.origin.x > px(700.), "{bounds:?} is not on the right");
        assert!(bounds.origin.y < px(300.), "{bounds:?} is not at the top");
    })
    .unwrap();
}

#[gpui_kit::test]
fn toast_title_names_the_video(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    let title = tr_fmt(
        Language::English,
        Text::ToastExportFailedTitle,
        &["Family.mp4"],
    );
    assert_eq!(title, "Cannot export “Family.mp4”");
    cx.update_window(harness.handle, |_, window, cx| {
        notify_titled(
            window,
            cx,
            ToastLevel::Error,
            title.clone(),
            tr(Language::English, Text::SourceErrorNotFound),
        )
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        label(cx, &harness, "toast-title").as_deref(),
        Some("Cannot export “Family.mp4”")
    );
}

#[gpui_kit::test]
fn autohide_closes_info_but_keeps_errors(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Info, "Saved");
    show(cx, &harness, ToastLevel::Error, "Broken");
    assert_eq!(toast_count(cx, &harness), 2);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(toast_count(cx, &harness), 1);
    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some("Broken")
    );
}

#[gpui_kit::test]
async fn export_failure_shows_a_toast_and_no_inline_error(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English);
    let source = add_source_with_row(cx, &harness, "clip.mp4").await;
    std::fs::remove_file(&source).unwrap();
    click(cx, &harness, "export-button");
    let title = wait_label(cx, &harness, "toast-title").await;
    assert_eq!(title, "Cannot export “clip.mp4”");
    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some(tr(Language::English, Text::SourceErrorNotFound))
    );
    assert_eq!(label(cx, &harness, "export-error"), None);
    assert_eq!(label(cx, &harness, "batch-error"), None);
}

#[gpui_kit::test]
async fn unwritable_folder_shows_an_error_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English);
    add_source_with_row(cx, &harness, "clip.mp4").await;
    // A folder below a regular file can never be created.
    let blocker = harness.dir.join("blocker");
    std::fs::write(&blocker, "file").unwrap();
    let folder = blocker.join("out").to_string_lossy().into_owned();
    type_into(cx, &harness, "export-folder".into(), &folder);
    click(cx, &harness, "export-button");
    wait_label(cx, &harness, "toast-title").await;
    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some(tr(Language::English, Text::ExportErrorFolderCreate))
    );
    assert_eq!(label(cx, &harness, "export-error"), None);
}

#[gpui_kit::test]
fn fifty_failed_jobs_are_summarized_in_one_toast(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    for id in 1..=50 {
        for event in [
            JobEvent::StateChanged(JobId(id), JobState::Failed),
            JobEvent::Failed(JobId(id), "disk full".into()),
        ] {
            harness.events.send(event).unwrap();
        }
        cx.run_until_parked();
    }
    assert_eq!(toast_count(cx, &harness), 1);
    assert_eq!(
        label(cx, &harness, "toast-title").as_deref(),
        Some("50 videos could not be exported")
    );
}

#[gpui_kit::test]
fn a_failed_job_toast_names_the_video_and_gives_the_kind_specific_reason(cx: &mut TestAppContext) {
    use vaio_core::domain::{
        export::{CutMode, ExportMode},
        job::{FailureKind, Job, JobKind},
    };
    use vaio_core::ports::storage::StoredJob;
    use vaio_media::export_runner::ExportJobPayload;
    let harness = open(cx, Language::English);
    let stored = StoredJob {
        job: Job::from_parts(
            JobId(77),
            JobKind::Cut,
            JobState::Failed,
            Some("disk full".into()),
            Some(FailureKind::DiskFull),
        ),
        payload: ExportJobPayload {
            source: "/tmp/clip.mp4".into(),
            segments: vec![(0, 1000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            out_dir: "/tmp".into(),
            stem: "clip".into(),
        }
        .to_json()
        .unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    };
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.apply_stored_job(&stored);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        label(cx, &harness, "toast-title").as_deref(),
        Some("Cannot export “clip.mp4”")
    );
    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some(tr(
            Language::English,
            vaio_core::i18n::failure_text(Some(FailureKind::DiskFull))
        ))
    );
}

#[gpui_kit::test]
fn a_failed_job_toast_has_the_kind_specific_reason_when_events_arrive_in_the_scheduler_order(
    cx: &mut TestAppContext,
) {
    use vaio_core::domain::{
        export::{CutMode, ExportMode},
        job::{FailureKind, JobKind},
    };
    use vaio_media::export_runner::ExportJobPayload;

    let harness = open(cx, Language::English);
    let payload = ExportJobPayload {
        source: "/tmp/clip.mp4".into(),
        segments: vec![(0, 1000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        out_dir: "/tmp".into(),
        stem: "clip".into(),
    }
    .to_json()
    .unwrap();
    let id = harness.store.insert(JobKind::Cut, &payload).unwrap();
    harness
        .events
        .send(JobEvent::StateChanged(id, JobState::Queued))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            harness.state.read(cx).jobs()[0].video_name(),
            Some("clip.mp4")
        );
    });

    harness
        .store
        .transition(id, JobState::Running, None)
        .unwrap();
    harness
        .store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )
        .unwrap();
    harness
        .events
        .send(JobEvent::StateChanged(id, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    harness
        .events
        .send(JobEvent::Failed(id, "disk full".into()))
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some(tr(Language::English, Text::ExportFailureDiskFull))
    );
}

#[gpui_kit::test]
fn old_failed_and_finished_jobs_do_not_toast_when_the_window_opens(cx: &mut TestAppContext) {
    let harness = open_with(cx, Language::English, |state| {
        for event in [
            JobEvent::StateChanged(JobId(1), JobState::Failed),
            JobEvent::StateChanged(JobId(2), JobState::Succeeded),
        ] {
            state.apply_event(event);
        }
    });
    // An unrelated change of the state, such as a source being added.
    cx.update(|cx| harness.state.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    assert_eq!(toast_count(cx, &harness), 0);
}

#[gpui_kit::test]
fn one_new_failure_is_named_even_when_an_old_failed_job_is_in_the_history(cx: &mut TestAppContext) {
    use vaio_core::domain::{
        export::{CutMode, ExportMode},
        job::{FailureKind, Job, JobKind},
    };
    use vaio_core::ports::storage::StoredJob;
    use vaio_media::export_runner::ExportJobPayload;
    // A job that failed in an earlier run is already in the history when the window opens.
    let harness = open_with(cx, Language::English, |state| {
        state.apply_event(JobEvent::StateChanged(JobId(1), JobState::Failed));
    });
    let stored = StoredJob {
        job: Job::from_parts(
            JobId(77),
            JobKind::Cut,
            JobState::Failed,
            Some("disk full".into()),
            Some(FailureKind::DiskFull),
        ),
        payload: ExportJobPayload {
            source: "/tmp/Family.mp4".into(),
            segments: vec![(0, 1000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            out_dir: "/tmp".into(),
            stem: "Family".into(),
        }
        .to_json()
        .unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    };
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.apply_stored_job(&stored);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        label(cx, &harness, "toast-title").as_deref(),
        Some("Cannot export “Family.mp4”"),
        "the old failure must not turn this into a count"
    );
}

#[gpui_kit::test]
fn one_new_success_says_one_export_finished_even_after_earlier_successes(cx: &mut TestAppContext) {
    let harness = open_with(cx, Language::English, |state| {
        state.apply_event(JobEvent::StateChanged(JobId(1), JobState::Succeeded));
    });
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.apply_event(JobEvent::StateChanged(JobId(2), JobState::Succeeded));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        label(cx, &harness, "toast-title").as_deref(),
        Some(tr(
            Language::English,
            vaio_core::i18n::Text::ToastExportDoneTitle
        ))
    );
}
