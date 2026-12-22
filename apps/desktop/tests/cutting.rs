mod watchdog;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    point, px, size, AppContext, Bounds, ElementId, Entity, InputEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, TestAppContext, TextRun,
    WindowBounds, WindowOptions,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc, sync::Semaphore};
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode},
        job::{Job, JobKind, JobState},
        time::TimeMs,
    },
    i18n::{tr, tr_fmt, Language, Text},
    ports::{
        events::EventSender,
        export_runner::{ExportRunner, RunFuture},
        JobStore,
    },
    services::job_scheduler::{JobScheduler, Limits},
    settings::Settings,
    update::UpdateState,
};
#[cfg(unix)]
use vaio_desktop::commands::export::{default_output_dir, default_output_dir_or_videos};
use vaio_desktop::{
    state::AppState,
    ui::{settings::SettingsView, workspace::WorkspaceView},
};
use vaio_media::{
    export_runner::{ExportJobPayload, FfmpegExportRunner},
    ffmpeg::FfmpegPaths,
};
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
        "vaio-cutting-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs the real FFmpeg runner, then holds the job in Running until the test opens the gate.
struct GatedRunner {
    inner: FfmpegExportRunner,
    gate: Arc<Semaphore>,
}
impl ExportRunner for GatedRunner {
    fn run<'a>(
        &'a self,
        job: &'a Job,
        progress: &'a mut (dyn FnMut(f32) + Send),
        cancel: tokio_util::sync::CancellationToken,
    ) -> RunFuture<'a> {
        Box::pin(async move {
            let result = self.inner.run(job, progress, cancel).await;
            self.gate.acquire().await.unwrap().forget();
            result
        })
    }
    fn cleanup_temp(&self, job: &Job) -> Result<(), vaio_core::ports::export_runner::RunFailure> {
        self.inner.cleanup_temp(job)
    }
}

struct Harness {
    handle: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    view: Entity<WorkspaceView>,
    store: Arc<dyn JobStore>,
    gate: Arc<Semaphore>,
    dir: PathBuf,
}

fn open(cx: &mut TestAppContext, language: Language, limits: Limits) -> Harness {
    open_at_size(cx, language, limits, 1400., 1600.)
}

fn open_at_size(
    cx: &mut TestAppContext,
    language: Language,
    limits: Limits,
    width: f32,
    height: f32,
) -> Harness {
    let setup = watchdog::phase("setup");
    cx.update(gpui_kit::init);
    let dir = directory("work");
    let store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let gate = Arc::new(Semaphore::new(0));
    let runner = Arc::new(GatedRunner {
        inner: FfmpegExportRunner::new(store.clone(), tools()),
        gate: gate.clone(),
    });
    let (tx, rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        Arc::new(JobScheduler::new(
            store.clone(),
            runner,
            EventSender(tx),
            limits,
        ))
    };
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let (handle, state, view) = cx.update(|cx| {
        let state = cx.new(|_| {
            AppState::new(runtime().handle().clone(), Some(tools()), rx).with_scheduler(scheduler)
        });
        let state_for_window = state.clone();
        let settings = cx.new(|cx| {
            SettingsView::new(
                settings_store,
                Channel::Development,
                UpdateState::Idle,
                |_, _, _| {},
                cx,
            )
        });
        let (handle, view) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| {
                    WorkspaceView::with_audio(state_for_window, settings, false, window, cx)
                })
            },
        )
        .unwrap();
        (handle, state, view)
    });
    cx.run_until_parked();
    drop(setup);
    Harness {
        handle,
        state,
        view,
        store,
        gate,
        dir,
    }
}

async fn make_fixture_secs(path: PathBuf, secs: u32) {
    let _phase = watchdog::phase("fixture");
    let duration = secs.to_string();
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
                    &duration,
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        })
        .await
        .unwrap();
}

async fn make_fixture(path: PathBuf) {
    make_fixture_secs(path, 8).await;
}

/// Creates the 8 s fixture next to nothing else and adds it as the selected source.
async fn add_source(cx: &mut TestAppContext, harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.join(name);
    make_fixture(path.clone()).await;
    let info = probe_and_add_source(cx, harness, &path).await;
    assert_eq!(info.duration.0, 8_000);
    path
}

async fn probe_and_add_source(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: &Path,
) -> vaio_core::domain::media::MediaInfo {
    let _phase = watchdog::phase("add source");
    let path_owned = path.to_path_buf();
    let task = cx
        .update_window(harness.handle, |_, window, cx| {
            harness
                .view
                .update(cx, |view, cx| view.add_source_path(path_owned, window, cx))
        })
        .unwrap();
    // A bounded wait: a stuck analysis fails this test in 30 seconds instead of hanging CI.
    let analysis = {
        let _guard = runtime().enter();
        tokio::time::timeout(Duration::from_secs(30), task)
    };
    let info = {
        let _phase = watchdog::phase("probe");
        analysis
            .await
            .expect("timed out analysing the fixture")
            .unwrap()
    };
    // The preview worker starts here: it loads the clip into libmpv on a blocking thread.
    let _phase = watchdog::phase("run until parked");
    cx.run_until_parked();
    info
}

async fn sleep(ms: u64) {
    runtime()
        .spawn(async move { tokio::time::sleep(Duration::from_millis(ms)).await })
        .await
        .unwrap();
}

async fn wait_until(cx: &mut TestAppContext, what: &str, mut done: impl FnMut() -> bool) {
    let _phase = watchdog::phase("wait");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if done() {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        sleep(10).await;
    }
}

fn render(cx: &mut TestAppContext, harness: &Harness) {
    cx.update_window(harness.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, harness: &Harness, id: &'static str) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
    render(cx, harness);
}

fn select_source_now(cx: &mut TestAppContext, harness: &Harness, path: &std::path::Path) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("source:{}", path.display()), cx);
    })
    .unwrap();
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
    render(cx, harness);
}

/// Adds a row (ids count up from 1 in a fresh window) and types its start and end.
fn add_row(cx: &mut TestAppContext, harness: &Harness, row: u32, start: &str, end: &str) {
    let _phase = watchdog::phase("add row");
    click(cx, harness, "segment-add");
    type_into(cx, harness, format!("segment-{row}-start"), start);
    type_into(cx, harness, format!("segment-{row}-end"), end);
}

fn button_disabled(cx: &mut TestAppContext, harness: &Harness, id: &'static str) -> bool {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).disabled() == Some(true)
    })
    .unwrap()
}

fn label_of(cx: &mut TestAppContext, harness: &Harness, id: String) -> Option<String> {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(id)
            .map(|element| element.label().unwrap_or_default().to_owned())
    })
    .unwrap()
}

fn payload_of(harness: &Harness, index: usize) -> (Job, ExportJobPayload) {
    let stored = harness.store.list().unwrap().remove(index);
    let payload = ExportJobPayload::from_json(&stored.payload).unwrap();
    (stored.job, payload)
}

fn no_run() -> Limits {
    Limits {
        downloads: 0,
        encodes: 0,
    }
}

async fn preview_ready(cx: &mut TestAppContext, harness: &Harness) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if !button_disabled(cx, harness, "preview-play") {
            return;
        }
        assert!(Instant::now() < deadline, "preview did not load");
        sleep(20).await;
    }
}

fn field_value(cx: &mut TestAppContext, harness: &Harness, id: &str) -> String {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.find(id.to_owned()).value().unwrap().to_owned()
    })
    .unwrap()
}

fn switch_time_unit(cx: &mut TestAppContext, harness: &Harness, id: &'static str) {
    let _phase = watchdog::phase("switch unit");
    click(cx, harness, "workspace-settings");
    click(cx, harness, id);
    click(cx, harness, "settings-close");
}

fn try_find(cx: &mut TestAppContext, harness: &Harness, id: &str) -> bool {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id.to_owned()).is_some()
    })
    .unwrap()
}

async fn timeline_fixture(cx: &mut TestAppContext, ranges: &[(u64, u64)]) -> Harness {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let path = add_source(cx, &harness, "timeline.mp4").await;
    preview_ready(cx, &harness).await;
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                for &(start, end) in ranges {
                    draft
                        .times
                        .create_drag(
                            TimeMs(start),
                            TimeMs(end),
                            TimeMs(8_000),
                            vaio_core::domain::time::TimeUnit::Milliseconds,
                        )
                        .unwrap();
                }
            })
        })
    });
    harness
}

