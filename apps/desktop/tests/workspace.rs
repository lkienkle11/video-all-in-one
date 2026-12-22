#[path = "workspace/cards.rs"]
mod cards;
#[path = "workspace/column_widths.rs"]
mod column_widths;
#[path = "workspace/empty_queue.rs"]
mod empty_queue;
#[path = "workspace/export_fit.rs"]
mod export_fit;
#[path = "workspace/failure.rs"]
mod failure;
#[path = "workspace/inspector.rs"]
mod inspector;
#[path = "workspace/remove_video.rs"]
mod remove_video;
mod watchdog;

use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};
use gpui_kit::{
    px, size, AppContext, Bounds, Entity, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, TestAppContext, WindowBounds, WindowOptions,
};
use std::{path::PathBuf, sync::OnceLock};
use tokio::{runtime::Runtime, sync::mpsc};
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode},
        job::{FailureKind, FailureStage, Job, JobId, JobKind, JobState},
    },
    i18n::{failure_text, tr, tr_fmt, Language, Text},
    ports::{
        events::{FailureReport, JobEvent},
        storage::StoredJob,
    },
    settings::Settings,
    update::UpdateState,
};
use vaio_desktop::{
    state::AppState,
    ui::{settings::SettingsView, workspace::WorkspaceView},
    window_options::{MIN_WINDOW_HEIGHT_PX, MIN_WINDOW_WIDTH_PX},
};
use vaio_media::{export_runner::ExportJobPayload, ffmpeg::FfmpegPaths};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| Runtime::new().unwrap())
}

fn directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vaio-workspace-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(
    cx: &mut TestAppContext,
    language: Language,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    open_with_tools(
        cx,
        language,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
    )
}

fn open_with_tools(
    cx: &mut TestAppContext,
    language: Language,
    tools: Option<FfmpegPaths>,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    open_with_tools_and_size(cx, language, tools, 1200., 800.)
}

fn open_with_tools_and_size(
    cx: &mut TestAppContext,
    language: Language,
    tools: Option<FfmpegPaths>,
    width: f32,
    height: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    let (window, view, _, tx) = open_with_state(cx, language, tools, width, height);
    (window, view, tx)
}

fn open_with_state(
    cx: &mut TestAppContext,
    language: Language,
    tools: Option<FfmpegPaths>,
    width: f32,
    height: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    Entity<AppState>,
    mpsc::UnboundedSender<JobEvent>,
) {
    let setup = watchdog::phase("setup");
    cx.update(gpui_kit::init);
    let (tx, rx) = mpsc::unbounded_channel();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let store = SettingsStore::new(directory(&format!(
        "settings-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let (window, view, state) = cx.update(|cx| {
        let state = cx.new(|_| AppState::new(runtime().handle().clone(), tools, rx));
        let settings = cx.new(|cx| {
            SettingsView::new(
                store,
                Channel::Development,
                UpdateState::Idle,
                |_, _, _| {},
                cx,
            )
        });
        let (window, view) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| WorkspaceView::with_audio(state.clone(), settings, false, window, cx))
            },
        )
        .unwrap();
        (window, view, state)
    });
    cx.run_until_parked();
    drop(setup);
    (window, view, state, tx)
}

#[gpui_kit::test]
fn workspace_shows_all_six_regions(cx: &mut TestAppContext) {
    let (handle, _, _) = open(cx, Language::English);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "workspace-toolbar",
            "workspace-sources",
            "workspace-preview",
            "workspace-inspector",
            "workspace-timeline",
            "workspace-queue",
        ] {
            assert!(window.find(id).visible(), "{id}");
        }
        assert_eq!(
            window.find("preview-empty").label(),
            Some("Add a file to preview")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn adding_a_local_file_lists_it_with_duration(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open(cx, Language::English);
    let path = directory("source").join("nguồn video.mp4");
    let fixture = path.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=64x48:rate=10",
                    "-t",
                    "1",
                    "-c:v",
                    "libx264"
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    let result = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |view, cx| view.add_source_path(path, window, cx))
        })
        .unwrap()
        .await;
    assert_eq!(result.unwrap().duration.0, 1000);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window
            .elements()
            .iter()
            .any(|element| element.label() == Some("nguồn video.mp4 · 00:00:01")));
        assert!(window.try_find("preview-empty").is_none());
        assert!(window.find("preview-play").visible());
    })
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        let ready = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.find("preview-play").disabled() != Some(true)
                    && window.try_find("preview-status").is_none()
            })
            .unwrap();
        if ready {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "preview did not load: {:?}",
            cx.update_window(handle, |_, window, _| (
                window.find("preview-play").disabled(),
                window
                    .try_find("preview-status")
                    .map(|s| s.label().map(str::to_owned))
            ))
            .unwrap()
        );
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(20)).await })
            .await
            .unwrap();
    }
    let target = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find("preview-seek").bounds();
            let target =
                gpui_kit::point(bounds.origin.x + bounds.size.width * 0.7, bounds.center().y);
            window.pointer_down(target, gpui_kit::MouseButton::Left, cx);
            target
        })
        .unwrap();
    runtime()
        .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(150)).await })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.pointer_up(target, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
    runtime()
        .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(300)).await })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
        window.click("settings-unit-ms", cx);
        window.click("settings-close", cx);
        window.render_frame(cx);
        let text = window.find("preview-position");
        let position = vaio_core::domain::time::TimeMs::parse(
            text.label().unwrap().split(" / ").next().unwrap(),
        )
        .unwrap();
        assert!(
            position.0 >= 600,
            "held seek target was overwritten: {position}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn adding_a_non_media_file_shows_a_localized_error_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    for (language, title, body) in [
        (
            Language::English,
            "Cannot open “invalid.txt”",
            "This file type is not a supported video format.",
        ),
        (
            Language::Vietnamese,
            "Không thể mở “invalid.txt”",
            "Loại tệp này không phải định dạng video được hỗ trợ.",
        ),
    ] {
        let (handle, view, _) = open(cx, language);
        let path = directory(language.code()).join("invalid.txt");
        std::fs::write(&path, "not media").unwrap();
        assert!(cx
            .update_window(handle, |_, window, cx| view
                .update(cx, |view, cx| view.add_source_path(path, window, cx)))
            .unwrap()
            .await
            .is_err());
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("toast-title").label(), Some(title));
            assert_eq!(window.find("toast-message").label(), Some(body));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn adding_a_video_that_is_gone_says_it_was_not_found(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open(cx, Language::English);
    let path = directory("gone").join("missing.mp4");
    let _ = std::fs::remove_file(&path);
    assert!(cx
        .update_window(handle, |_, window, cx| view
            .update(cx, |view, cx| view.add_source_path(path, window, cx)))
        .unwrap()
        .await
        .is_err());
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-message").label(),
            Some("The file was not found. It may have been moved or deleted.")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn job_events_update_the_queue_panel(cx: &mut TestAppContext) {
    let (handle, _, tx) = open(cx, Language::English);
    for event in [
        JobEvent::StateChanged(JobId(7), JobState::Running),
        JobEvent::Progress(JobId(7), 0.5),
        JobEvent::StateChanged(JobId(7), JobState::Failed),
        JobEvent::Failed(
            JobId(7),
            FailureReport {
                message: "disk full".into(),
                kind: FailureKind::DiskFull,
                stage: FailureStage::Execution,
                duration: None,
                rejected_command: false,
            },
        ),
    ] {
        tx.send(event).unwrap();
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-7");
        let label = row.label().unwrap();
        let reason = tr(Language::English, failure_text(Some(FailureKind::DiskFull)));
        assert!(
            label.contains("Failed")
                && !label.contains('%')
                && label.contains(reason)
                && !label.contains("disk full"),
            "{label}"
        );
        assert!(window.find("job-7-copy-details").visible());
    })
    .unwrap();
    tx.send(JobEvent::StateChanged(JobId(7), JobState::Queued))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-7");
        let label = row.label().unwrap();
        assert!(
            label.contains("Waiting") && label.contains("0%") && !label.contains("disk full"),
            "{label}"
        );
        assert!(window.try_find("job-7-copy-details").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn queue_can_be_expanded_at_the_minimum_window_height(cx: &mut TestAppContext) {
    let (handle, _, tx) = open_with_tools_and_size(
        cx,
        Language::English,
        None,
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    tx.send(JobEvent::StateChanged(JobId(8), JobState::Failed))
        .unwrap();
    tx.send(JobEvent::Failed(
        JobId(8),
        FailureReport::unknown("disk full".into()),
    ))
    .unwrap();
    cx.run_until_parked();

    let initial_toggle = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let label = window.find("queue-toggle").label().map(str::to_owned);
            window.click("queue-toggle", cx);
            label
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .try_find("job-8-copy-details")
                .is_some_and(|element| element.visible()),
            "expanding the queue must make Copy details visible at minimum height"
        );
        assert_eq!(
            initial_toggle.as_deref(),
            Some(tr(Language::English, Text::QueueExpand))
        );
        window.click("queue-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("job-8-copy-details").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn all_workspace_text_changes_with_language(cx: &mut TestAppContext) {
    let (handle, _, tx) = open(cx, Language::English);
    tx.send(JobEvent::StateChanged(JobId(9), JobState::Queued))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workspace-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-title").label(),
            Some(tr(Language::English, Text::SettingsTitle))
        );
        window.click("settings-vi", cx);
        assert_eq!(window.find("modal-title").label(), Some("Cài đặt"));
        assert_eq!(window.find("settings-close").label(), Some("Đóng"));
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for (id, text) in [
            ("sources-title", "Video của bạn"),
            ("preview-title", "Xem trước"),
            ("inspector-title", "Chi tiết"),
            ("preview-empty", "Thêm tệp để xem trước"),
            ("queue-title", "Danh sách xuất"),
            ("sources-empty", "Chưa có video"),
            ("inspector-empty", "Chọn một video để xem chi tiết"),
        ] {
            assert_eq!(window.find(id).label(), Some(text), "{id}");
        }
        assert!(window.find("job-9").label().unwrap().contains("Đang chờ"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn adding_a_text_file_is_rejected_before_probing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // Nonexistent FFprobe proves check_extension rejects before analyze_source is reached.
    let (handle, view, _) = open_with_tools(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "/nonexistent/ffmpeg".into(),
            ffprobe: "/nonexistent/ffprobe".into(),
        }),
    );
    let path = directory("text-rejected").join("notes.txt");
    std::fs::write(&path, "not a video").unwrap();
    let err = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |view, cx| view.add_source_path(path, window, cx))
        })
        .unwrap()
        .await
        .unwrap_err();
    assert_eq!(err, tr(Language::English, Text::SourceErrorNotVideo));
    let file_title = "Cannot open “notes.txt”".to_owned();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some(file_title.as_str())
        );
        assert_eq!(
            window.find("toast-message").label(),
            Some(tr(Language::English, Text::SourceErrorNotVideo))
        );
        assert!(window.find("sources-empty").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn adding_a_renamed_audio_file_is_rejected(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open(cx, Language::English);
    let path = directory("audio-renamed").join("audio-only.mp4");
    let fixture = path.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=r=44100:cl=mono",
                    "-t",
                    "1",
                    "-c:a",
                    "aac",
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    let err = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |view, cx| view.add_source_path(path, window, cx))
        })
        .unwrap()
        .await
        .unwrap_err();
    assert_eq!(err, tr(Language::English, Text::SourceErrorNoVideoStream));
    let file_title = "Cannot open “audio-only.mp4”".to_owned();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some(file_title.as_str())
        );
        assert_eq!(
            window.find("toast-message").label(),
            Some(tr(Language::English, Text::SourceErrorNoVideoStream))
        );
        assert!(window.find("sources-empty").visible());
    })
    .unwrap();
}