fn drag_on_track(
    cx: &mut TestAppContext,
    harness: &Harness,
    handle: Option<&str>,
    from: f32,
    to: f32,
) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let at = |ratio| point(track.left() + track.size.width * ratio, track.center().y);
        let start = handle.map_or_else(
            || at(from),
            |id| window.find(id.to_owned()).bounds().center(),
        );
        window.drag(start, at(to), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn task18_empty_track_drag_creates_one_matching_row(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[]).await;
    drag_on_track(cx, &harness, None, 0.28, 0.47);
    assert_eq!(
        label_of(cx, &harness, "timeline-segment-1".into()).as_deref(),
        Some("Segment 1")
    );
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:02");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:04");
    assert!(!try_find(cx, &harness, "segment-2"));
}

#[gpui_kit::test]
async fn task18_dragging_a_handle_edits_only_its_row(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000), (6_000, 7_000)]).await;
    click(cx, &harness, "segment-1-start");
    drag_on_track(cx, &harness, Some("timeline-segment-1-start"), 0., 0.18);
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:04");
    assert_eq!(field_value(cx, &harness, "segment-2-start"), "00:00:06");
    assert_eq!(field_value(cx, &harness, "segment-2-end"), "00:00:07");
    assert!(!try_find(cx, &harness, "segment-3"));
}

#[gpui_kit::test]
async fn task18_start_handle_at_zero_resizes_without_scrubbing(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(0, 4_000)]).await;
    drag_on_track(cx, &harness, Some("timeline-segment-1-start"), 0., 0.25);
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01");
    assert_eq!(field_value(cx, &harness, "timeline-playhead"), "00:00:00");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let head = point(track.left() + px(2.), track.top() + px(5.));
        window.drag(head, head + point(track.size.width * 0.5, px(0.)), cx);
    })
    .unwrap();
    assert_eq!(field_value(cx, &harness, "timeline-playhead"), "00:00:04");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01");
}

#[gpui_kit::test]
async fn task18_handle_stops_at_its_neighbour(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (5_000, 6_000)]).await;
    drag_on_track(cx, &harness, Some("timeline-segment-1-end"), 0., 0.85);
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05");
    assert_eq!(field_value(cx, &harness, "segment-2-start"), "00:00:05");
}

#[gpui_kit::test]
async fn task18_drag_starting_in_a_segment_body_shows_a_hint(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000)]).await;
    drag_on_track(cx, &harness, None, 0.375, 0.8);
    assert!(!try_find(cx, &harness, "segment-2"));
    assert_eq!(
        label_of(cx, &harness, "timeline-hint".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentAddOverlaps)),
    );
}

#[gpui_kit::test]
async fn task18_playhead_drag_preserves_segment_hint(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000)]).await;
    drag_on_track(cx, &harness, None, 0.375, 0.8);
    let hint = Some(tr(Language::English, Text::SegmentAddOverlaps));
    assert_eq!(
        label_of(cx, &harness, "timeline-hint".into()).as_deref(),
        hint
    );

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let head = point(track.left() + px(2.), track.top() + px(5.));
        window.drag(head, head + point(track.size.width * 0.5, px(0.)), cx);
    })
    .unwrap();
    assert_eq!(field_value(cx, &harness, "timeline-playhead"), "00:00:04");
    assert_eq!(
        label_of(cx, &harness, "timeline-hint".into()).as_deref(),
        hint
    );

    drag_on_track(cx, &harness, None, 0.65, 0.9);
    assert!(!try_find(cx, &harness, "timeline-hint"));
}

#[gpui_kit::test]
async fn task18_playhead_drag_keeps_closed_hand_across_track(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000)]).await;
    let pointer = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("timeline-track").bounds();
            let head = point(track.left() + px(5.), track.top() + px(5.));
            let pointer = window.find("timeline-segment-1-start").bounds().center();
            let modifiers = window.modifiers();
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: head,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
            window.dispatch_event(
                MouseMoveEvent {
                    position: pointer,
                    pressed_button: Some(MouseButton::Left),
                    modifiers,
                }
                .to_platform_input(),
                cx,
            );
            pointer
        })
        .unwrap();
    assert_eq!(
        cx.update(|cx| cx.debug_state()["windows"][0]["cursor_style"].clone()),
        "ClosedHand"
    );

    cx.update_window(harness.handle, |_, window, cx| {
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: pointer,
                modifiers: window.modifiers(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| cx.debug_state()["windows"][0]["cursor_style"].clone()),
        "ResizeLeftRight"
    );
}

#[gpui_kit::test]
async fn task18_new_segment_stops_at_its_neighbour_and_matches_list_order(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(4_000, 6_000)]).await;
    drag_on_track(cx, &harness, None, 0.28, 0.65);
    assert_eq!(field_value(cx, &harness, "segment-2-end"), "00:00:04");
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let earlier = window.find("timeline-segment-2");
        let later = window.find("timeline-segment-1");
        assert!(earlier.bounds().left() < later.bounds().left());
        assert!(window.find("segment-2").bounds().top() < window.find("segment-1").bounds().top());
        assert_eq!(earlier.label(), window.find("segment-2-name").label());
        assert_eq!(later.label(), window.find("segment-1-name").label());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn task18_clicking_a_segment_selects_it_in_both_views(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    for (target, selected, other) in [("timeline-segment-2", 2, 1), ("segment-1", 1, 2)] {
        click(cx, &harness, target);
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            for prefix in ["segment", "timeline-segment"] {
                assert_eq!(
                    window.find(format!("{prefix}-{selected}")).selected(),
                    Some(true)
                );
                assert_eq!(
                    window.find(format!("{prefix}-{other}")).selected(),
                    Some(false)
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn task18_retyping_after_backspace_preserves_hidden_milliseconds(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = harness.dir.join("clip.mp4");
    make_fixture_secs(source.clone(), 53).await;
    probe_and_add_source(cx, &harness, &source).await;
    switch_time_unit(cx, &harness, "settings-unit-ms");
    add_row(cx, &harness, 1, "1.200", "52.700");
    switch_time_unit(cx, &harness, "settings-unit-seconds");

    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:52");
    type_into(cx, &harness, "segment-1-end".into(), "5");
    cx.update_window(harness.handle, |_, window, cx| {
        window.press("backspace", cx);
        window.input("00:00:52", cx);
    })
    .unwrap();
    cx.update(|cx| {
        let times = harness.state.read(cx).selected_times().unwrap();
        assert_eq!(times.list().segments()[0].end().0, 52_700);
    });
}

#[gpui_kit::test]
async fn add_without_preview_uses_the_first_free_gap(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = add_source(cx, &harness, "clip.mp4").await;
    select_source_now(cx, &harness, &source);
    cx.update_window(harness.handle, |_, window, cx| {
        for _ in 0..2 {
            window.render_frame(cx);
            assert_eq!(window.find("preview-play").disabled(), Some(true));
            window.click("segment-add", cx);
        }
    })
    .unwrap();
    assert_eq!(field_value(cx, &harness, "segment-2-start"), "00:00:05");
    assert_eq!(field_value(cx, &harness, "segment-2-end"), "00:00:08");
}

#[gpui_kit::test]
async fn invalid_time_replacement_keeps_the_last_committed_end(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = harness.dir.join("clip.mp4");
    make_fixture_secs(source.clone(), 40).await;
    probe_and_add_source(cx, &harness, &source).await;
    click(cx, &harness, "segment-add");
    type_into(cx, &harness, "segment-1-end".into(), "30");
    click(cx, &harness, "segment-1-start");
    cx.update(|cx| {
        let draft = harness.state.read(cx).draft(&source).unwrap();
        assert_eq!(draft.times.list().segments()[0].end().0, 30_000);
    });

    type_into(cx, &harness, "segment-1-end".into(), "4");
    cx.update_window(harness.handle, |_, window, cx| window.input("5", cx))
        .unwrap();
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "45");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).as_deref(),
        Some(tr_fmt(Language::English, Text::SegmentErrorBeyond, &["00:00:40"]).as_str())
    );
    assert!(button_disabled(cx, &harness, "export-button"));
    cx.update(|cx| {
        let draft = harness.state.read(cx).draft(&source).unwrap();
        assert_eq!(draft.times.list().segments()[0].end().0, 30_000);
    });
}

#[gpui_kit::test]
async fn switching_to_milliseconds_revalidates_a_pending_fraction(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "second.mp4").await;
    click(cx, &harness, "segment-add");
    let source = add_source(cx, &harness, "clip.mp4").await;
    click(cx, &harness, "segment-add");
    type_into(cx, &harness, "segment-1-start".into(), "1.5");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentErrorFraction))
    );
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "1.5");
    // The field in error keeps Process All clickable, so that it can show the field.
    assert!(!button_disabled(cx, &harness, "process-all-button"));
    let first_error = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let draft = harness.state.read(cx).draft(&source).unwrap();
            draft.times.first_error(TimeMs(8_000))
        })
    };
    assert!(first_error(cx).is_some());
    add_source(cx, &harness, "other.mp4").await;
    switch_time_unit(cx, &harness, "settings-unit-ms");
    assert_eq!(
        first_error(cx),
        None,
        "the accepted fraction must leave the unselected draft without an error"
    );
    select_source_now(cx, &harness, &source);
    cx.run_until_parked();
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_none());
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01.500");
    assert!(!button_disabled(cx, &harness, "export-button"));
    cx.update(|cx| {
        let draft = harness.state.read(cx).draft(&source).unwrap();
        assert_eq!(draft.times.list().segments()[0].start().0, 1_500);
    });
}

#[gpui_kit::test]
async fn segment_field_labels_are_visible_at_the_minimum_size(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 960., 600.);
    add_source(cx, &harness, "clip.mp4").await;
    click(cx, &harness, "segment-add");
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        for (label, field, key) in [
            (
                "segment-1-start-label",
                "segment-1-start",
                Text::SegmentStart,
            ),
            ("segment-1-end-label", "segment-1-end", Text::SegmentEnd),
        ] {
            let label = window.find(label);
            let field = window.find(field);
            assert!(label.visible() && field.visible());
            assert_eq!(label.label(), Some(tr(Language::English, key)));
            assert!(label.bounds().bottom() <= field.bounds().top());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn source_duration_follows_the_display_unit(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let path = add_source(cx, &harness, "clip.mp4").await;
    let id = format!("source:{}", path.display());
    assert_eq!(
        label_of(cx, &harness, id.clone()).as_deref(),
        Some("clip.mp4 · 00:00:08")
    );
    switch_time_unit(cx, &harness, "settings-unit-ms");
    assert_eq!(
        label_of(cx, &harness, id).as_deref(),
        Some("clip.mp4 · 00:00:08.000")
    );
}

#[gpui_kit::test]
async fn opening_the_window_is_a_watched_setup_phase(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    assert!(watchdog::finished_phases().is_empty());
    let _harness = open(cx, Language::English, no_run());
    assert_eq!(watchdog::finished_phases(), vec!["setup"]);
}

#[gpui_kit::test]
async fn rows_and_preview_default_to_seconds_without_milliseconds(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    assert_eq!(
        label_of(cx, &harness, "preview-position".into()).unwrap(),
        "00:00:00 / 00:00:08"
    );
    click(cx, &harness, "segment-add");
    assert_eq!(
        label_of(cx, &harness, "segment-1-name".into()).unwrap(),
        "Segment 1"
    );
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:00");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05");

    switch_time_unit(cx, &harness, "settings-unit-ms");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:00.000");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05.000");
}

#[gpui_kit::test]
async fn switching_time_unit_updates_display_without_changing_stored_values(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    switch_time_unit(cx, &harness, "settings-unit-ms");
    add_row(cx, &harness, 1, "00:00:01.250", "00:00:04.750");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01.250");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:04.750");

    switch_time_unit(cx, &harness, "settings-unit-seconds");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:04");
    assert_eq!(
        label_of(cx, &harness, "preview-position".into()).unwrap(),
        "00:00:00 / 00:00:08"
    );

    switch_time_unit(cx, &harness, "settings-unit-ms");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:01.250");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:04.750");
    click(cx, &harness, "export-button");
    wait_until(cx, "the queued job", || {
        !harness.store.list().unwrap().is_empty()
    })
    .await;
    let (_, payload) = payload_of(&harness, 0);
    assert_eq!(payload.segments, vec![(1_250, 4_750)]);
}

#[gpui_kit::test]
async fn retyping_the_shown_seconds_preserves_hidden_milliseconds(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = harness.dir.join("clip.mp4");
    make_fixture_secs(source.clone(), 53).await;
    probe_and_add_source(cx, &harness, &source).await;
    switch_time_unit(cx, &harness, "settings-unit-ms");
    add_row(cx, &harness, 1, "1.200", "52.700");
    switch_time_unit(cx, &harness, "settings-unit-seconds");

    for (field, prefix, last_digit, shown) in [
        ("segment-1-start", "00:00:0", "1", "00:00:01"),
        ("segment-1-end", "00:00:5", "2", "00:00:52"),
    ] {
        assert_eq!(field_value(cx, &harness, field), shown);
        type_into(cx, &harness, field.into(), prefix);
        cx.update_window(harness.handle, |_, window, cx| window.input(last_digit, cx))
            .unwrap();
        assert_eq!(field_value(cx, &harness, field), shown);
    }
    click(cx, &harness, "export-button");
    wait_until(cx, "the queued job", || {
        !harness.store.list().unwrap().is_empty()
    })
    .await;
    let (_, payload) = payload_of(&harness, 0);
    assert_eq!(payload.segments, vec![(1_200, 52_700)]);
}

#[gpui_kit::test]
async fn fraction_is_rejected_in_seconds_mode_and_subsecond_segment_shows_hint(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "1.5", "4");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentErrorFraction))
    );
    assert!(button_disabled(cx, &harness, "export-button"));

    switch_time_unit(cx, &harness, "settings-unit-ms");
    type_into(cx, &harness, "segment-1-start".into(), "5.200");
    type_into(cx, &harness, "segment-1-end".into(), "5.600");
    switch_time_unit(cx, &harness, "settings-unit-seconds");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "00:00:05");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05");
    assert_eq!(
        label_of(cx, &harness, "segment-1-short".into()).as_deref(),
        Some("< 1 s")
    );
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_none());
    assert!(!button_disabled(cx, &harness, "export-button"));
}

#[gpui_kit::test]
async fn add_segment_refusal_and_row_selection(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let path = add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    click(cx, &harness, "preview-seek");
    let deadline = Instant::now() + Duration::from_secs(10);
    let position = loop {
        cx.run_until_parked();
        let readout = label_of(cx, &harness, "preview-position".into()).unwrap();
        let (position, _) = readout.split_once(" / ").unwrap();
        if position != "00:00:00" {
            break position.to_owned();
        }
        assert!(Instant::now() < deadline, "preview did not seek");
        sleep(20).await;
    };
    click(cx, &harness, "segment-add");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), position);
    assert!(label_of(cx, &harness, "segment-add-hint".into()).is_none());
    click(cx, &harness, "segment-add");
    assert!(label_of(cx, &harness, "segment-add-hint".into()).is_some());
    assert!(!try_find(cx, &harness, "segment-2-start"));

    // Clear selection, then click the row to verify clicking selects it again.
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |d| d.selected = None)
        });
        assert!(harness.state.read(cx).selected_times().is_some());
    });
    click(cx, &harness, "segment-1");
    cx.update(|cx| {
        assert_eq!(
            harness.state.read(cx).draft(&path).and_then(|d| d.selected),
            Some(vaio_core::draft::list::SegmentId(1))
        );
    });
}

#[gpui_kit::test]
async fn overlap_typed_in_row_2_shows_error_and_disables_export(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "3", "6");
    add_row(cx, &harness, 2, "0", "4");
    assert_eq!(
        label_of(cx, &harness, "segment-2-error".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentErrorOverlaps))
    );
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let start = window.find("segment-2-start").bounds();
        let end = window.find("segment-2-end").bounds();
        let error = window.find("segment-2-error").bounds();
        let preview = window.find("segment-2-end-preview").bounds();
        assert!(
            error.left() >= start.right()
                && error.top() >= end.bottom()
                && error.bottom() <= preview.top(),
            "overlap error should appear directly under the end field: {error:?}"
        );
    })
    .unwrap();
    assert!(button_disabled(cx, &harness, "export-button"));
}

#[gpui_kit::test]
async fn readding_source_with_shorter_duration_shows_error_and_disables_export(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let path = add_source(cx, &harness, "clip.mp4").await;
    click(cx, &harness, "segment-add");
    assert!(!button_disabled(cx, &harness, "export-button"));

    make_fixture_secs(path.clone(), 3).await;
    let info = probe_and_add_source(cx, &harness, &path).await;
    assert_eq!(info.duration.0, 3_000);
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).unwrap(),
        tr_fmt(Language::English, Text::SegmentErrorBeyond, &["00:00:03"])
    );
    assert!(button_disabled(cx, &harness, "export-button"));
}

#[gpui_kit::test]
async fn set_start_from_preview_fills_the_focused_start_field(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    add_row(cx, &harness, 1, "2", "5");
    click(cx, &harness, "segment-1-start");
    let position = label_of(cx, &harness, "preview-position".into()).unwrap();
    click(cx, &harness, "segment-1-start-preview");
    assert_eq!(
        field_value(cx, &harness, "segment-1-start"),
        position.split(" / ").next().unwrap()
    );
}