fn export_payload_json(source: &str) -> String {
    ExportJobPayload {
        source: PathBuf::from(source),
        segments: vec![(0, 1_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: None,
        out_dir: PathBuf::from("/tmp/out"),
        stem: "out".into(),
        force_reencode: false,
    }
    .to_json()
    .unwrap()
}

#[test]
fn a_newly_submitted_job_row_shows_the_video_name() {
    use std::sync::Arc;
    use vaio_core::{
        ports::events::EventSender,
        services::job_scheduler::{JobScheduler, Limits, NewJob},
    };
    use vaio_media::export_runner::FfmpegExportRunner;
    use vaio_storage::{Database, SqliteJobStore};
    let path = directory("new-job").join("jobs.db");
    let store = Arc::new(SqliteJobStore::new(Database::open(&path).unwrap()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let _guard = runtime().enter();
    let scheduler = Arc::new(JobScheduler::new(
        store.clone(),
        Arc::new(FfmpegExportRunner::new(
            store.clone(),
            FfmpegPaths {
                ffmpeg: "ffmpeg".into(),
                ffprobe: "ffprobe".into(),
            },
        )),
        EventSender(tx),
        Limits {
            downloads: 0,
            encodes: 0,
        },
    ));
    let id = scheduler
        .submit(NewJob {
            kind: JobKind::Cut,
            payload: export_payload_json("/tmp/holiday.mp4"),
        })
        .unwrap();
    let (_, state_rx) = mpsc::unbounded_channel();
    let mut state = AppState::new(runtime().handle().clone(), Some(tools), state_rx)
        .with_scheduler(scheduler)
        .with_job_store(store);
    state.apply_event(rx.try_recv().unwrap());
    assert_eq!(
        state
            .jobs()
            .iter()
            .find(|row| row.id() == id)
            .unwrap()
            .video_name(),
        Some("holiday.mp4")
    );
}

#[test]
fn a_failed_event_loads_the_failure_kind() {
    use std::sync::Arc;
    use vaio_core::{domain::job::FailureKind, ports::JobStore};
    use vaio_storage::{Database, SqliteJobStore};
    let path = directory("failed-event").join("jobs.db");
    let store = Arc::new(SqliteJobStore::new(Database::open(&path).unwrap()));
    let id = store
        .insert(JobKind::Cut, &export_payload_json("/tmp/holiday.mp4"))
        .unwrap();
    store.transition(id, JobState::Running, None).unwrap();
    store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )
        .unwrap();
    let (_, rx) = mpsc::unbounded_channel();
    let mut state = AppState::new(runtime().handle().clone(), None, rx).with_job_store(store);
    state.apply_event(JobEvent::Failed(
        id,
        FailureReport::unknown("command failed".into()),
    ));
    let row = state.jobs().iter().find(|row| row.id() == id).unwrap();
    assert_eq!(row.failure_kind(), Some(FailureKind::DiskFull));
    assert_eq!(row.error(), Some("disk full"));
    assert_eq!(row.failure().unwrap().stage, FailureStage::Unknown);
}

fn stored_job(
    id: i64,
    state: JobState,
    source: &str,
    error: Option<&str>,
    failure_kind: Option<FailureKind>,
) -> StoredJob {
    StoredJob {
        job: Job::from_parts(
            JobId(id),
            JobKind::Cut,
            state,
            error.map(str::to_owned),
            failure_kind,
        ),
        payload: export_payload_json(source),
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

fn open_with_stored_jobs(
    cx: &mut TestAppContext,
    language: Language,
    jobs: Vec<StoredJob>,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    open_with_stored_jobs_at_size(cx, language, jobs, 1200., 800.)
}

fn open_with_stored_jobs_at_size(
    cx: &mut TestAppContext,
    language: Language,
    jobs: Vec<StoredJob>,
    width: f32,
    height: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    open_with_stored_jobs_zoom(cx, language, jobs, width, height, 16.)
}

fn open_with_stored_jobs_zoom(
    cx: &mut TestAppContext,
    language: Language,
    jobs: Vec<StoredJob>,
    width: f32,
    height: f32,
    font_size: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    mpsc::UnboundedSender<JobEvent>,
) {
    let setup = watchdog::phase("setup");
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::component::Theme::global_mut(cx).font_size = px(font_size);
    });
    let (tx, rx) = mpsc::unbounded_channel();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let store = SettingsStore::new(directory(&format!(
        "queue-settings-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let (window, view) = cx.update(|cx| {
        let state = cx.new(|_| {
            let mut state = AppState::new(
                runtime().handle().clone(),
                Some(FfmpegPaths {
                    ffmpeg: "ffmpeg".into(),
                    ffprobe: "ffprobe".into(),
                }),
                rx,
            );
            for job in &jobs {
                state.apply_stored_job(job);
            }
            state
        });
        let settings = cx.new(|cx| {
            SettingsView::new(
                store,
                Channel::Development,
                UpdateState::Idle,
                |_, _, _| {},
                cx,
            )
        });
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| WorkspaceView::with_audio(state, settings, false, window, cx)),
        )
        .unwrap()
    });
    cx.run_until_parked();
    drop(setup);
    (window, view, tx)
}

#[gpui_kit::test]
fn row_shows_the_video_name_not_only_a_number(cx: &mut TestAppContext) {
    let (handle, _, _) = open_with_stored_jobs(
        cx,
        Language::English,
        vec![stored_job(
            11,
            JobState::Queued,
            "/tmp/videos/holiday-clip.mp4",
            None,
            None,
        )],
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-11");
        let label = row.label().unwrap();
        assert!(label.contains("holiday-clip.mp4"), "{label}");
        assert!(!label.contains("#11"), "{label}");
    })
    .unwrap();
}

#[gpui_kit::test]
fn failed_row_shows_the_plain_reason_not_the_raw_error(cx: &mut TestAppContext) {
    let raw = "ffmpeg exited with status 1: No space left on device";
    let (handle, _, _) = open_with_stored_jobs(
        cx,
        Language::English,
        vec![stored_job(
            12,
            JobState::Failed,
            "/tmp/videos/clip.mp4",
            Some(raw),
            Some(FailureKind::DiskFull),
        )],
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-12");
        let label = row.label().unwrap();
        let plain = tr(Language::English, failure_text(Some(FailureKind::DiskFull)));
        assert!(label.contains(plain), "{label}");
        assert!(!label.contains(raw), "{label}");
    })
    .unwrap();
}

#[gpui_kit::test]
fn copy_details_puts_the_raw_error_on_the_clipboard(cx: &mut TestAppContext) {
    let raw = "ffmpeg exited with status 1: Permission denied at /out/clip.mp4";
    let (handle, _, _) = open_with_stored_jobs(
        cx,
        Language::English,
        vec![stored_job(
            13,
            JobState::Failed,
            "/tmp/videos/clip.mp4",
            Some(raw),
            Some(FailureKind::NoPermission),
        )],
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("job-13-copy-details", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(copied, raw);
    });
}

#[gpui_kit::test]
fn old_failed_job_shows_a_generic_reason(cx: &mut TestAppContext) {
    let (handle, _, _) = open_with_stored_jobs(
        cx,
        Language::English,
        vec![stored_job(
            14,
            JobState::Failed,
            "/tmp/videos/legacy.mp4",
            Some("legacy raw error"),
            None,
        )],
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-14");
        let label = row.label().unwrap();
        let generic = tr(Language::English, failure_text(None));
        assert!(label.contains(generic), "{label}");
        assert!(!label.contains("legacy raw error"), "{label}");
    })
    .unwrap();
}