#[gpui_kit::test]
async fn rejected_preview_end_keeps_the_field_and_export_available(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    add_row(cx, &harness, 1, "2", "00:00:05");
    let previous = field_value(cx, &harness, "segment-1-end");
    click(cx, &harness, "segment-1-end-preview");
    assert_eq!(field_value(cx, &harness, "segment-1-end"), previous);
    assert_eq!(
        label_of(cx, &harness, "segment-1-preview-message".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentErrorReversed))
    );
    assert!(
        !button_disabled(cx, &harness, "export-button"),
        "a rejected preview update must leave the valid draft exportable"
    );
}

#[gpui_kit::test]
async fn buttons_are_disabled_until_a_video_is_loaded(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    assert!(button_disabled(cx, &harness, "segment-add"));
    let source = add_source(cx, &harness, "clip.mp4").await;
    click(cx, &harness, "segment-add");
    // Reselecting resets the preview before GPUI polls the worker's next snapshot.
    select_source_now(cx, &harness, &source);
    assert!(button_disabled(cx, &harness, "preview-play"));
    assert!(button_disabled(cx, &harness, "segment-1-start-preview"));
    assert!(button_disabled(cx, &harness, "segment-1-end-preview"));
    preview_ready(cx, &harness).await;
    assert!(!button_disabled(cx, &harness, "segment-1-start-preview"));
    assert!(!button_disabled(cx, &harness, "segment-1-end-preview"));
}

#[gpui_kit::test]
async fn preview_refusal_clears_after_editing_the_other_field(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    add_row(cx, &harness, 1, "2", "5");
    click(cx, &harness, "segment-1-end-preview");
    assert_eq!(
        label_of(cx, &harness, "segment-1-preview-message".into()).unwrap(),
        tr(Language::English, Text::SegmentErrorReversed)
    );
    type_into(cx, &harness, "segment-1-start".into(), "1");
    assert_eq!(
        label_of(cx, &harness, "segment-1-preview-message".into()),
        None
    );
}

#[gpui_kit::test]
async fn position_is_written_in_a_format_the_field_accepts(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    preview_ready(cx, &harness).await;
    add_row(cx, &harness, 1, "2", "5");
    click(cx, &harness, "segment-1-start-preview");
    let value = field_value(cx, &harness, "segment-1-start");
    assert!(vaio_core::domain::time::TimeMs::parse(&value).is_ok());
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_none());
}

#[gpui_kit::test]
async fn valid_segments_create_a_queued_job(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = add_source(cx, &harness, "clip.mp4").await;
    switch_time_unit(cx, &harness, "settings-unit-ms");
    add_row(cx, &harness, 1, "1", "00:00:03.500");
    cx.update(|cx| {
        let draft = harness.state.read(cx).draft(&source).unwrap();
        assert_eq!(draft.times.list().segments()[0].end().0, 3_500);
    });
    assert!(!button_disabled(cx, &harness, "export-button"));
    click(cx, &harness, "export-button");
    wait_until(cx, "the queued job", || {
        !harness.store.list().unwrap().is_empty()
    })
    .await;
    assert_eq!(harness.store.list().unwrap().len(), 1);
    let (job, payload) = payload_of(&harness, 0);
    assert_eq!(job.kind(), JobKind::Cut);
    assert_eq!(job.state(), JobState::Queued);
    assert_eq!(payload.source, source);
    assert_eq!(payload.segments, vec![(1_000, 3_500)]);
    assert_eq!(payload.cut, CutMode::Fast);
    assert_eq!(payload.export, ExportMode::Separate);
    assert_eq!(payload.stem, "clip");
    assert_eq!(payload.out_dir, harness.dir.join("clip-export"));
    assert!(payload.out_dir.is_dir());
    cx.run_until_parked();
    assert_eq!(
        label_of(cx, &harness, "export-status".into()).unwrap(),
        tr_fmt(
            Language::English,
            Text::ExportQueued,
            &[&job.id().0.to_string()]
        )
    );
}

#[gpui_kit::test]
async fn invalid_time_text_marks_the_row_and_blocks_export(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    assert!(button_disabled(cx, &harness, "export-button"), "empty list");
    add_row(cx, &harness, 1, "abc", "3");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).as_deref(),
        Some(tr(Language::English, Text::SegmentErrorInvalidSeconds))
    );
    assert!(button_disabled(cx, &harness, "export-button"));
    type_into(cx, &harness, "segment-1-start".into(), "1");
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_none());
    assert!(!button_disabled(cx, &harness, "export-button"));
    type_into(cx, &harness, "segment-1-end".into(), "9");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).unwrap(),
        tr_fmt(Language::English, Text::SegmentErrorBeyond, &["00:00:08"])
    );
    assert!(button_disabled(cx, &harness, "export-button"));
    click(cx, &harness, "segment-1-remove");
    click(cx, &harness, "delete-confirm");
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_none());
    assert!(button_disabled(cx, &harness, "export-button"));
    assert!(harness.store.list().unwrap().is_empty());
}

async fn reversed_segment_case(cx: &mut TestAppContext, language: Language) {
    cx.executor().allow_parking();
    let harness = open(cx, language, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "5", "2");
    let expected = tr(language, Text::SegmentErrorReversed);
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).unwrap(),
        expected
    );
    assert!(button_disabled(cx, &harness, "export-button"));
    type_into(cx, &harness, "segment-1-end".into(), "5");
    assert_eq!(
        label_of(cx, &harness, "segment-1-error".into()).unwrap(),
        expected,
        "equal start and end"
    );
    assert!(button_disabled(cx, &harness, "export-button"));
}

#[gpui_kit::test]
async fn reversed_segment_shows_the_english_error(cx: &mut TestAppContext) {
    reversed_segment_case(cx, Language::English).await;
}

#[gpui_kit::test]
async fn reversed_segment_shows_the_vietnamese_error(cx: &mut TestAppContext) {
    reversed_segment_case(cx, Language::Vietnamese).await;
}

#[gpui_kit::test]
async fn three_segments_merged_creates_one_merge_job(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "4", "5");
    add_row(cx, &harness, 2, "2", "3");
    add_row(cx, &harness, 3, "0", "1");
    click(cx, &harness, "export-mode-merged");
    click(cx, &harness, "export-button");
    wait_until(cx, "the merge job", || {
        !harness.store.list().unwrap().is_empty()
    })
    .await;
    sleep(100).await;
    assert_eq!(harness.store.list().unwrap().len(), 1);
    let (job, payload) = payload_of(&harness, 0);
    assert_eq!(job.kind(), JobKind::Merge);
    assert_eq!(payload.export, ExportMode::Merged);
    assert_eq!(
        payload.segments,
        vec![(0, 1_000), (2_000, 3_000), (4_000, 5_000)]
    );
}

#[gpui_kit::test]
async fn invalid_name_is_reported_in_the_selected_language(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::Vietnamese, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "0", "1");
    type_into(cx, &harness, "export-stem".into(), "a/b");
    click(cx, &harness, "export-button");
    let message = wait_label(cx, &harness, "toast-message").await;
    assert_eq!(label_of(cx, &harness, "export-error".into()), None);
    assert_eq!(message, tr(Language::Vietnamese, Text::ExportErrorStem));
    assert!(harness.store.list().unwrap().is_empty());
}

async fn wait_label(cx: &mut TestAppContext, harness: &Harness, id: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if let Some(label) = label_of(cx, harness, id.to_owned()) {
            return label;
        }
        assert!(Instant::now() < deadline, "no element {id}");
        sleep(10).await;
    }
}

#[gpui_kit::test]
async fn export_does_not_block_the_ui_thread(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, Limits::default());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "0", "6");
    click(cx, &harness, "export-button");
    let state_of = |harness: &Harness| harness.store.list().unwrap().first().map(|s| s.job.state());
    wait_until(cx, "the job to run", || {
        state_of(&harness) == Some(JobState::Running)
    })
    .await;
    // The runner holds the job in Running until the gate opens, so this click
    // is handled by the window while the export is genuinely in progress.
    let started = Instant::now();
    click(cx, &harness, "queue-toggle");
    assert!(started.elapsed() < Duration::from_secs(2));
    cx.update_window(harness.handle, |_, window, _| {
        assert!(window.try_find("queue-rows").is_none(), "click not handled");
    })
    .unwrap();
    assert_eq!(state_of(&harness), Some(JobState::Running));
    harness.gate.add_permits(1);
    wait_until(cx, "the job to finish", || {
        state_of(&harness) == Some(JobState::Succeeded)
    })
    .await;
    let (_, payload) = payload_of(&harness, 0);
    assert!(payload.out_dir.join("clip-01.mp4").is_file());
}

#[cfg(unix)] // the test spells absolute paths the Unix way
#[gpui_kit::test]
async fn output_folder_defaults_next_to_the_source_in_a_new_subfolder_never_over_it(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    // A file already owns the first candidate name, so the default must pick a free one.
    std::fs::write(harness.dir.join("clip-export"), "occupied").unwrap();
    let source = add_source(cx, &harness, "clip.mp4").await;
    let shown = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("export-folder").value().map(str::to_owned)
        })
        .unwrap()
        .unwrap();
    let expected = harness.dir.join("clip-export (2)");
    assert_eq!(Path::new(&shown), expected);
    assert_ne!(Path::new(&shown), source.parent().unwrap());
    assert!(!expected.exists());
    let name = cx
        .update_window(harness.handle, |_, window, _| {
            window.find("export-stem").value().map(str::to_owned)
        })
        .unwrap();
    assert_eq!(name.as_deref(), Some("clip"));
    assert_eq!(
        default_output_dir(Path::new("/media/a.mkv"), &|_| false),
        Some(PathBuf::from("/media/a-export"))
    );
    assert_eq!(
        default_output_dir(Path::new("/media/a.mkv"), &|p| p
            == Path::new("/media/a-export")
            || p == Path::new("/media/a-export (2)")),
        Some(PathBuf::from("/media/a-export (3)"))
    );
    assert_eq!(
        default_output_dir(Path::new("relative.mkv"), &|_| false),
        None
    );
}

#[gpui_kit::test]
async fn selecting_a_source_applies_the_default_folder_after_the_background_check(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = add_source(cx, &harness, "clip.mp4").await;
    add_source(cx, &harness, "other.mp4").await;

    select_source_now(cx, &harness, &source);
    // Reserve the first candidate before the background executor runs.
    std::fs::write(harness.dir.join("clip-export"), "occupied").unwrap();
    cx.run_until_parked();

    assert_eq!(
        field_value(cx, &harness, "export-folder"),
        harness.dir.join("clip-export (2)").to_string_lossy()
    );
}

#[gpui_kit::test]
async fn a_folder_typed_meanwhile_is_not_overwritten_by_the_default_folder(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = add_source(cx, &harness, "clip.mp4").await;
    add_source(cx, &harness, "other.mp4").await;

    select_source_now(cx, &harness, &source);
    let folder_while_pending = field_value(cx, &harness, "export-folder");
    let chosen = harness.dir.join("chosen");
    let chosen = chosen.to_string_lossy();
    type_into(cx, &harness, "export-folder".into(), &chosen);

    assert_eq!(
        folder_while_pending, "",
        "default folder must still be pending when the user types"
    );
    assert_eq!(field_value(cx, &harness, "export-folder"), chosen);
}

/// Deletes a source. Windows refuses while a frame extraction is still reading it.
fn delete_source(path: &std::path::Path) {
    for _ in 0..100 {
        if std::fs::remove_file(path).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::fs::remove_file(path).unwrap();
}

#[gpui_kit::test]
async fn export_fails_with_a_source_error_when_the_file_was_deleted(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let source = add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "0", "1");
    delete_source(&source);
    click(cx, &harness, "export-button");
    let message = wait_label(cx, &harness, "toast-message").await;
    assert_eq!(label_of(cx, &harness, "export-error".into()), None);
    assert_eq!(message, tr(Language::English, Text::SourceErrorNotFound));
    assert!(harness.store.list().unwrap().is_empty());
    assert!(!harness.dir.join("clip-export").exists());
}

#[gpui_kit::test]
async fn folder_button_starts_at_the_saved_folder(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    let saved = harness.dir.join("saved-out");
    let saved_text = saved.to_string_lossy().into_owned();
    type_into(cx, &harness, "export-folder".into(), &saved_text);
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("export-folder-pick").visible());
        assert_eq!(
            harness.view.read(cx).export_folder_start_dir(cx),
            Some(saved)
        );
    })
    .unwrap();
}

/// A folder inside the harness folder that nobody can write to.
#[cfg(unix)]
fn read_only_folder(harness: &Harness, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let folder = harness.dir.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    folder
}

#[cfg(unix)]
fn make_writable(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Blank;
impl gpui_kit::Render for Blank {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

/// Another window takes the focus away and the harness window gets it back.
fn focus_the_window_again(cx: &mut TestAppContext, harness: &Harness) {
    cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Blank)).unwrap();
    });
    cx.run_until_parked();
    cx.update_window(harness.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
}

#[cfg(unix)]
#[gpui_kit::test]
async fn typing_an_unwritable_folder_shows_a_message_under_the_field(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    let folder = read_only_folder(&harness, "locked");
    type_into(
        cx,
        &harness,
        "export-folder".into(),
        &folder.to_string_lossy(),
    );
    let message = wait_label(cx, &harness, "export-folder-note").await;
    make_writable(&folder);
    assert_eq!(
        message,
        tr(Language::English, Text::ExportErrorFolderNotWritable)
    );
}

#[cfg(unix)]
#[gpui_kit::test]
async fn focusing_the_window_again_rechecks_the_folder(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    let folder = harness.dir.join("later-locked");
    std::fs::create_dir_all(&folder).unwrap();
    type_into(
        cx,
        &harness,
        "export-folder".into(),
        &folder.to_string_lossy(),
    );
    sleep(900).await;
    cx.run_until_parked();
    assert_eq!(label_of(cx, &harness, "export-folder-note".into()), None);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    focus_the_window_again(cx, &harness);
    let message = wait_label(cx, &harness, "export-folder-note").await;
    make_writable(&folder);
    assert_eq!(
        message,
        tr(Language::English, Text::ExportErrorFolderNotWritable)
    );
}

#[cfg(unix)]
#[gpui_kit::test]
async fn export_with_an_unwritable_folder_queues_nothing_and_shows_an_error_toast(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    add_row(cx, &harness, 1, "0", "1");
    let folder = read_only_folder(&harness, "locked");
    type_into(
        cx,
        &harness,
        "export-folder".into(),
        &folder.to_string_lossy(),
    );
    click(cx, &harness, "export-button");
    let message = wait_label(cx, &harness, "toast-message").await;
    make_writable(&folder);
    assert_eq!(
        message,
        tr(Language::English, Text::ExportErrorFolderNotWritable)
    );
    assert!(harness.store.list().unwrap().is_empty());
}

#[gpui_kit::test]
async fn recreated_folder_shows_an_info_toast(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    let folder = harness.dir.join("vanishing");
    std::fs::create_dir_all(&folder).unwrap();
    let text = folder.to_string_lossy().into_owned();
    type_into(cx, &harness, "export-folder".into(), &text);
    // Wait for the check after typing to see the folder, then delete it.
    sleep(900).await;
    cx.run_until_parked();
    std::fs::remove_dir(&folder).unwrap();
    focus_the_window_again(cx, &harness);
    let message = wait_label(cx, &harness, "toast-message").await;
    assert_eq!(
        message,
        tr_fmt(Language::English, Text::ToastFolderRecreatedBody, &[&text])
    );
    assert!(folder.is_dir());
}