#[gpui_kit::test]
fn completed_row_says_completed(cx: &mut TestAppContext) {
    let (handle, _, _) = open_with_stored_jobs(
        cx,
        Language::English,
        vec![stored_job(
            15,
            JobState::Succeeded,
            "/tmp/videos/done.mp4",
            None,
            None,
        )],
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("job-15");
        let label = row.label().unwrap();
        assert!(label.contains("Completed"), "{label}");
        assert!(!label.contains("Succeeded"), "{label}");
        assert!(label.contains("100%"), "{label}");
    })
    .unwrap();
}

#[gpui_kit::test]
fn queue_row_keeps_status_and_reason_visible_for_long_filename_at_minimum_width(
    cx: &mut TestAppContext,
) {
    let long_source = format!(
        "/tmp/videos/{}.mp4",
        "very-long-recording-segment-".repeat(6)
    );
    let (handle, _, _) = open_with_stored_jobs_at_size(
        cx,
        Language::English,
        vec![stored_job(
            20,
            JobState::Failed,
            &long_source,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )],
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("queue-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let queue_bounds = window.find("workspace-queue").bounds();
        let reason = tr(Language::English, failure_text(Some(FailureKind::DiskFull)));
        let status = window
            .try_find("job-20-status")
            .expect("expected separate status element so status and failure reason are not truncated with the filename");
        assert!(status.visible(), "job-20-status must be visible");
        let status_label = status.label().unwrap_or_default();
        assert!(
            status_label.contains("Failed")
                && !status_label.contains('%')
                && status_label.contains(reason),
            "expected status and failure reason in job-20-status, got {status_label:?}"
        );
        let status_bounds = status.bounds();
        assert!(
            contains_bounds(queue_bounds, status_bounds),
            "status ({status_bounds:?}) overflows workspace-queue ({queue_bounds:?})"
        );
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = gpui_kit::TextRun {
            len: status_label.len(),
            font: style.font(),
            color: gpui_kit::hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped_width = window
            .text_system()
            .shape_line(gpui_kit::SharedString::from(status_label.to_owned()), font_size, &[run], None)
            .width;
        assert!(
            shaped_width <= status_bounds.size.width + px(1.),
            "status text {status_label:?} ({shaped_width:?}) must fit unclipped in {status_bounds:?}"
        );
        let name_bounds = window.find("job-20-name").bounds();
        assert!(
            name_bounds.size.width > px(0.) && name_bounds.right() <= status_bounds.origin.x,
            "job-20-name ({name_bounds:?}) must sit to the left of job-20-status ({status_bounds:?})"
        );
        let copy_bounds = window.find("job-20-copy-details").bounds();
        assert!(
            contains_bounds(queue_bounds, copy_bounds),
            "copy-details ({copy_bounds:?}) overflows workspace-queue ({queue_bounds:?})"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn panel_minimums_fit_the_window_minimum(cx: &mut TestAppContext) {
    let (handle, _, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "workspace-toolbar",
            "workspace-sources",
            "workspace-preview",
            "workspace-inspector",
            "workspace-timeline",
            "workspace-queue",
        ] {
            let elem = window.find(id);
            assert!(elem.visible(), "{id} should be visible");
            let bounds = elem.bounds();
            assert!(
                bounds.size.width > px(0.) && bounds.size.height > px(0.),
                "{id} has non-positive size: {bounds:?}"
            );
            assert!(
                bounds.origin.x >= px(0.)
                    && bounds.origin.y >= px(0.)
                    && bounds.right() <= px(MIN_WINDOW_WIDTH_PX)
                    && bounds.bottom() <= px(MIN_WINDOW_HEIGHT_PX),
                "{id} overflows minimum window: {bounds:?}"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn workspace_renders_at_the_minimum_window_size(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    let path = directory("min-size").join("clip.mp4");
    let fixture = path.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=64x48:rate=10",
                    "-t",
                    "1",
                    "-c:v",
                    "libx264"
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    add_video_with_cuts(cx, handle, &view, &path).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("segment-add", cx);
        window.render_frame(cx);
        for id in [
            "export-button",
            "segment-1-start",
            "segment-1-end",
            "segment-1-more",
            "segment-1-remove",
        ] {
            let elem = window.find(id);
            assert!(elem.visible(), "{id} should be visible");
            let bounds = elem.bounds();
            assert!(
                bounds.size.width > px(0.) && bounds.size.height > px(0.),
                "{id} has non-positive size: {bounds:?}"
            );
            assert!(
                bounds.origin.x >= px(0.)
                    && bounds.origin.y >= px(0.)
                    && bounds.right() <= px(MIN_WINDOW_WIDTH_PX)
                    && bounds.bottom() <= px(MIN_WINDOW_HEIGHT_PX),
                "{id} is outside minimum window bounds: {bounds:?}"
            );
        }
        assert!(window.try_find("segment-1-start-preview").is_none());
        assert!(window.try_find("segment-1-end-preview").is_none());

        for (id, label) in [
            ("workspace-add", Text::WorkspaceAddFile),
            ("export-button", Text::ExportThisVideo),
            ("process-all-button", Text::ProcessAllButton),
            ("segment-1-remove", Text::SegmentRemove),
        ] {
            let button = window.find(id);
            assert!(button.visible(), "{id}");
            let expected = tr_fmt(Language::English, label, &["2"]);
            assert_eq!(button.label(), Some(expected.as_str()), "{id}");
        }

        let mut failures = Vec::new();
        for (id, label) in [
            (
                "workspace-settings",
                tr(Language::English, Text::WorkspaceSettings),
            ),
            ("preview-play", tr(Language::English, Text::PreviewPlay)),
            ("preview-mute", tr(Language::English, Text::PreviewMute)),
            (
                "segment-1-more",
                tr(Language::English, Text::SegmentMoreActions),
            ),
        ] {
            let button = window.find(id);
            let size = button.bounds().size;
            assert_eq!(size.width, size.height, "{id}");
            if button.label() != Some(label) || button.description() != Some(label) {
                failures.push(format!(
                    "{id}: expected name and tooltip {label:?}, got {:?} and {:?}",
                    button.label(),
                    button.description(),
                ));
            }
        }
        window.within("details-tabs").click(1usize, cx);
        window.render_frame(cx);
        let pick = window.find("export-folder-pick");
        let pick_size = pick.bounds().size;
        assert_eq!(pick_size.width, pick_size.height, "export-folder-pick");
        if pick.label() != Some("Choose folder…") || pick.description() != Some("Choose folder…")
        {
            failures.push(format!(
                "export-folder-pick: expected name and tooltip \"Choose folder…\", got {:?} and {:?}",
                pick.label(),
                pick.description(),
            ));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn export_actions_stay_visible_at_minimum_size_with_several_segments(
    cx: &mut TestAppContext,
) {
    use vaio_core::domain::time::{TimeMs, TimeUnit};

    cx.executor().allow_parking();
    for language in [Language::English, Language::Vietnamese] {
        let (handle, view, state, _) = open_with_state(
            cx,
            language,
            Some(FfmpegPaths {
                ffmpeg: "ffmpeg".into(),
                ffprobe: "ffprobe".into(),
            }),
            MIN_WINDOW_WIDTH_PX,
            MIN_WINDOW_HEIGHT_PX,
        );
        let path = directory(&format!("several-segs-{}", language.code())).join("clip.mp4");
        let fixture = path.clone();
        runtime()
            .spawn_blocking(move || {
                assert!(std::process::Command::new("ffmpeg")
                    .args([
                        "-v",
                        "error",
                        "-y",
                        "-f",
                        "lavfi",
                        "-i",
                        "testsrc2=size=64x48:rate=10",
                        "-t",
                        "25",
                        "-c:v",
                        "libx264"
                    ])
                    .arg(fixture)
                    .status()
                    .unwrap()
                    .success());
            })
            .await
            .unwrap();
        add_video_with_cuts(cx, handle, &view, &path).await;
        let info = cx
            .update_window(handle, |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.add_source_path(path.clone(), window, cx)
                })
            })
            .unwrap()
            .await
            .unwrap();
        wait_for_preview_loaded(cx, handle).await;
        // Once the preview loads, repeated Add clicks at a fixed playhead overlap.
        // Seed the draft so the layout test always starts with four valid segments.
        cx.update(|cx| {
            state.update(cx, |state, cx| {
                state.edit_draft(&path, cx, |draft| {
                    for start in [0, 6_000, 12_000, 18_000] {
                        draft
                            .times
                            .add_at(TimeMs(start), info.duration, TimeUnit::Seconds)
                            .unwrap();
                    }
                });
            });
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.scroll(
                "inspector-content",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(10_000.))),
                cx,
            );
            let inspector = window.find("workspace-inspector").bounds();
            let content = window.find("inspector-content").bounds();
            let actions = window.find("export-actions").bounds();
            let timeline = window.find("workspace-timeline").bounds();
            let queue = window.find("workspace-queue").bounds();
            assert!(
                inspector.bottom() <= timeline.top() && timeline.bottom() <= queue.top(),
                "{language:?}: workspace regions overlap: inspector={inspector:?} timeline={timeline:?} queue={queue:?}"
            );
            assert!(
                content.bottom() <= actions.top(),
                "{language:?}: scrolling content overlaps pinned actions: content={content:?} actions={actions:?}"
            );

            let check_actions = |window: &gpui_kit::Window, phase: &str| {
                for (id, expected_label) in [
                    ("export-button", tr(language, Text::ExportThisVideo).to_owned()),
                    (
                        "process-all-button",
                        tr_fmt(language, Text::ProcessAllButton, &["2"]),
                    ),
                ] {
                    let elem = window.find(id);
                    assert!(
                        elem.visible(),
                        "{language:?} ({phase}): {id} should be visible with 4 segments"
                    );
                    assert_eq!(
                        elem.label(),
                        Some(expected_label.as_str()),
                        "{language:?} ({phase}): {id}"
                    );
                    let bounds = elem.bounds();
                    assert!(
                        bounds.size.width > px(0.) && bounds.size.height > px(0.),
                        "{language:?} ({phase}): {id} has non-positive size: {bounds:?}"
                    );
                    assert!(
                        bounds.origin.x >= inspector.origin.x
                            && bounds.right() <= inspector.right()
                            && bounds.origin.y >= content.top()
                            && bounds.bottom() <= inspector.bottom(),
                        "{language:?} ({phase}): {id} clipped outside inspector: {bounds:?} vs inspector={inspector:?}"
                    );
                    assert!(
                        bounds.origin.x >= px(0.)
                            && bounds.origin.y >= px(0.)
                            && bounds.right() <= px(MIN_WINDOW_WIDTH_PX)
                            && bounds.bottom() <= px(MIN_WINDOW_HEIGHT_PX),
                        "{language:?} ({phase}): {id} outside minimum window: {bounds:?}"
                    );
                }
                let export_bounds = window.find("export-button").bounds();
                let process_bounds = window.find("process-all-button").bounds();
                assert!(
                    export_bounds.right() <= process_bounds.origin.x
                        || export_bounds.bottom() <= process_bounds.origin.y,
                    "{language:?} ({phase}): export action buttons overlap: export={export_bounds:?} process={process_bounds:?}"
                );
            };
            check_actions(window, "scrolled-top");
            // Reveal each input using the measured viewport, regardless of row height.
            let step =
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), -content.size.height / 2.));
            for seg in 1..=4 {
                let id = format!("segment-{seg}-start");
                for _ in 0..16 {
                    if window.try_find(id.clone()).is_some_and(|row| row.visible()) {
                        break;
                    }
                    window.scroll("inspector-content", step, cx);
                    check_actions(window, "scrolling");
                }
                assert!(
                    window.try_find(id).is_some_and(|row| row.visible()),
                    "{language:?}: segment-{seg} should be visible when scrolled into view"
                );
            }
            window.scroll(
                "inspector-content",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-10_000.))),
                cx,
            );
            check_actions(window, "scrolled-bottom");
        })
        .unwrap();
    }
}

#[test]
fn phosphor_assets_load_alongside_library_icons() {
    use gpui_kit::{assets::Assets, AssetSource};
    use vaio_desktop::{assets::AppAssets, ui::icons::AppIcon};

    let listed = AppAssets.list("icons/phosphor/").unwrap();
    for icon in [
        AppIcon::Plus,
        AppIcon::Gear,
        AppIcon::Play,
        AppIcon::Pause,
        AppIcon::SpeakerHigh,
        AppIcon::SpeakerSlash,
        AppIcon::Folder,
        AppIcon::Export,
        AppIcon::Stack,
        AppIcon::Trash,
        AppIcon::Bell,
        AppIcon::Info,
    ] {
        let icon_path = icon.path();
        let svg = AppAssets
            .load(icon_path)
            .unwrap_or_else(|error| panic!("{icon_path}: {error}"))
            .unwrap_or_else(|| panic!("{icon_path} is missing"));
        assert!(svg.starts_with(b"<svg"), "{icon_path} is not SVG");
        assert!(listed.iter().any(|entry| entry.as_ref() == icon_path));
    }

    let library_icon = "icons/check.svg";
    let expected = Assets.load(library_icon).unwrap().unwrap();
    assert_eq!(AppAssets.load(library_icon).unwrap(), Some(expected));
    assert!(AppAssets
        .list("icons/")
        .unwrap()
        .iter()
        .any(|entry| entry.as_ref() == library_icon));
}

#[test]
fn layout_for_thresholds_match_breakpoints() {
    use vaio_desktop::ui::workspace::layout::{layout_for, Layout};

    assert_eq!(
        layout_for(60.0, 37.5),
        Layout {
            toolbar_labels: true,
            details_tabs: true,
            source_strip: true,
            queue_collapsed: true,
        }
    );
    assert_eq!(
        layout_for(80.0, 45.0),
        Layout {
            toolbar_labels: true,
            details_tabs: false,
            source_strip: false,
            queue_collapsed: false,
        }
    );
    assert_eq!(
        layout_for(40.0, 25.0),
        Layout {
            toolbar_labels: false,
            details_tabs: true,
            source_strip: true,
            queue_collapsed: true,
        }
    );
}

#[test]
fn workspace_buttons_use_icons_with_the_expected_visible_labels() {
    let toolbar = include_str!("../src/ui/workspace/toolbar.rs");
    let preview = include_str!("../src/ui/workspace/preview/mod.rs");
    let export = include_str!("../src/ui/workspace/export_panel_view.rs");
    let export_actions = include_str!("../src/ui/workspace/export_panel_actions.rs");
    let segment = include_str!("../src/ui/workspace/segments/row.rs");

    // GPUI Kit's button snapshots expose the accessible name even when its
    // visible label is absent. Check the visible-label builder separately.
    for (id, source, has_visible_label) in [
        ("workspace-settings", toolbar, false),
        ("preview-play", preview, false),
        ("preview-mute", preview, false),
        ("export-folder-pick", export, false),
        ("workspace-add", toolbar, true),
        ("export-button", export_actions, true),
        ("process-all-button", export_actions, true),
        ("segment-{num}-remove", segment, true),
    ] {
        let builder_start = if id == "segment-{num}-remove" {
            format!("Button::new(SharedString::from(format!(\"{id}\")))")
        } else {
            format!("Button::new(\"{id}\")")
        };
        let (_, builder) = source.split_once(&builder_start).unwrap();
        let (presentation, _) = builder.split_once(".on_click").unwrap();
        assert_eq!(
            presentation.contains(".label("),
            has_visible_label,
            "{id}: unexpected visible-label configuration"
        );
        assert!(presentation.contains(".icon("), "{id}: missing icon");
    }
}

#[test]
fn only_running_jobs_are_stopped_when_the_app_quits() {
    use vaio_core::{domain::job::JobId, ports::events::JobEvent};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
    let mut state = vaio_desktop::state::AppState::new(runtime.handle().clone(), None, receiver);
    for (id, job) in [
        (1, JobState::Running),
        (2, JobState::Queued),
        (3, JobState::Succeeded),
        (4, JobState::Failed),
        (5, JobState::Running),
    ] {
        state.apply_event(JobEvent::StateChanged(JobId(id), job));
    }
    // Queued exports stay queued so they start again next time; running ones must be stopped,
    // because the process exit does not run the code that kills FFmpeg.
    assert_eq!(state.running_job_ids(), [JobId(1), JobId(5)]);
}

#[cfg(unix)]
async fn open_details_fixture(
    cx: &mut TestAppContext,
    name: &str,
    tracks: usize,
    sample_rate: u32,
) -> (
    gpui_kit::AnyWindowHandle,
    PathBuf,
    vaio_core::domain::media::MediaInfo,
) {
    use std::os::unix::fs::PermissionsExt;

    cx.executor().allow_parking();
    let dir = directory(name);
    let source = dir.join("clip.mp4");
    let probe = dir.join("probe");
    let audio = vec![
        format!(
            r#",{{"codec_type":"audio","codec_name":"aac","channels":2,"sample_rate":"{sample_rate}"}}"#
        );
        tracks
    ]
    .concat();
    std::fs::write(&source, "fixture for the controlled probe").unwrap();
    std::fs::write(
        &probe,
        format!(
            r#"#!/bin/sh
cat <<'JSON'
{{"streams":[{{"codec_type":"video","codec_name":"h264","width":1280,"height":720,"avg_frame_rate":"0/1"}}{audio}],
"format":{{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"1.0","bit_rate":"0"}}}}
JSON
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o700)).unwrap();

    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: probe,
        }),
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    let info = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.add_source_path(source.clone(), window, cx)
            })
        })
        .unwrap()
        .await
        .unwrap();
    cx.run_until_parked();
    (handle, source, info)
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_button_stays_without_the_summary_line(cx: &mut TestAppContext) {
    let (handle, _, _) = open_details_fixture(cx, "no-summary", 1, 48_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("inspector-streams").is_none());
        assert!(window.find("details-open").visible());
        assert!(window.within("details-tabs").find(0usize).visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn no_details_button_without_a_source(cx: &mut TestAppContext) {
    let (handle, _, _) = open_with_tools_and_size(
        cx,
        Language::English,
        None,
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("inspector-title").visible());
        assert!(window.try_find("details-open").is_none());
    })
    .unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_dialog_shows_each_audio_track_and_a_human_container_name(cx: &mut TestAppContext) {
    let (handle, _, _) = open_details_fixture(cx, "details-rows", 3, 48_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("details-open", cx);
        window.render_frame(cx);
        assert_eq!(window.find("modal-title").label(), Some("Video details"));
        assert_eq!(
            window.find("details-format").label(),
            Some("File type: MP4")
        );
        for track in 1..=3 {
            let row = window.find(format!("details-audio-{track}"));
            let text = row.label().unwrap();
            assert!(text.starts_with(&format!("{track}. ")), "{text}");
            assert!(
                text.contains("AAC") && text.contains("Stereo") && text.contains("48"),
                "{text}"
            );
        }
        assert!(window.try_find("details-audio-4").is_none());
    })
    .unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_dialog_hides_unknown_and_zero_fields(cx: &mut TestAppContext) {
    use vaio_desktop::ui::workspace::details::full_text;

    let (handle, source, mut info) = open_details_fixture(cx, "details-zero", 1, 0).await;
    assert_eq!(info.audio[0].sample_rate, Some(0));
    assert_eq!(info.bit_rate, Some(0));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("details-open", cx);
        window.render_frame(cx);
        for id in ["details-size", "details-frame-rate", "details-bit-rate"] {
            assert!(window.try_find(id).is_none(), "{id}");
        }
        let row = window.find("details-audio-1");
        assert_eq!(row.label(), Some("1. AAC · Stereo"));
    })
    .unwrap();

    // The probe discards a zero frame rate. Check the presentation boundary too.
    info.video.as_mut().unwrap().frame_rate = Some((0, 1));
    let text = full_text(&source, &info, Language::English);
    for label in ["Size:", "Frame rate:", "Bit rate:", "Sample rate:"] {
        assert!(!text.contains(label), "{text}");
    }
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_open_is_full_width(cx: &mut TestAppContext) {
    let (handle, _, _) = open_details_fixture(cx, "details-width", 1, 48_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let panel = window.find("workspace-inspector").bounds();
        let trigger = window.find("details-open").bounds();
        assert!(trigger.left() > panel.left() && trigger.right() < panel.right());
        assert!(trigger.size.width > px(200.));
    })
    .unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_escape_closes_the_dialog_and_restores_focus(cx: &mut TestAppContext) {
    let (handle, _, _) = open_details_fixture(cx, "details-focus", 1, 48_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("details-open", cx);
        window.render_frame(cx);
        assert!(window.find("modal-title").visible());
        assert_ne!(window.find("details-open").focused(), Some(true));
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("modal-title").is_none());
        assert_eq!(window.find("details-open").focused(), Some(true));
    })
    .unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