#[cfg(unix)]
#[test]
fn default_folder_on_a_read_only_source_drive_falls_back_to_the_user_videos_folder() {
    use std::os::unix::fs::PermissionsExt;
    let drive = directory("drive");
    let videos = directory("videos");
    let source = drive.join("clip.mp4");
    // A writable source folder keeps the default next to the source.
    assert_eq!(
        default_output_dir_or_videos(&source, &|c| c.exists(), Some(&videos)),
        Some(drive.join("clip-export"))
    );
    std::fs::set_permissions(&drive, std::fs::Permissions::from_mode(0o555)).unwrap();
    let fallback = default_output_dir_or_videos(&source, &|c| c.exists(), Some(&videos));
    let without_videos = default_output_dir_or_videos(&source, &|c| c.exists(), None);
    std::fs::set_permissions(&drive, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(fallback, Some(videos.join("clip-export")));
    // With no videos folder to fall back to, the next-to-source default stays.
    assert_eq!(without_videos, Some(drive.join("clip-export")));
}

#[gpui_kit::test]
async fn stacked_export_fields_keep_folder_visible_and_show_tooltips(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 960., 600.);
    add_source(cx, &harness, "clip.mp4").await;

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.within("details-tabs").click(1usize, cx);
        window.render_frame(cx);
        let panel = window.find("export-panel").bounds();
        let folder = window.find("export-folder").bounds();
        let pick = window.find("export-folder-pick").bounds();
        let stem = window.find("export-stem").bounds();
        assert!(
            stem.top() >= folder.bottom(),
            "export-stem ({stem:?}) must start below export-folder ({folder:?})"
        );
        let min_width = panel.size.width - pick.size.width - px(8.);
        assert!(
            folder.size.width >= min_width && folder.size.width <= panel.size.width,
            "export-folder width {:?} expected in [{min_width:?}, {:?}]",
            folder.size.width,
            panel.size.width
        );
        assert!(
            stem.size.width >= min_width && stem.size.width <= panel.size.width,
            "export-stem width {:?} expected in [{min_width:?}, {:?}]",
            stem.size.width,
            panel.size.width
        );
        assert_eq!(window.find("export-stem-extension").label(), Some(".mp4"));
        assert_eq!(
            window.find("export-stem").description(),
            None,
            "short file name should not have a truncation tooltip"
        );
    })
    .unwrap();

    let long_folder = harness
        .dir
        .join("thư-mục-lưu-trữ-video-tiếng-việt-rất-dài-một-hai-ba-bốn-năm-sáu-bảy-tám-chín-mười")
        .join("thư-mục-con-tiếp-theo-cũng-rất-dài-để-vượt-quá-hai-trăm-ký-tự-trong-đường-dẫn-này")
        .join("thư-mục-đích");
    let long_folder_text = long_folder.to_string_lossy().into_owned();
    assert!(
        long_folder_text.chars().count() >= 200,
        "expected >= 200 chars, got {}",
        long_folder_text.chars().count()
    );
    type_into(cx, &harness, "export-folder".into(), &long_folder_text);
    // Move focus to the file-name input so the folder field switches to its unfocused label.
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let content = window.find("inspector-content").bounds();
        let stem = window.find("export-stem").bounds();
        if stem.bottom() > content.bottom() {
            window.scroll(
                "workspace-inspector",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                cx,
            );
            window.render_frame(cx);
        }
    })
    .unwrap();
    click(cx, &harness, "export-stem");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let folder = window.find("export-folder");
        assert_eq!(folder.role(), Some(gpui_kit::Role::TextInput));
        assert_eq!(
            folder.label(),
            Some(tr(Language::English, Text::ExportOutputFolder))
        );
        let folder_id = ElementId::from("export-folder");
        let snapshot = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .find(|text| text.visible() && text.path().contains(&folder_id))
            .expect("expected laid-out TextSnapshot inside export-folder");
        assert!(
            snapshot.text().contains("thư-mục-đích") && snapshot.text().contains('…'),
            "laid-out folder text should keep last component and ellipsis, got {:?}",
            snapshot.text()
        );
        assert_eq!(folder.description(), Some(long_folder_text.as_str()));
        assert_eq!(folder.value(), Some(long_folder_text.as_str()));
    })
    .unwrap();

    let long_stem =
        "tên-tệp-xuất-video-tiếng-việt-rất-dài-vượt-quá-chiều-rộng-ô-nhập-tại-kích-thước-nhỏ";
    type_into(cx, &harness, "export-stem".into(), long_stem);
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let expected_full = format!("{long_stem}.mp4");
        assert_eq!(
            window.find("export-stem").description(),
            Some(expected_full.as_str())
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn narrow_inspector_keeps_the_final_folder_whole_in_laid_out_text(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 960., 600.);
    add_source(cx, &harness, "clip.mp4").await;

    // Narrow the inspector down to its minimum width (14 rem) by dragging its left edge rightward.
    let before_width = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            let inspector = window.find("workspace-inspector").bounds();
            let edge = point(inspector.origin.x, inspector.center().y);
            window.drag(edge, edge + point(px(120.), px(0.)), cx);
            window.render_frame(cx);
            inspector.size.width
        })
        .unwrap();
    cx.run_until_parked();
    let after_width = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("workspace-inspector").bounds().size.width
        })
        .unwrap();
    assert!(
        after_width < before_width,
        "expected inspector to narrow from {before_width:?}, got {after_width:?}"
    );

    let long_folder = harness
        .dir
        .join("thư-mục-lưu-trữ-video-tiếng-việt-rất-dài-một-hai-ba-bốn-năm-sáu-bảy-tám-chín-mười")
        .join("thư-mục-con-tiếp-theo-cũng-rất-dài-để-vượt-quá-hai-trăm-ký-tự-trong-đường-dẫn-này")
        .join("thư-mục-đích");
    let long_folder_text = long_folder.to_string_lossy().into_owned();
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.within("details-tabs").click(1usize, cx);
        window.render_frame(cx);
        if !window.find("export-stem").visible() {
            window.scroll(
                "inspector-content",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
                cx,
            );
            window.render_frame(cx);
        }
    })
    .unwrap();
    type_into(cx, &harness, "export-folder".into(), &long_folder_text);
    click(cx, &harness, "export-stem");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let folder = window.find("export-folder");
        let folder_id = ElementId::from("export-folder");
        let snapshot = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .find(|text| text.visible() && text.path().contains(&folder_id))
            .expect("expected laid-out TextSnapshot inside export-folder");
        let displayed = snapshot.text();
        assert!(
            displayed.contains("thư-mục-đích") && displayed.contains('…'),
            "laid-out folder text must keep final folder whole with ellipsis, got {displayed:?}"
        );
        let rem = window.rem_size();
        let font_size = rem * 0.875;
        let run = TextRun {
            len: displayed.len(),
            font: window.text_style().font(),
            color: gpui_kit::hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped_width = window
            .text_system()
            .shape_line(SharedString::from(displayed.to_owned()), font_size, &[run], None)
            .width;
        assert!(
            shaped_width <= snapshot.bounds().size.width,
            "laid-out folder text {displayed:?} ({shaped_width:?}) must fit its bounds ({:?}) without a second truncation",
            snapshot.bounds().size.width
        );
        assert_eq!(folder.role(), Some(gpui_kit::Role::TextInput));
        assert_eq!(
            folder.label(),
            Some(tr(Language::English, Text::ExportOutputFolder))
        );
        assert_eq!(folder.value(), Some(long_folder_text.as_str()));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn short_folder_keeps_normal_input_and_caret_click_when_unfocused(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 1280., 720.);
    add_source(cx, &harness, "clip.mp4").await;
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "inspector-content",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    type_into(cx, &harness, "export-folder".into(), "/tmp/out");
    click(cx, &harness, "export-stem");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let folder = window.find("export-folder");
        assert_eq!(folder.role(), Some(gpui_kit::Role::TextInput));
        assert_eq!(
            folder.label(),
            Some(tr(Language::English, Text::ExportOutputFolder))
        );
        assert_eq!(folder.value(), Some("/tmp/out"));
        let bounds = folder.bounds();
        window.click_at("export-folder", point(px(14.), bounds.size.height / 2.), cx);
        window.input("X", cx);
        window.render_frame(cx);
        let updated = window.find("export-folder").value().unwrap().to_owned();
        assert_ne!(
            updated, "/tmp/outX",
            "first click on short unfocused folder must place caret where clicked, got {updated:?}"
        );
        assert!(updated.contains('X'), "expected typed X in {updated:?}");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn long_unfocused_folder_keeps_input_semantics_and_right_click_focuses(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 1280., 720.);
    add_source(cx, &harness, "clip.mp4").await;
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "inspector-content",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    let long_folder = harness
        .dir
        .join("thư-mục-lưu-trữ-video-tiếng-việt-rất-dài-một-hai-ba-bốn-năm-sáu-bảy-tám-chín-mười")
        .join("thư-mục-con-tiếp-theo-cũng-rất-dài-để-vượt-quá-hai-trăm-ký-tự-trong-đường-dẫn-này")
        .join("thư-mục-đích");
    let long_folder_text = long_folder.to_string_lossy().into_owned();
    type_into(cx, &harness, "export-folder".into(), &long_folder_text);
    click(cx, &harness, "export-stem");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let folder = window.find("export-folder");
        assert_eq!(folder.role(), Some(gpui_kit::Role::TextInput));
        assert_eq!(
            folder.label(),
            Some(tr(Language::English, Text::ExportOutputFolder))
        );
        assert_eq!(folder.value(), Some(long_folder_text.as_str()));
        assert_eq!(folder.description(), Some(long_folder_text.as_str()));
        window.right_click("export-folder", cx);
        window.render_frame(cx);
        assert_eq!(window.find("export-folder").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn abbreviated_folder_routes_fallback_menu_select_all_copy_and_paste(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::input::{Copy, Paste, SelectAll};
    use gpui_kit::ClipboardItem;

    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 1280., 720.);
    add_source(cx, &harness, "clip.mp4").await;
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "inspector-content",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();

    let long_folder = harness
        .dir
        .join("thư-mục-lưu-trữ-video-tiếng-việt-rất-dài-một-hai-ba-bốn-năm-sáu-bảy-tám-chín-mười")
        .join("thư-mục-con-tiếp-theo-cũng-rất-dài-để-vượt-quá-hai-trăm-ký-tự-trong-đường-dẫn-này")
        .join("thư-mục-đích");
    let long_folder_text = long_folder.to_string_lossy().into_owned();
    type_into(cx, &harness, "export-folder".into(), &long_folder_text);
    click(cx, &harness, "export-stem");

    // Simulate GPUI's fallback menu on Linux taking focus while the abbreviated display is mounted,
    // then restoring focus and dispatching SelectAll / Copy / Paste against that rendered frame.
    let (folder_focus, menu_focus) = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("export-folder", cx);
            let folder_focus = window.focused(cx).expect("right-click focuses folder");
            let menu_focus = cx.focus_handle();
            window.focus(&menu_focus, cx);
            window.render_frame(cx);
            (folder_focus, menu_focus)
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        folder_focus.focus(window, cx);
        window.dispatch_action(Box::new(SelectAll), cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        window.focus(&menu_focus, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        folder_focus.focus(window, cx);
        window.dispatch_action(Box::new(Copy), cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(
            copied, long_folder_text,
            "Select All + Copy via fallback menu must copy the full path"
        );

        cx.write_to_clipboard(ClipboardItem::new_string("/tmp/pasted-folder".into()));
        window.focus(&menu_focus, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        folder_focus.focus(window, cx);
        window.dispatch_action(Box::new(Paste), cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("export-folder").value(),
            Some("/tmp/pasted-folder")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn widening_inspector_restores_input_and_caret_click_for_previously_abbreviated_folder(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let harness = open_at_size(cx, Language::English, no_run(), 1280., 720.);
    add_source(cx, &harness, "clip.mp4").await;

    // Narrow the inspector to its minimum width (14 rem) first.
    let (_narrow_width, wide_target) = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            let inspector = window.find("workspace-inspector").bounds();
            let edge = point(inspector.origin.x, inspector.center().y);
            window.drag(edge, edge + point(px(140.), px(0.)), cx);
            window.render_frame(cx);
            let narrow = window.find("workspace-inspector").bounds();
            (narrow.size.width, narrow.origin.x)
        })
        .unwrap();
    cx.run_until_parked();
    let narrow_width = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("workspace-inspector").bounds().size.width
        })
        .unwrap();
    assert!(narrow_width < px(260.), "got {narrow_width:?}");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "inspector-content",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();

    // Pick a path that overflows at 14 rem (~224 px) but fits comfortably once widened to 28 rem (~448 px).
    let medium_folder = "/tmp/projects/clips/rendered-exports";
    type_into(cx, &harness, "export-folder".into(), medium_folder);
    click(cx, &harness, "export-stem");

    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let folder_id = ElementId::from("export-folder");
        let snapshot = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .find(|text| text.visible() && text.path().contains(&folder_id))
            .expect("expected laid-out TextSnapshot inside export-folder");
        assert!(
            snapshot.text().contains('…'),
            "expected abbreviated path at narrow width, got {:?}",
            snapshot.text()
        );
    })
    .unwrap();

    // Widen the inspector back toward 28 rem so the full path now fits.
    cx.update_window(harness.handle, |_, window, cx| {
        let inspector = window.find("workspace-inspector").bounds();
        let edge = point(wide_target.min(inspector.origin.x), inspector.center().y);
        window.drag(edge, edge - point(px(220.), px(0.)), cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let widened_width = cx
        .update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            window.find("workspace-inspector").bounds().size.width
        })
        .unwrap();
    assert!(
        widened_width > narrow_width + px(140.),
        "expected inspector to widen from {narrow_width:?}, got {widened_width:?}"
    );

    cx.update_window(harness.handle, |_, window, cx| {
        let bounds = window.find("export-folder").bounds();
        window.click_at("export-folder", point(px(14.), bounds.size.height / 2.), cx);
        window.input("X", cx);
        window.render_frame(cx);
        let updated = window.find("export-folder").value().unwrap().to_owned();
        assert_ne!(
            updated,
            format!("{medium_folder}X"),
            "after widening, clicking near start must insert at click instead of appending, got {updated:?}"
        );
        assert!(updated.contains('X'), "expected typed X in {updated:?}");
    })
    .unwrap();
}

// ---- Task 19: delete with confirmation and undo ----

fn press_key(cx: &mut TestAppContext, harness: &Harness, key: &'static str) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    })
    .unwrap();
    cx.run_until_parked();
    render(cx, harness);
}

fn modal_title(cx: &mut TestAppContext, harness: &Harness) -> Option<String> {
    label_of(cx, harness, "modal-title".to_owned())
}

fn segment_count(cx: &mut TestAppContext, harness: &Harness, path: &std::path::Path) -> usize {
    cx.update(|cx| {
        harness
            .state
            .read(cx)
            .draft(path)
            .map_or(0, |draft| draft.times.list().segments().len())
    })
}

fn only_source(cx: &mut TestAppContext, harness: &Harness) -> PathBuf {
    cx.update(|cx| harness.state.read(cx).selected().unwrap().path().to_owned())
}

#[gpui_kit::test]
async fn task19_backspace_deletes_the_selected_segment_after_confirmation(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    click(cx, &harness, "timeline-segment-2");
    press_key(cx, &harness, "backspace");
    assert_eq!(
        modal_title(cx, &harness).as_deref(),
        Some("Delete \"Segment 2\"?")
    );
    assert_eq!(
        label_of(cx, &harness, "delete-range".to_owned()).as_deref(),
        Some("00:00:04 \u{2013} 00:00:06")
    );
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("delete-cancel").focused(), Some(true));
    })
    .unwrap();
    assert!(
        try_find(cx, &harness, "segment-2"),
        "nothing is deleted before the answer"
    );
    click(cx, &harness, "delete-confirm");
    assert!(!try_find(cx, &harness, "segment-2"));
    assert!(try_find(cx, &harness, "segment-1"));
    assert!(!try_find(cx, &harness, "modal-title"));
}