async fn details_copy_writes_the_full_details(cx: &mut TestAppContext) {
    use vaio_desktop::ui::workspace::details::full_text;

    let (handle, source, info) = open_details_fixture(cx, "details-copy", 3, 48_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("details-open", cx);
        window.click("details-copy", cx);
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert!(text.contains("clip.mp4"), "{text}");
        assert!(
            text.contains(&source.parent().unwrap().display().to_string()),
            "{text}"
        );
        assert!(text.contains("1280 × 720"), "{text}");
        assert!(text.contains("mov,mp4,m4a,3gp,3g2,mj2"), "{text}");
        assert_eq!(text.matches("AAC · Stereo").count(), 3);
        assert_eq!(text, full_text(&source, &info, Language::English));
    })
    .unwrap();
}

async fn make_clip_secs(dir_name: &str, secs: u32) -> PathBuf {
    let _phase = watchdog::phase("fixture");
    let path = directory(dir_name).join("clip.mp4");
    let fixture = path.clone();
    let duration = secs.to_string();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=64x48:rate=30",
                    "-t",
                    &duration,
                    "-c:v",
                    "libx264",
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    path
}

async fn wait_for_preview_loaded(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
    let _phase = watchdog::phase("wait");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        let ready = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.find("preview-play").disabled() != Some(true)
                    && window.try_find("preview-status").is_none()
            })
            .unwrap();
        if ready {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "preview did not load");
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(20)).await })
            .await
            .unwrap();
    }
}

async fn wait_for_preview_position(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    mut predicate: impl FnMut(u64) -> bool,
) -> String {
    let _phase = watchdog::phase("wait");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        let pos_text = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window
                    .find("preview-position")
                    .label()
                    .unwrap()
                    .split(" / ")
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .unwrap();
        if let Ok(ms) = vaio_core::domain::time::TimeMs::parse(&pos_text) {
            if predicate(ms.0) {
                return pos_text;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "preview position did not settle; last={pos_text}"
        );
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(25)).await })
            .await
            .unwrap();
    }
}

#[gpui_kit::test]
fn timeline_and_queue_do_not_intersect_at_960x600_or_1280x720(cx: &mut TestAppContext) {
    for (width, height) in [(960., 600.), (1280., 720.)] {
        let (handle, _, _) = open_with_tools_and_size(cx, Language::English, None, width, height);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let timeline = window.find("workspace-timeline").bounds();
            let ruler = window.find("timeline-ruler").bounds();
            let track = window.find("timeline-track").bounds();
            let queue = window.find("workspace-queue").bounds();
            assert!(
                timeline.size.height >= px(96.0),
                "{width}x{height}: timeline too short: {timeline:?}"
            );
            assert!(
                !timeline.intersects(&queue) && timeline.bottom() <= queue.top(),
                "{width}x{height}: timeline {timeline:?} overlaps queue {queue:?}"
            );
            assert!(
                ruler.bottom() <= track.top(),
                "{width}x{height}: ruler {ruler:?} overlaps track {track:?}"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn empty_timeline_has_no_text_inside(cx: &mut TestAppContext) {
    for (width, height) in [(960., 600.), (1280., 720.)] {
        let (handle, _, _) = open_with_tools_and_size(cx, Language::English, None, width, height);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("timeline-title").is_none());
            assert!(window.try_find("timeline-empty").is_none());
            let timeline_bounds = window.find("workspace-timeline").bounds();
            let painted_in_timeline: Vec<_> = gpui_kit::base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.bounds().intersects(&timeline_bounds))
                .map(|t| t.text().to_owned())
                .collect();
            assert!(
                painted_in_timeline.is_empty(),
                "{width}x{height}: empty timeline rendered text: {painted_in_timeline:?}"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn timeline_track_has_same_top_and_height_with_and_without_segments(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    for (width, height) in [(960., 600.), (1280., 720.)] {
        let (handle, view, _) = open_with_tools_and_size(
            cx,
            Language::English,
            Some(FfmpegPaths {
                ffmpeg: "ffmpeg".into(),
                ffprobe: "ffprobe".into(),
            }),
            width,
            height,
        );
        let path = make_clip_secs(&format!("track-bounds-{width}x{height}"), 12).await;
        cx.update_window(handle, |_, window, cx| {
            view.update(cx, |view, cx| view.add_source_path(path, window, cx))
        })
        .unwrap()
        .await
        .unwrap();
        wait_for_preview_loaded(cx, handle).await;
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let before = window.find("timeline-track").bounds();
            let painted_in_track: Vec<_> = gpui_kit::base::test_support::texts(window)
                .into_iter()
                .filter(|t| t.bounds().intersects(&before))
                // `texts` also reports clipped text, such as what the inspector scrolls away.
                .filter(|t| t.visible())
                .map(|t| t.text().to_owned())
                .collect();
            assert!(
                painted_in_track.is_empty(),
                "{width}x{height}: empty track rendered text: {painted_in_track:?}"
            );
            window.click("segment-add", cx);
            window.render_frame(cx);
            assert!(window.find("timeline-segment-1").visible());
            let after = window.find("timeline-track").bounds();
            assert_eq!(before.origin.y, after.origin.y, "{width}x{height}");
            assert_eq!(before.size.height, after.size.height, "{width}x{height}");
        })
        .unwrap();
    }
}

#[cfg(unix)]
#[gpui_kit::test]
async fn timeline_is_plain_disabled_and_hides_playhead_without_loaded_preview(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt;

    cx.executor().allow_parking();
    // 1. No source.
    let (handle, _, _) = open(cx, Language::English);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("timeline-track").disabled(), Some(true));
        assert!(window.try_find("timeline-playhead").is_none());
    })
    .unwrap();

    // 2. Loading and then failed preview (valid ffprobe output for non-playable bytes).
    let dir = directory("timeline-failed-preview");
    let source = dir.join("broken.mp4");
    let probe = dir.join("probe");
    std::fs::write(&source, "not a playable video").unwrap();
    std::fs::write(
        &probe,
        r#"#!/bin/sh
cat <<'JSON'
{"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":360,"avg_frame_rate":"10/1"}],
"format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"5.0","bit_rate":"1000"}}
JSON
"#,
    )
    .unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o700)).unwrap();

    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: probe,
        }),
        1280.,
        720.,
    );
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(source, window, cx))
    })
    .unwrap()
    .await
    .unwrap();

    // While loading or immediately after load starts, preview-play is disabled and playhead is absent.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if window.find("preview-play").disabled() == Some(true) {
            assert_eq!(window.find("timeline-track").disabled(), Some(true));
            assert!(window.try_find("timeline-playhead").is_none());
        }
    })
    .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        let failed = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window
                    .try_find("preview-status")
                    .is_some_and(|s| s.label() == Some(tr(Language::English, Text::PreviewFailed)))
            })
            .unwrap();
        if failed {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "preview did not fail");
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(20)).await })
            .await
            .unwrap();
    }

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("timeline-track").disabled(), Some(true));
        assert!(window.try_find("timeline-playhead").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn player_slider_and_timeline_playhead_show_the_same_position(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = make_clip_secs("playhead-sync", 10).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let seek_bounds = window.find("preview-seek").bounds();
        window.click_at(
            "preview-seek",
            gpui_kit::point(seek_bounds.size.width * 0.5, seek_bounds.size.height * 0.5),
            cx,
        );
    })
    .unwrap();

    let pos_text = wait_for_preview_position(cx, handle, |ms| ms >= 4_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let playhead = window.find("timeline-playhead");
        assert_eq!(playhead.value(), Some(pos_text.as_str()));

        let seek_bounds = window.find("preview-seek").bounds();
        let thumb_bounds = window
            .within("preview-seek")
            .find(("slider-thumb", 0u32))
            .bounds();
        let slider_ratio =
            (thumb_bounds.center().x - seek_bounds.origin.x) / seek_bounds.size.width;
        let playhead_ratio = (playhead.bounds().center().x - track.origin.x) / track.size.width;
        assert!(
            (slider_ratio - playhead_ratio).abs() < 0.03,
            "slider_ratio={slider_ratio} vs playhead_ratio={playhead_ratio}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn dragging_playhead_head_or_line_seeks_and_leaves_draft_unchanged(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, state, _) = open_with_state(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = make_clip_secs("playhead-drag", 10).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.add_source_path(path.clone(), window, cx)
        })
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    let draft_before = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("segment-add", cx);
            window.render_frame(cx);
            let playhead = window.find("timeline-playhead");
            assert!(
                playhead.bounds().size.width >= px(24.) && playhead.bounds().size.height >= px(24.),
                "playhead hit area too small: {:?}",
                playhead.bounds()
            );
            assert_eq!(
                playhead.label(),
                Some(tr(Language::English, Text::TimelinePlayhead))
            );
            state.read(cx).draft(&path).cloned().unwrap()
        })
        .unwrap();

    // Drag from the playhead head (top of playhead) to ~70% of track width.
    cx.update_window(handle, |_, window, cx| {
        let track = window.find("timeline-track").bounds();
        let playhead = window.find("timeline-playhead").bounds();
        let head_start = gpui_kit::point(playhead.center().x, playhead.origin.y + px(4.));
        let target = gpui_kit::point(track.origin.x + track.size.width * 0.7, head_start.y);
        window.drag(head_start, target, cx);
    })
    .unwrap();
    wait_for_preview_position(cx, handle, |ms| ms >= 5_500).await;
    cx.update(|cx| {
        assert_eq!(state.read(cx).draft(&path), Some(&draft_before));
    });

    // Drag from the playhead vertical line (near bottom of playhead) to ~20% of track width.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let playhead = window.find("timeline-playhead").bounds();
        let line_start = gpui_kit::point(playhead.center().x, playhead.bottom() - px(6.));
        let target = gpui_kit::point(track.origin.x + track.size.width * 0.2, line_start.y);
        window.drag(line_start, target, cx);
    })
    .unwrap();
    wait_for_preview_position(cx, handle, |ms| ms <= 3_000).await;
    cx.update(|cx| {
        assert_eq!(state.read(cx).draft(&path), Some(&draft_before));
    });
}