#[gpui_kit::test]
async fn task19_escape_keeps_the_segment(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    click(cx, &harness, "timeline-segment-2");
    press_key(cx, &harness, "delete");
    assert!(try_find(cx, &harness, "modal-title"));
    press_key(cx, &harness, "escape");
    assert!(!try_find(cx, &harness, "modal-title"));
    assert!(try_find(cx, &harness, "segment-2"));
}

#[gpui_kit::test]
async fn task19_without_a_selection_the_segment_under_the_playhead_is_targeted(
    cx: &mut TestAppContext,
) {
    // The playhead starts at 0, inside segment 1.
    let harness = timeline_fixture(cx, &[(0, 2_000), (4_000, 6_000)]).await;
    press_key(cx, &harness, "backspace");
    assert_eq!(
        modal_title(cx, &harness).as_deref(),
        Some("Delete \"Segment 1\"?")
    );
}

#[gpui_kit::test]
async fn task19_with_no_target_a_hint_shows_and_nothing_opens(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(4_000, 6_000)]).await;
    press_key(cx, &harness, "backspace");
    assert!(!try_find(cx, &harness, "modal-title"));
    assert!(try_find(cx, &harness, "toast-1"), "a hint toast is shown");
    assert!(try_find(cx, &harness, "segment-1"));
}

/// Adds one segment at 0 to a source whose preview has not loaded; optionally selects it.
async fn unready_with_segment_at_zero(cx: &mut TestAppContext, select: bool) -> Harness {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    let path = add_source(cx, &harness, "clip.mp4").await;
    select_source_now(cx, &harness, &path);
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                let id = draft
                    .times
                    .create_drag(
                        TimeMs(0),
                        TimeMs(2_000),
                        TimeMs(8_000),
                        vaio_core::domain::time::TimeUnit::Milliseconds,
                    )
                    .unwrap();
                draft.selected = select.then_some(id);
            })
        })
    });
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("preview-play").disabled(), Some(true));
    })
    .unwrap();
    harness
}

#[gpui_kit::test]
async fn task19_without_a_selection_a_loading_preview_has_no_playhead_target(
    cx: &mut TestAppContext,
) {
    let harness = unready_with_segment_at_zero(cx, false).await;
    press_key(cx, &harness, "backspace");
    assert!(!try_find(cx, &harness, "modal-title"));
    assert!(try_find(cx, &harness, "toast-1"), "the hint is shown");
    assert!(try_find(cx, &harness, "segment-1"));
}

#[gpui_kit::test]
async fn task19_an_explicit_selection_still_deletes_while_the_preview_loads(
    cx: &mut TestAppContext,
) {
    let harness = unready_with_segment_at_zero(cx, true).await;
    press_key(cx, &harness, "backspace");
    assert_eq!(
        modal_title(cx, &harness).as_deref(),
        Some("Delete \"Segment 1\"?")
    );
}