#[gpui_kit::test]
async fn playhead_keyboard_navigation_steps_1s_and_10s_clamped(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = make_clip_secs("playhead-keys", 25).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("timeline-playhead", cx);
        assert_eq!(window.find("timeline-playhead").focused(), Some(true));

        window.press("right", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:01"));

        window.press("shift-right", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:11"));
    })
    .unwrap();

    wait_for_preview_position(cx, handle, |ms| ms >= 10_000).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("left", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:10"));

        window.press("shift-left", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:00"));

        window.press("left", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:00"));

        for (key, expected) in [
            ("fn-right", "00:00:01"),
            ("fn-shift-right", "00:00:11"),
            ("fn-left", "00:00:10"),
            ("fn-shift-left", "00:00:00"),
        ] {
            window.press(key, cx);
            assert_eq!(
                window.find("timeline-playhead").value(),
                Some(expected),
                "{key}"
            );
        }

        window.press("shift-right", cx);
        for modifier in ["ctrl", "alt", "super"] {
            for key in ["left", "right", "shift-left", "shift-right"] {
                let key = format!("fn-{modifier}-{key}");
                window.press(&key, cx);
                assert_eq!(
                    window.find("timeline-playhead").value(),
                    Some("00:00:10"),
                    "{key}"
                );
            }
        }
        window.press("shift-left", cx);

        window.press("shift-right", cx);
        window.press("shift-right", cx);
        window.press("shift-right", cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:25"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn clicking_playhead_off_center_does_not_seek_and_drag_preserves_grab_offset(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = directory("playhead-grab-offset").join("clip.mp4");
    let fixture = path.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=64x48:r=30",
                    "-t",
                    "600",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-g",
                    "30",
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    // Clicking 5 px off-center inside the playhead hit box must not seek.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let playhead = window.find("timeline-playhead").bounds();
        window.click_at(
            "timeline-playhead",
            gpui_kit::point(playhead.size.width * 0.5 + px(5.), px(5.)),
            cx,
        );
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:00"));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:00"));
    })
    .unwrap();

    // Dragging from 5 px right of center to 105 px from track left must place playhead at 100 px.
    let (track_origin_x, expected_ms) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("timeline-track").bounds();
            let playhead = window.find("timeline-playhead").bounds();
            let head_y = playhead.top() + px(5.);
            let grab = gpui_kit::point(playhead.center().x + px(5.), head_y);
            let drop = gpui_kit::point(track.origin.x + px(105.), head_y);
            window.drag(grab, drop, cx);
            let expected_ms = (100.0 / f64::from(f32::from(track.size.width)) * 600_000.0) as u64;
            (track.origin.x, expected_ms)
        })
        .unwrap();
    wait_for_preview_position(cx, handle, |ms| ms >= expected_ms.saturating_sub(1_000)).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let center_x = window.find("timeline-playhead").bounds().center().x;
        let expected_x = track_origin_x + px(100.);
        assert!(
            (center_x - expected_x).abs() < px(1.5),
            "expected playhead at {expected_x:?} (preserving 5 px grab offset), got {center_x:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn quick_playhead_seeks_update_preview_readout_and_slider_together(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = make_clip_secs("playhead-quick-seek", 25).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("timeline-playhead", cx);
        window.press("shift-right", cx);
        window.press("shift-right", cx);
        window.render_frame(cx);

        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:20"));
        assert_eq!(
            window.find("preview-position").label(),
            Some("00:00:20 / 00:00:25")
        );
        let track = window.find("timeline-track").bounds();
        let playhead_ratio = (window.find("timeline-playhead").bounds().center().x
            - track.origin.x)
            / track.size.width;
        let seek_bounds = window.find("preview-seek").bounds();
        let thumb_bounds = window
            .within("preview-seek")
            .find(("slider-thumb", 0u32))
            .bounds();
        let slider_ratio =
            (thumb_bounds.center().x - seek_bounds.origin.x) / seek_bounds.size.width;
        assert!(
            (slider_ratio - playhead_ratio).abs() < 0.03,
            "slider_ratio={slider_ratio} vs playhead_ratio={playhead_ratio}"
        );
    })
    .unwrap();

    let pos_text = wait_for_preview_position(cx, handle, |ms| ms >= 19_000).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("timeline-playhead").value(),
            Some(pos_text.as_str())
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn dragging_playhead_without_redraw_between_events_seeks_and_releases(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (handle, view, _) = open_with_tools_and_size(
        cx,
        Language::English,
        Some(FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }),
        1280.,
        720.,
    );
    let path = make_clip_secs("playhead-no-redraw-drag", 25).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let start = window.find("timeline-playhead").bounds().center();
        let mid = gpui_kit::point(track.origin.x + track.size.width * 0.4, start.y);
        let drop = gpui_kit::point(track.origin.x + track.size.width * 0.8, start.y);
        let modifiers = window.modifiers();

        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseMoveEvent {
                position: mid,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: drop,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);

        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:20"));
        assert_eq!(
            window.find("preview-position").label(),
            Some("00:00:20 / 00:00:25")
        );

        // Moving after release must not keep dragging.
        window.dispatch_event(
            MouseMoveEvent {
                position: start,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        assert_eq!(window.find("timeline-playhead").value(), Some("00:00:20"));
    })
    .unwrap();
}

fn contains_bounds(outer: Bounds<gpui_kit::Pixels>, inner: Bounds<gpui_kit::Pixels>) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn bounds_disjoint(a: Bounds<gpui_kit::Pixels>, b: Bounds<gpui_kit::Pixels>) -> bool {
    a.right() <= b.origin.x
        || b.right() <= a.origin.x
        || a.bottom() <= b.origin.y
        || b.bottom() <= a.origin.y
}

fn open_with_zoom_and_scheduler(
    cx: &mut TestAppContext,
    language: Language,
    font_size: f32,
    width: f32,
    height: f32,
) -> (gpui_kit::AnyWindowHandle, Entity<WorkspaceView>) {
    use std::sync::Arc;
    use vaio_core::{
        ports::{events::EventSender, export_runner::ExportRunner, JobStore},
        services::job_scheduler::{JobScheduler, Limits},
    };
    use vaio_media::export_runner::FfmpegExportRunner;
    use vaio_storage::{Database, SqliteJobStore};

    let setup = watchdog::phase("setup");
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::component::Theme::global_mut(cx).font_size = px(font_size);
    });
    let (tx, rx) = mpsc::unbounded_channel();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = directory(&format!(
        "zoom-settings-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let store = SettingsStore::new(&dir);
    store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let tools = || FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let job_store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let runner: Arc<dyn ExportRunner> =
        Arc::new(FfmpegExportRunner::new(job_store.clone(), tools()));
    let scheduler = {
        let _guard = runtime().enter();
        JobScheduler::new(
            job_store,
            runner,
            EventSender(tx),
            Limits {
                downloads: 0,
                encodes: 0,
            },
        )
    };
    let (handle, view) = cx.update(|cx| {
        let state = cx.new(|_| {
            AppState::new(runtime().handle().clone(), Some(tools()), rx)
                .with_scheduler(Arc::new(scheduler))
        });
        let settings = cx.new(|cx| {
            SettingsView::new(
                store,
                Channel::Development,
                UpdateState::Idle,
                |_, _, _| {},
                cx,
            )
        });
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| WorkspaceView::with_audio(state.clone(), settings, false, window, cx))
            },
        )
        .unwrap()
    });
    cx.run_until_parked();
    drop(setup);
    (handle, view)
}

fn open_with_zoom(
    cx: &mut TestAppContext,
    language: Language,
    font_size: f32,
    width: f32,
    height: f32,
) -> (gpui_kit::AnyWindowHandle, Entity<WorkspaceView>) {
    open_with_zoom_and_scheduler(cx, language, font_size, width, height)
}

/// Adds a copy of `clip` as another video with one segment, so both export buttons exist.
async fn add_video_with_cuts(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<WorkspaceView>,
    clip: &std::path::Path,
) {
    let second = clip.with_file_name("second.mp4");
    std::fs::copy(clip, &second).unwrap();
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(second, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("segment-add", cx);
    })
    .unwrap();
    cx.run_until_parked();
}

async fn make_named_clip(dir_name: &str, file_name: &str, secs: u32) -> PathBuf {
    let _phase = watchdog::phase("fixture");
    let path = directory(dir_name).join(file_name);
    let fixture = path.clone();
    let duration = secs.to_string();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=64x48:rate=30",
                    "-t",
                    &duration,
                    "-c:v",
                    "libx264",
                ])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    path
}

fn check_in_region(
    window: &gpui_kit::Window,
    window_bounds: Bounds<gpui_kit::Pixels>,
    tag: &str,
    region_id: &'static str,
    control_id: String,
) {
    let region = window.find(region_id).bounds();
    let ctrl = window.find(control_id.clone());
    let b = ctrl.bounds();
    assert!(
        ctrl.visible(),
        "{tag}: {control_id} not visible (bounds={b:?}, region={:?})",
        window.find(region_id).bounds()
    );
    assert!(
        b.size.width > px(0.) && b.size.height > px(0.),
        "{tag}: {control_id} non-positive: {b:?}"
    );
    assert!(
        contains_bounds(region, b) && contains_bounds(window_bounds, b),
        "{tag}: {control_id} ({b:?}) outside {region_id} ({region:?})"
    );
}