#[gpui_kit::test]
async fn task19_backspace_in_a_time_input_edits_the_text_and_opens_nothing(
    cx: &mut TestAppContext,
) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000)]).await;
    click(cx, &harness, "timeline-segment-1");
    click(cx, &harness, "segment-1-start");
    let before = field_value(cx, &harness, "segment-1-start");
    press_key(cx, &harness, "backspace");
    assert!(!try_find(cx, &harness, "modal-title"));
    assert!(try_find(cx, &harness, "segment-1"));
    assert_ne!(field_value(cx, &harness, "segment-1-start"), before);
}

#[gpui_kit::test]
async fn task19_the_row_remove_button_opens_the_same_dialog(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    click(cx, &harness, "segment-1-remove");
    assert_eq!(
        modal_title(cx, &harness).as_deref(),
        Some("Delete \"Segment 1\"?")
    );
    assert!(try_find(cx, &harness, "segment-1"));
    click(cx, &harness, "delete-confirm");
    assert!(!try_find(cx, &harness, "segment-1"));
}

#[gpui_kit::test]
async fn task19_with_another_dialog_open_delete_does_nothing(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000)]).await;
    click(cx, &harness, "timeline-segment-1");
    click(cx, &harness, "workspace-settings");
    press_key(cx, &harness, "backspace");
    assert_eq!(modal_title(cx, &harness).as_deref(), Some("Settings"));
    click(cx, &harness, "settings-close");
    assert!(
        !try_find(cx, &harness, "modal-title"),
        "no delete dialog was queued"
    );
    assert!(try_find(cx, &harness, "segment-1"));
}

#[gpui_kit::test]
async fn task19_undo_restores_the_deleted_segment(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    click(cx, &harness, "timeline-segment-2");
    press_key(cx, &harness, "backspace");
    click(cx, &harness, "delete-confirm");
    assert!(!try_find(cx, &harness, "segment-2"));
    click(cx, &harness, "toast-1-action");
    assert!(try_find(cx, &harness, "segment-2"));
    assert_eq!(
        label_of(cx, &harness, "timeline-segment-2".to_owned()).as_deref(),
        Some("Segment 2")
    );
}

#[gpui_kit::test]
async fn task19_undo_over_a_taken_range_shows_a_message(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    let path = only_source(cx, &harness);
    click(cx, &harness, "timeline-segment-2");
    press_key(cx, &harness, "backspace");
    click(cx, &harness, "delete-confirm");
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                draft
                    .times
                    .create_drag(
                        TimeMs(4_500),
                        TimeMs(5_500),
                        TimeMs(8_000),
                        vaio_core::domain::time::TimeUnit::Milliseconds,
                    )
                    .unwrap();
            })
        })
    });
    render(cx, &harness);
    click(cx, &harness, "toast-1-action");
    assert_eq!(
        segment_count(cx, &harness, &path),
        2,
        "the taken range is not overwritten"
    );
    assert!(
        try_find(cx, &harness, "toast-2"),
        "the refusal is explained"
    );
}

#[gpui_kit::test]
async fn task19_confirming_acts_only_on_the_source_it_was_opened_for(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    let first = only_source(cx, &harness);
    click(cx, &harness, "timeline-segment-2");
    press_key(cx, &harness, "backspace");
    let second = add_source(cx, &harness, "other.mp4").await;
    cx.update(|cx| {
        harness.state.update(cx, |state, cx| {
            state.edit_draft(&second, cx, |draft| {
                draft
                    .times
                    .create_drag(
                        TimeMs(4_000),
                        TimeMs(6_000),
                        TimeMs(8_000),
                        vaio_core::domain::time::TimeUnit::Milliseconds,
                    )
                    .unwrap();
            })
        })
    });
    assert_eq!(only_source(cx, &harness), second);
    click(cx, &harness, "delete-confirm");
    assert_eq!(segment_count(cx, &harness, &first), 1);
    assert_eq!(
        segment_count(cx, &harness, &second),
        1,
        "the other source is untouched"
    );
    // Undo is unavailable while another source is selected.
    click(cx, &harness, "toast-1-action");
    assert_eq!(segment_count(cx, &harness, &first), 1);
    assert_eq!(segment_count(cx, &harness, &second), 1);
}

#[gpui_kit::test]
async fn review_delete_works_right_after_dragging_a_segment_handle(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000)]).await;
    click(cx, &harness, "timeline-segment-1");
    drag_on_track(cx, &harness, Some("timeline-segment-1-end"), 0., 0.6);
    assert_eq!(field_value(cx, &harness, "segment-1-end"), "00:00:05");
    press_key(cx, &harness, "delete");
    assert_eq!(
        modal_title(cx, &harness).as_deref(),
        Some("Delete \"Segment 1\"?")
    );
}

#[gpui_kit::test]
async fn review_undo_restores_the_pending_invalid_text(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(2_000, 4_000)]).await;
    type_into(cx, &harness, "segment-1-start".into(), "5");
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_some());
    click(cx, &harness, "segment-1-remove");
    click(cx, &harness, "delete-confirm");
    assert!(!try_find(cx, &harness, "segment-1"));
    click(cx, &harness, "toast-1-action");
    assert_eq!(field_value(cx, &harness, "segment-1-start"), "5");
    assert!(label_of(cx, &harness, "segment-1-error".into()).is_some());
    assert!(button_disabled(cx, &harness, "export-button"));
}

#[gpui_kit::test]
async fn review_repeated_no_target_presses_leave_one_toast(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(4_000, 6_000)]).await;
    for _ in 0..5 {
        press_key(cx, &harness, "backspace");
    }
    let shown = (1..=10)
        .filter(|n| try_find(cx, &harness, &format!("toast-{n}")))
        .count();
    assert_eq!(shown, 1);
}

/// Presses on the track (or a handle) and releases `dx` pixels to the right.
fn nudge_on_track(
    cx: &mut TestAppContext,
    harness: &Harness,
    handle: Option<&str>,
    ratio: f32,
    dx: f32,
) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let start = handle.map_or_else(
            || point(track.left() + track.size.width * ratio, track.center().y),
            |id| window.find(id.to_owned()).bounds().center(),
        );
        window.drag(start, start + point(px(dx), px(0.)), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn task25_one_pixel_jitter_on_a_segment_selects_it_without_a_hint(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[(1_000, 3_000), (4_000, 6_000)]).await;
    nudge_on_track(cx, &harness, None, 0.625, 1.0);
    assert!(!try_find(cx, &harness, "timeline-hint"));
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("timeline-segment-2").selected(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn task25_one_pixel_jitter_on_the_empty_track_creates_nothing(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[]).await;
    nudge_on_track(cx, &harness, None, 0.3, 1.0);
    assert!(!try_find(cx, &harness, "timeline-segment-1"));
}

#[gpui_kit::test]
async fn task25_four_pixel_move_still_creates_and_resizes(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[]).await;
    nudge_on_track(cx, &harness, None, 0.1, 40.0);
    assert!(try_find(cx, &harness, "timeline-segment-1"));
    let before = field_value(cx, &harness, "segment-1-end");
    nudge_on_track(cx, &harness, Some("timeline-segment-1-end"), 0., 40.0);
    assert_ne!(field_value(cx, &harness, "segment-1-end"), before);
}

#[gpui_kit::test]
async fn task25_one_pixel_jitter_on_the_playhead_does_not_scrub(cx: &mut TestAppContext) {
    let harness = timeline_fixture(cx, &[]).await;
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let track = window.find("timeline-track").bounds();
        let head = point(track.left() + px(2.), track.top() + px(5.));
        window.drag(head, head + point(px(1.), px(0.)), cx);
    })
    .unwrap();
    assert_eq!(field_value(cx, &harness, "timeline-playhead"), "00:00:00");
}

#[gpui_kit::test]
async fn export_panel_has_no_cut_mode(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let harness = open(cx, Language::English, no_run());
    add_source(cx, &harness, "clip.mp4").await;
    render(cx, &harness);
    assert!(try_find(cx, &harness, "export-mode-separate"));
    for id in [
        "export-cut-fast",
        "export-cut-precise",
        "export-cut-hint",
        "segment-preview-hint",
    ] {
        assert!(!try_find(cx, &harness, id), "{id} must be gone");
    }
}

#[test]
fn retry_button_says_export_again() {
    use vaio_core::i18n::{tr, Text};

    assert_eq!(
        tr(Language::English, Text::ExportFailureRetryPrecise),
        "Export again"
    );
    assert_eq!(
        tr(Language::Vietnamese, Text::ExportFailureRetryPrecise),
        "Xuất lại"
    );
}