#[gpui_kit::test]
async fn responsive_layout_keeps_controls_inside_regions_without_overlap(cx: &mut TestAppContext) {
    use vaio_desktop::ui::workspace::layout::layout_for;

    cx.executor().allow_parking();
    let long_name = format!("video-tiếng-việt-rất-dài-{}.mp4", "a".repeat(91));
    assert_eq!(long_name.chars().count(), 120);
    let clip = make_named_clip("responsive-bounds", &long_name, 15).await;

    for (width, height) in [(960., 600.), (1280., 720.), (1920., 1080.)] {
        for font_size in [16., 20., 24.] {
            let tag = format!("{width}x{height}@{font_size}");
            let (handle, view) = open_with_zoom(cx, Language::Vietnamese, font_size, width, height);
            add_video_with_cuts(cx, handle, &view, &clip).await;
            let source_path = clip.clone();
            cx.update_window(handle, |_, window, cx| {
                view.update(cx, |view, cx| view.add_source_path(source_path, window, cx))
            })
            .unwrap()
            .await
            .unwrap();
            wait_for_preview_loaded(cx, handle).await;

            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(window.rem_size(), px(font_size), "{tag}");
                window.click("segment-add", cx);
                window.render_frame(cx);
                window.click("timeline-playhead", cx);
                for _ in 0..6 {
                    window.press("right", cx);
                }
                window.render_frame(cx);
                if !window.find("segment-add").visible() {
                    window.scroll(
                        "inspector-content",
                        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                        cx,
                    );
                    window.render_frame(cx);
                }
                window.click("segment-add", cx);
                window.render_frame(cx);
                if !window.find("segment-1-start").visible() {
                    window.scroll(
                        "inspector-content",
                        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(400.))),
                        cx,
                    );
                    window.render_frame(cx);
                }

                let layout = layout_for(width / font_size, height / font_size);
                let window_bounds = Bounds::new(Default::default(), size(px(width), px(height)));
                let region_ids = [
                    "workspace-toolbar",
                    "workspace-sources",
                    "workspace-preview",
                    "workspace-inspector",
                    "workspace-timeline",
                    "workspace-queue",
                ];
                let mut region_bounds = Vec::new();
                for id in region_ids {
                    let elem = window.find(id);
                    assert!(elem.visible(), "{tag}: {id} should be visible");
                    let b = elem.bounds();
                    assert!(
                        b.size.width > px(0.) && b.size.height > px(0.),
                        "{tag}: {id} non-positive: {b:?}"
                    );
                    assert!(
                        contains_bounds(window_bounds, b),
                        "{tag}: {id} outside window: {b:?}"
                    );
                    region_bounds.push((id, b));
                }
                for i in 0..region_bounds.len() {
                    for j in (i + 1)..region_bounds.len() {
                        let (id_a, a) = region_bounds[i];
                        let (id_b, b) = region_bounds[j];
                        assert!(
                            bounds_disjoint(a, b),
                            "{tag}: {id_a} ({a:?}) intersects {id_b} ({b:?})"
                        );
                    }
                }

                check_in_region(window, window_bounds, &tag, "workspace-toolbar", "workspace-add".into());
                check_in_region(window, window_bounds, &tag, "workspace-toolbar", "workspace-settings".into());
                assert_eq!(
                    window.find("workspace-add").label(),
                    Some(tr(Language::Vietnamese, Text::WorkspaceAddFile)),
                    "{tag}: workspace-add must keep its text"
                );

                let source_id = format!("source:{}", clip.display());
                check_in_region(window, window_bounds, &tag, "workspace-sources", source_id);
                if !layout.source_strip {
                    check_in_region(window, window_bounds, &tag, "workspace-sources", "sources-title".into());
                }

                for id in [
                    "preview-title",
                    "preview-play",
                    "preview-mute",
                    "preview-seek",
                    "preview-position",
                ] {
                    check_in_region(window, window_bounds, &tag, "workspace-preview", id.into());
                }

                for id in ["timeline-track", "timeline-playhead"] {
                    check_in_region(window, window_bounds, &tag, "workspace-timeline", id.into());
                }

                for id in ["queue-title", "queue-toggle", "activity-log-button"] {
                    check_in_region(window, window_bounds, &tag, "workspace-queue", id.into());
                }

                for id in [
                    "export-button",
                    "process-all-button",
                ] {
                    check_in_region(window, window_bounds, &tag, "workspace-inspector", id.into());
                }
                assert_eq!(
                    window.find("export-button").label(),
                    Some(tr(Language::Vietnamese, Text::ExportThisVideo)),
                    "{tag}: export-button must keep its text"
                );
                if layout.details_tabs {
                    for tab in [0usize, 1usize] {
                        let inspector = window.find("workspace-inspector").bounds();
                        let tab_bounds = window.within("details-tabs").find(tab).bounds();
                        assert!(
                            contains_bounds(inspector, tab_bounds)
                                && contains_bounds(window_bounds, tab_bounds),
                            "{tag}: tab {tab} ({tab_bounds:?}) outside inspector ({inspector:?})"
                        );
                    }
                    for id in [
                        "segment-1-start",
                        "segment-1-end",
                        "segment-1-more",
                        "segment-1-remove",
                    ] {
                        check_in_region(window, window_bounds, &tag, "workspace-inspector", id.into());
                    }
                    assert_eq!(
                        window.find("segment-1-remove").label(),
                        Some(tr(Language::Vietnamese, Text::SegmentRemove)),
                        "{tag}: segment-1-remove must keep its label"
                    );
                    if !window.find("segment-2-remove").visible() {
                        window.scroll(
                            "inspector-content",
                            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                            cx,
                        );
                        window.render_frame(cx);
                    }
                    check_in_region(window, window_bounds, &tag, "workspace-inspector", "segment-2-remove".into());
                    window.within("details-tabs").click(1usize, cx);
                    window.render_frame(cx);
                    let inspector = window.find("workspace-inspector").bounds();
                    let panel = window.find("export-panel").bounds();
                    assert!(
                        panel.size.width > px(0.) && panel.size.height > px(0.),
                        "{tag}: export-panel non-positive: {panel:?}"
                    );
                    assert!(
                        panel.origin.x >= inspector.origin.x && panel.right() <= inspector.right(),
                        "{tag}: export-panel ({panel:?}) overflows inspector horizontally ({inspector:?})"
                    );
                    for id in ["export-title", "export-format", "export-mode-separate"] {
                        check_in_region(window, window_bounds, &tag, "workspace-inspector", id.into());
                    }
                    for id in ["export-folder", "export-folder-pick", "export-stem"] {
                        let content = window.find("inspector-content").bounds();
                        let ctrl = window.find(id);
                        if !ctrl.visible() || ctrl.bounds().bottom() > content.bottom() {
                            window.scroll(
                                "inspector-content",
                                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                                cx,
                            );
                            window.render_frame(cx);
                        }
                        check_in_region(window, window_bounds, &tag, "workspace-inspector", id.into());
                    }
                } else {
                    assert!(
                        window.try_find("details-tabs").is_none(),
                        "{tag}: details-tabs should be absent"
                    );
                    for id in [
                        "segment-1-start",
                        "segment-1-end",
                        "segment-1-start-preview",
                        "segment-1-end-preview",
                        "segment-1-remove",
                    ] {
                        check_in_region(window, window_bounds, &tag, "workspace-inspector", id.into());
                    }
                }
            })
            .unwrap();
            cx.update_window(handle, |_, window, _| window.remove_window())
                .unwrap();
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn process_all_with_invalid_field_switches_from_export_tab_to_segments_and_focuses(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (handle, view) = open_with_zoom(cx, Language::Vietnamese, 16., 960., 600.);
    let clip = make_named_clip("tab-reveal", "clip.mp4", 10).await;
    add_video_with_cuts(cx, handle, &view, &clip).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("segment-add", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("segment-1-end", cx);
        window.input("nope", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.within("details-tabs").click(1usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("export-folder").visible());
        assert!(window.try_find("segment-1-end").is_none());

        window.click("process-all-button", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let field = window.find("segment-1-end");
        assert!(field.visible(), "invalid field should become visible");
        assert_eq!(field.focused(), Some(true), "invalid field must be focused");
    })
    .unwrap();
}

#[gpui_kit::test]
fn permission_denied_job_wraps_without_overlapping_action_button_at_150_zoom(
    cx: &mut TestAppContext,
) {
    let (handle, _, _) = open_with_stored_jobs_zoom(
        cx,
        Language::English,
        vec![stored_job(
            21,
            JobState::Failed,
            "/tmp/videos/family-trip-recap.mp4",
            Some("permission denied"),
            Some(FailureKind::NoPermission),
        )],
        MIN_WINDOW_WIDTH_PX,
        MIN_WINDOW_HEIGHT_PX,
        24.,
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("queue-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.rem_size(), px(24.));
        let queue_bounds = window.find("workspace-queue").bounds();
        let name = window.find("job-21-name");
        let status = window.find("job-21-status");
        let copy = window.find("job-21-copy-details");
        assert!(name.visible() && name.bounds().size.width > px(0.));
        assert!(status.visible());
        assert!(copy.visible());
        let name_bounds = name.bounds();
        let status_bounds = status.bounds();
        let copy_bounds = copy.bounds();
        assert!(
            contains_bounds(queue_bounds, copy_bounds),
            "copy-details ({copy_bounds:?}) overflows workspace-queue ({queue_bounds:?})"
        );
        assert!(
            name_bounds.right() <= status_bounds.origin.x,
            "job-21-name ({name_bounds:?}) must sit to the left of job-21-status ({status_bounds:?})"
        );
        assert!(
            status_bounds.right() <= copy_bounds.origin.x && bounds_disjoint(status_bounds, copy_bounds),
            "job-21-status ({status_bounds:?}) overlaps or runs behind copy-details ({copy_bounds:?})"
        );
        let reason = tr(Language::English, failure_text(Some(FailureKind::NoPermission)));
        let label = status.label().unwrap_or_default();
        assert!(
            label.contains("Failed") && !label.contains('%') && label.contains(reason),
            "unexpected status label: {label:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn paused_preview_ticks_do_not_notify_workspace_while_tab_switch_rerenders(
    cx: &mut TestAppContext,
) {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    cx.executor().allow_parking();
    let (handle, view) = open_with_zoom(cx, Language::English, 16., 960., 600.);
    let clip = make_named_clip("paused-ticks", "clip.mp4", 5).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();

    // A card frame that arrives late is a real change: let every extraction finish first.
    for _ in 0..200 {
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).thumbnails().read(cx).pending()) == 0 {
            break;
        }
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(50)).await })
            .await
            .unwrap();
    }
    cx.run_until_parked();

    let notifications = Arc::new(AtomicUsize::new(0));
    let counter = notifications.clone();
    let _sub = cx.update(|cx| {
        cx.observe(&view, move |_, _| {
            counter.fetch_add(1, Ordering::SeqCst);
        })
    });

    for _ in 0..7 {
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(50)).await })
            .await
            .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(
        notifications.load(Ordering::SeqCst),
        0,
        "paused preview ticks must not notify the workspace"
    );

    cx.update_window(handle, |_, window, cx| {
        window.within("details-tabs").click(1usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            notifications.load(Ordering::SeqCst) >= 1,
            "switching details tab must still notify workspace"
        );
        assert!(window.find("export-panel").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn focusing_save_folder_wide_and_shrinking_selects_export_tab_and_keeps_typing(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (handle, view) = open_with_zoom(cx, Language::English, 16., 1280., 720.);
    let clip = make_named_clip("shrink-focus", "clip.mp4", 5).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();

    let before = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let content = window.find("inspector-content").bounds();
            let folder = window.find("export-folder");
            if !folder.visible() || folder.bounds().bottom() > content.bottom() {
                window.scroll(
                    "inspector-content",
                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                    cx,
                );
                window.render_frame(cx);
            }
            window.click("export-folder", cx);
            window.render_frame(cx);
            assert_eq!(window.find("export-folder").focused(), Some(true));
            window
                .find("export-folder")
                .value()
                .unwrap_or_default()
                .to_owned()
        })
        .unwrap();

    let visual = gpui_kit::VisualTestContext::from_window(handle, cx);
    visual.simulate_resize(size(px(960.), px(600.)));
    visual.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.within("details-tabs").find(0usize).visible());
        assert!(
            window.try_find("export-panel").is_some_and(|e| e.visible()),
            "Export tab must be selected when shrinking with save-folder focused"
        );
        assert_eq!(window.find("export-folder").focused(), Some(true));
        window.input("sub", cx);
        window.render_frame(cx);
        let after = window
            .find("export-folder")
            .value()
            .unwrap_or_default()
            .to_owned();
        assert_ne!(
            after, before,
            "typing after shrink must reach export-folder"
        );
        assert!(after.contains("sub"), "expected 'sub' in {after:?}");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn focusing_file_name_wide_and_shrinking_scrolls_it_into_view(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view) = open_with_zoom(cx, Language::English, 16., 1280., 720.);
    let clip = make_named_clip("shrink-stem-focus", "clip.mp4", 5).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let content = window.find("inspector-content").bounds();
        let stem = window.find("export-stem");
        if !stem.visible() || stem.bounds().bottom() > content.bottom() {
            window.scroll(
                "inspector-content",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                cx,
            );
            window.render_frame(cx);
        }
        window.click("export-stem", cx);
        window.render_frame(cx);
        assert_eq!(window.find("export-stem-input").focused(), Some(true));
    })
    .unwrap();

    let visual = gpui_kit::VisualTestContext::from_window(handle, cx);
    visual.simulate_resize(size(px(960.), px(600.)));
    visual.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.within("details-tabs").find(0usize).visible());
        assert!(
            window.try_find("export-panel").is_some_and(|e| e.visible()),
            "Export tab must be selected when shrinking with file name focused"
        );
        assert_eq!(window.find("export-stem-input").focused(), Some(true));
        let viewport = window.find("inspector-content").bounds();
        let field = window.find("export-stem").bounds();
        assert!(
            window.find("export-stem").visible() && contains_bounds(viewport, field),
            "focused File name field ({field:?}) must lie inside inspector-content viewport ({viewport:?})"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn unmounting_focused_details_control_moves_focus_to_visible_element(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (handle, view) = open_with_zoom(cx, Language::English, 16., 1280., 720.);
    let clip = make_named_clip("unmount-focus", "clip.mp4", 5).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;

    let hidden_focus = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("segment-add", cx);
            window.render_frame(cx);
            window.click("segment-1-end", cx);
            window.press("tab", cx);
            window.render_frame(cx);
            let focused = window.focused(cx).expect("segment-1-start-preview focused");
            assert_eq!(window.find("segment-1-start-preview").focused(), Some(true));
            focused
        })
        .unwrap();

    let visual = gpui_kit::VisualTestContext::from_window(handle, cx);
    visual.simulate_resize(size(px(960.), px(600.)));
    visual.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("segment-1-start-preview").is_none());
        assert!(
            !hidden_focus.is_focused(window),
            "unmounted control must not keep window focus"
        );
        window.press("tab", cx);
        window.render_frame(cx);
        assert_ne!(
            window.find("workspace-add").focused(),
            Some(true),
            "Tab must not restart at Add files when details focus was unmounted"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn every_window_opener_is_a_watched_setup_phase(cx: &mut TestAppContext) {
    assert!(watchdog::finished_phases().is_empty());
    let _ = open(cx, Language::English);
    assert_eq!(watchdog::finished_phases(), vec!["setup"]);
    let _ = open_with_stored_jobs(cx, Language::English, Vec::new());
    assert_eq!(watchdog::finished_phases(), vec!["setup"; 2]);
    let _ = open_with_zoom(cx, Language::English, 16., 1200., 800.);
    assert_eq!(watchdog::finished_phases(), vec!["setup"; 3]);
}

#[gpui_kit::test]
async fn clips_and_preview_waits_are_watched_phases(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (handle, view, _) = open(cx, Language::English);
    make_clip_secs("watched-clip", 5).await;
    let clip = make_named_clip("watched-named-clip", "clip.mp4", 5).await;
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(clip, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    wait_for_preview_loaded(cx, handle).await;
    wait_for_preview_position(cx, handle, |_| true).await;
    assert_eq!(
        watchdog::finished_phases(),
        vec!["setup", "fixture", "fixture", "wait", "wait"]
    );
}
