//! Process All: one job per configured source, planned before anything is persisted.
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    point, px, size, AppContext, Bounds, Entity, ScrollDelta, TestAppContext, WindowBounds,
    WindowOptions,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc};
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, OutputFormat},
        job::{JobId, JobKind, JobState},
        media::MediaInfo,
        time::{TimeMs, TimeUnit},
    },
    draft::{list::Edge, times::SourceTimes},
    i18n::{tr, tr_fmt, Language, Text},
    ports::{events::EventSender, export_runner::ExportRunner, JobStore},
    services::job_scheduler::{JobScheduler, Limits},
    settings::Settings,
    update::UpdateState,
};
use vaio_desktop::commands::export::{repeat_action, RepeatAction};
use vaio_desktop::{
    commands::{
        batch::{first_invalid, outcome_message, process_all, BatchInput, InvalidField},
        export::ExportCommandError,
    },
    state::{AppState, SourceDraft},
    ui::{settings::SettingsView, workspace::WorkspaceView},
};
use vaio_media::export_runner::{ExportJobPayload, FfmpegExportRunner};
use vaio_media::ffmpeg::FfmpegPaths;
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

struct Fixture {
    dir: PathBuf,
    store: Arc<dyn JobStore>,
    /// `None` once a window has taken it.
    scheduler: Option<JobScheduler>,
}
impl Fixture {
    fn scheduler(&self) -> &JobScheduler {
        self.scheduler.as_ref().unwrap()
    }
}

/// Nothing may run: both capacity pools are zero, so jobs stay Queued.
fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("vaio-batch-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let runner: Arc<dyn ExportRunner> = Arc::new(FfmpegExportRunner::new(store.clone(), tools()));
    let (tx, _rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        JobScheduler::new(
            store.clone(),
            runner,
            EventSender(tx),
            Limits {
                downloads: 0,
                encodes: 0,
            },
        )
    };
    Fixture {
        dir,
        store,
        scheduler: Some(scheduler),
    }
}

fn info() -> MediaInfo {
    MediaInfo {
        duration: TimeMs(10_000),
        container: "mov,mp4,m4a,3gp,3g2,mj2".into(),
        file_size: None,
        bit_rate: None,
        video: None,
        audio: vec![],
        subtitles: Vec::new(),
    }
}

fn input(fixture: &Fixture, name: &str, draft: Option<SourceDraft>) -> BatchInput {
    let path = fixture.dir.join(name);
    std::fs::write(&path, b"video").unwrap();
    BatchInput {
        path,
        info: info(),
        draft,
    }
}

fn rows(pairs: &[(&str, &str)]) -> SourceDraft {
    let mut times = SourceTimes::default();
    let duration = TimeMs(10_000);
    let mut cursor = TimeMs(0);
    for &(start, end) in pairs {
        let pos = TimeMs::parse(start)
            .ok()
            .filter(|&t| t < duration && times.list().at(t).is_none())
            .unwrap_or(cursor);
        if let Ok(id) = times.add_at(pos, duration, TimeUnit::Milliseconds) {
            times.type_edge(id, Edge::Start, start, TimeUnit::Seconds, duration);
            times.type_edge(id, Edge::End, end, TimeUnit::Seconds, duration);
            if let Some(seg) = times.list().segments().iter().find(|s| s.id() == id) {
                cursor = seg.end();
            }
        }
    }
    SourceDraft {
        times,
        ..SourceDraft::default()
    }
}

fn payload(fixture: &Fixture, index: usize) -> (JobKind, JobState, ExportJobPayload) {
    let stored = fixture.store.list().unwrap().remove(index);
    (
        stored.job.kind(),
        stored.job.state(),
        ExportJobPayload::from_json(&stored.payload).unwrap(),
    )
}

#[test]
fn process_all_creates_one_job_per_configured_source() {
    let f = fixture("one-per-source");
    let mut merged = rows(&[("1", "2"), ("4", "5")]);
    merged.mode = ExportMode::Merged;
    merged.cut = CutMode::Precise;
    merged.stem = "joined".into();
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "b.mp4", Some(merged)),
        input(&f, "c.mp4", Some(rows(&[("0", "11")]))),
        input(&f, "d.mp4", Some(rows(&[("1", "2"), ("nope", "3")]))),
    ];

    let outcome = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();

    // c.mp4 has a segment beyond duration and d.mp4 has an unparseable segment:
    // export_segments rejects both sources instead of silently dropping bad rows.
    assert_eq!(outcome.skipped, 2);
    assert_eq!(outcome.jobs.len(), 2);
    assert_eq!(f.store.list().unwrap().len(), 2);
    let (kind, state, first) = payload(&f, 0);
    assert_eq!((kind, state), (JobKind::Cut, JobState::Queued));
    assert_eq!(first.source, f.dir.join("a.mp4"));
    assert_eq!(first.segments, vec![(0, 3_000)]);
    assert_eq!(first.stem, "a");
    assert_eq!(first.out_dir, f.dir.join("a-export"));
    assert!(first.out_dir.is_dir());
    let (kind, _, second) = payload(&f, 1);
    assert_eq!(kind, JobKind::Merge);
    assert_eq!(second.source, f.dir.join("b.mp4"));
    assert_eq!(second.segments, vec![(1_000, 2_000), (4_000, 5_000)]);
    assert_eq!(second.cut, CutMode::Precise);
    assert_eq!(second.stem, "joined");
    assert_eq!(second.out_dir, f.dir.join("b-export"));
    assert!(!f.dir.join("c-export").exists());
    assert!(!f.dir.join("d-export").exists());
}

#[test]
fn sources_without_segments_are_skipped_with_a_message() {
    let f = fixture("skipped");
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "b.mp4", None),
        input(&f, "c.mp4", Some(rows(&[]))),
    ];

    let outcome = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();

    assert_eq!(outcome.jobs.len(), 1);
    assert_eq!(outcome.skipped, 2);
    assert_eq!(f.store.list().unwrap().len(), 1);
    let english = outcome_message(Language::English, &outcome);
    assert!(english.contains(&tr_fmt(Language::English, Text::ProcessAllSkipped, &["2"])));
    assert!(english.contains(&tr_fmt(Language::English, Text::ProcessAllQueued, &["1"])));
    let vietnamese = outcome_message(Language::Vietnamese, &outcome);
    assert!(vietnamese.contains(&tr_fmt(
        Language::Vietnamese,
        Text::ProcessAllSkipped,
        &["2"]
    )));
    assert_ne!(english, vietnamese);

    let nothing = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs[1..]).unwrap();
    assert!(nothing.jobs.is_empty());
    assert_eq!(nothing.skipped, 2);
    assert_eq!(f.store.list().unwrap().len(), 1);
}

#[test]
fn a_source_that_fails_planning_submits_nothing_and_is_named() {
    let f = fixture("fails");
    let mut bad = rows(&[("0", "3")]);
    bad.stem = "a/b".into();
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "b.mp4", Some(bad)),
    ];

    let error = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap_err();

    assert_eq!(error.source, Some(f.dir.join("b.mp4")));
    assert!(matches!(error.error, ExportCommandError::Plan(_)));
    assert!(f.store.list().unwrap().is_empty());
    assert!(!f.dir.join("a-export").exists());
}

#[test]
fn sources_sharing_a_default_folder_get_different_folders() {
    let f = fixture("same-default");
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "a.mov", Some(rows(&[("0", "3")]))),
    ];

    process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();

    let (_, _, first) = payload(&f, 0);
    let (_, _, second) = payload(&f, 1);
    assert_eq!(first.out_dir, f.dir.join("a-export"));
    assert_eq!(second.out_dir, f.dir.join("a-export (2)"));
}

#[test]
fn batch_skips_a_missing_source_and_reports_it() {
    let f = fixture("missing-source");
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        BatchInput {
            path: f.dir.join("missing.mp4"),
            info: info(),
            draft: Some(rows(&[("0", "3")])),
        },
    ];

    let outcome = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();

    assert_eq!(outcome.jobs.len(), 1);
    // A video that is gone is not "without segments": it is named on its own.
    assert_eq!(outcome.skipped, 0);
    assert_eq!(outcome.unavailable, [f.dir.join("missing.mp4")]);
    assert_eq!(f.store.list().unwrap().len(), 1);
    let message = outcome_message(Language::English, &outcome);
    assert!(message.contains(&tr_fmt(Language::English, Text::ProcessAllQueued, &["1"])));
    assert!(
        message.contains("missing.mp4"),
        "the missing video is not named: {message}"
    );
    assert!(!message.contains("without segments"), "{message}");
}

#[cfg(unix)]
#[test]
fn a_source_with_an_unwritable_folder_queues_nothing_for_the_whole_batch() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture("unwritable");
    let locked = f.dir.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut draft = rows(&[("0", "3")]);
    draft.folder = locked.to_string_lossy().into_owned();
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "b.mp4", Some(draft)),
    ];

    let error = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(error.source, Some(f.dir.join("b.mp4")));
    assert!(matches!(
        error.error,
        ExportCommandError::OutputNotWritable(_)
    ));
    assert!(f.store.list().unwrap().is_empty());
}

#[test]
fn one_invalid_field_among_valid_rows_is_found_and_not_taken_for_a_missing_segment() {
    let f = fixture("first-invalid");
    let bad = rows(&[("1", "2"), ("4", "nope")]);
    let segment = bad.times.list().segments()[1].id();
    let inputs = [
        input(&f, "a.mp4", Some(rows(&[("0", "3")]))),
        input(&f, "b.mp4", None),
        input(&f, "c.mp4", Some(bad)),
        input(&f, "d.mp4", Some(rows(&[("nope", "3")]))),
    ];

    assert_eq!(
        first_invalid(&inputs),
        Some(InvalidField {
            source: f.dir.join("c.mp4"),
            segment,
            edge: Edge::End,
        })
    );
    // Sources with nothing configured are not errors: they are skipped as before.
    assert_eq!(first_invalid(&inputs[..2]), None);
    assert_eq!(first_invalid(&[input(&f, "e.mp4", Some(rows(&[])))]), None);
}

struct Window {
    handle: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    view: Entity<WorkspaceView>,
    fixture: Fixture,
}

/// The real workspace over a scheduler that runs nothing.
fn open(cx: &mut TestAppContext, name: &str) -> Window {
    open_at_size(cx, name, 1400., 1600.)
}

fn open_at_size(cx: &mut TestAppContext, name: &str, width: f32, height: f32) -> Window {
    open_with_language(cx, name, Language::English, width, height)
}

fn open_with_language(
    cx: &mut TestAppContext,
    name: &str,
    language: Language,
    width: f32,
    height: f32,
) -> Window {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let mut fixture = fixture(name);
    let dir = fixture.dir.clone();
    // The window takes the scheduler; the tests only read the store afterwards.
    let scheduler = Arc::new(fixture.scheduler.take().unwrap());
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(language),
            ..Default::default()
        })
        .unwrap();
    let (_tx, rx) = mpsc::unbounded_channel();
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
    Window {
        handle,
        state,
        view,
        fixture,
    }
}

/// Creates an 8 s video and adds it as the selected source.
async fn add_source(cx: &mut TestAppContext, ui: &Window, name: &str) -> PathBuf {
    let path = ui.fixture.dir.join(name);
    let output = path.clone();
    runtime()
        .spawn_blocking(move || {
            let status = std::process::Command::new(tools().ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .args(["testsrc2=size=320x240:rate=25", "-t", "8"])
                .args(["-c:v", "libx264", "-preset", "ultrafast"])
                .args(["-pix_fmt", "yuv420p"])
                .arg(&output)
                .status()
                .unwrap();
            assert!(status.success());
        })
        .await
        .unwrap();
    let source = path.clone();
    let task = cx
        .update_window(ui.handle, |_, window, cx| {
            ui.view
                .update(cx, |view, cx| view.add_source_path(source, window, cx))
        })
        .unwrap();
    let analysis = {
        let _guard = runtime().enter();
        tokio::time::timeout(Duration::from_secs(30), task)
    };
    analysis.await.expect("analysis timed out").unwrap();
    cx.run_until_parked();
    path
}

fn click(cx: &mut TestAppContext, ui: &Window, id: String) {
    cx.update_window(ui.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_into(cx: &mut TestAppContext, ui: &Window, id: &str, text: &str) {
    click(cx, ui, id.to_owned());
    cx.update_window(ui.handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("secondary-a", cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// The snapshot of an element, when it is shown.
fn find(cx: &mut TestAppContext, ui: &Window, id: &str) -> Option<gpui_kit::test::ElementSnapshot> {
    cx.update_window(ui.handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id.to_owned())
    })
    .unwrap()
}

fn label(cx: &mut TestAppContext, ui: &Window, id: &str) -> Option<String> {
    find(cx, ui, id).map(|element| element.label().unwrap_or_default().to_owned())
}

fn selected(cx: &mut TestAppContext, ui: &Window) -> PathBuf {
    cx.update(|cx| ui.state.read(cx).selected().unwrap().path().to_owned())
}

fn select(cx: &mut TestAppContext, ui: &Window, path: &Path) {
    click(cx, ui, format!("source:{}", path.display()));
}

#[gpui_kit::test]
async fn process_all_stops_on_the_invalid_field_of_another_source_and_shows_it(
    cx: &mut TestAppContext,
) {
    let ui = open(cx, "ui-invalid");
    let first = add_source(cx, &ui, "first.mp4").await;
    click(cx, &ui, "segment-add".into());
    let second = add_source(cx, &ui, "second.mp4").await;
    click(cx, &ui, "segment-add".into());
    type_into(cx, &ui, "segment-1-end", "nope");
    select(cx, &ui, &first);

    click(cx, &ui, "process-all-button".into());
    // A wrongly started batch would finish on a worker; give it time to show.
    runtime()
        .spawn(async { tokio::time::sleep(Duration::from_millis(500)).await })
        .await
        .unwrap();
    cx.run_until_parked();

    assert!(
        ui.fixture.store.list().unwrap().is_empty(),
        "a job was queued"
    );
    assert_eq!(selected(cx, &ui), second);
    let field = find(cx, &ui, "segment-1-end").unwrap();
    assert_eq!(
        field.focused(),
        Some(true),
        "the invalid field has no focus"
    );
    assert_eq!(field.value(), Some("nope"));
    // The row draws the danger border and this message under the same condition.
    assert!(label(cx, &ui, "segment-1-error").is_some());
    assert_eq!(
        label(cx, &ui, "toast-title"),
        Some(tr_fmt(
            Language::English,
            Text::ToastExportFailedTitle,
            &["second.mp4"]
        ))
    );
    let message = label(cx, &ui, "toast-message").unwrap();
    assert!(message.contains("Segment 1"), "{message}");
    assert!(
        message.contains(tr(Language::English, Text::SegmentEnd)),
        "{message}"
    );
    assert!(label(cx, &ui, "batch-status").is_none());
}

#[gpui_kit::test]
async fn process_all_is_clickable_when_the_only_segment_has_a_field_error(cx: &mut TestAppContext) {
    let ui = open(cx, "ui-only-invalid");
    add_source(cx, &ui, "other.mp4").await;
    click(cx, &ui, "segment-add".into());
    add_source(cx, &ui, "only.mp4").await;
    let button = |cx: &mut TestAppContext| find(cx, &ui, "process-all-button").unwrap().disabled();
    assert!(
        find(cx, &ui, "process-all-button").is_none(),
        "one video with cuts"
    );
    click(cx, &ui, "segment-add".into());
    type_into(cx, &ui, "segment-1-start", "nope");
    assert_ne!(button(cx), Some(true));

    click(cx, &ui, "process-all-button".into());

    assert!(ui.fixture.store.list().unwrap().is_empty());
    assert_eq!(
        find(cx, &ui, "segment-1-start").unwrap().focused(),
        Some(true)
    );
}

#[gpui_kit::test]
async fn a_refused_preview_time_on_an_unselected_row_keeps_its_message(cx: &mut TestAppContext) {
    let ui = open(cx, "ui-preview-refused");
    let source = add_source(cx, &ui, "clip.mp4").await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while find(cx, &ui, "preview-play").unwrap().disabled() == Some(true) {
        assert!(Instant::now() < deadline, "preview did not load");
        runtime()
            .spawn(async { tokio::time::sleep(Duration::from_millis(20)).await })
            .await
            .unwrap();
        cx.run_until_parked();
    }
    // Segment 1 becomes 4–7, so segment 2 fits before it and takes the selection.
    click(cx, &ui, "segment-add".into());
    type_into(cx, &ui, "segment-1-end", "7");
    type_into(cx, &ui, "segment-1-start", "4");
    click(cx, &ui, "segment-add".into());
    assert!(
        find(cx, &ui, "segment-2-start").is_some(),
        "two segments are needed"
    );
    // The playhead at 0 cannot be the end of segment 1.
    click(cx, &ui, "segment-1-end-preview".into());

    cx.update(|cx| {
        let draft = ui.state.read(cx).draft(&source).unwrap();
        assert_eq!(
            draft.selected.map(|id| id.0),
            Some(1),
            "the row is selected"
        );
    });
    assert_eq!(
        label(cx, &ui, "segment-1-preview-message").as_deref(),
        Some(tr(Language::English, Text::SegmentErrorReversed))
    );
}

/// Scrolls the inspector by `delta` logical pixels; negative goes towards the end.
fn scroll_inspector(cx: &mut TestAppContext, ui: &Window, delta: f32) {
    cx.update_window(ui.handle, |_, window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.), px(delta)));
        window.scroll("workspace-inspector", delta, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Whether the whole element is inside the scrolling part of the inspector.
fn shown_in_inspector(cx: &mut TestAppContext, ui: &Window, id: &str) -> bool {
    let top = find(cx, ui, "inspector-content").unwrap().bounds().top();
    let bottom = find(cx, ui, "workspace-inspector")
        .unwrap()
        .bounds()
        .bottom();
    find(cx, ui, id)
        .is_some_and(|element| element.bounds().top() >= top && element.bounds().bottom() <= bottom)
}

/// Gives `path` enough segments to make the inspector much taller than the window.
fn eight_segments(cx: &mut TestAppContext, ui: &Window, path: &Path) {
    let draft = rows(&[
        ("0", "1"),
        ("1", "2"),
        ("2", "3"),
        ("3", "4"),
        ("4", "5"),
        ("5", "6"),
        ("6", "7"),
        ("7", "8"),
    ]);
    assert_eq!(draft.times.list().segments().len(), 8);
    cx.update(|cx| {
        ui.state.update(cx, |state, cx| {
            state.edit_draft(path, cx, |current| *current = draft)
        })
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn process_all_scrolls_to_the_invalid_field_at_the_minimum_size(cx: &mut TestAppContext) {
    let ui = open_at_size(cx, "ui-scroll", 960., 600.);
    let first = add_source(cx, &ui, "first.mp4").await;
    eight_segments(cx, &ui, &first);
    let second = add_source(cx, &ui, "second.mp4").await;
    eight_segments(cx, &ui, &second);
    type_into(cx, &ui, "segment-1-end", "nope");
    select(cx, &ui, &first);
    // The button is below the segments: reaching it moves the inputs out of sight.
    scroll_inspector(cx, &ui, -10_000.);
    assert!(shown_in_inspector(cx, &ui, "process-all-button"));
    assert!(!shown_in_inspector(cx, &ui, "segment-1-end"));

    click(cx, &ui, "process-all-button".into());

    assert!(
        shown_in_inspector(cx, &ui, "segment-1-end"),
        "the invalid field is off screen"
    );
    // It scrolls once: the user can still move away from the field.
    scroll_inspector(cx, &ui, -10_000.);
    assert!(!shown_in_inspector(cx, &ui, "segment-1-end"));
}

#[test]
fn identical_export_is_not_queued_twice() {
    let stored = ExportJobPayload {
        source: PathBuf::from("/v/clip.mp4"),
        segments: vec![(0, 1_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: None,
        out_dir: PathBuf::from("/v/clip-export"),
        stem: "clip".into(),
        force_reencode: false,
    };
    let id = JobId(7);
    for (state, expected) in [
        (JobState::Queued, RepeatAction::Busy),
        (JobState::Running, RepeatAction::Busy),
        (JobState::Failed, RepeatAction::Retry(id)),
        (JobState::Succeeded, RepeatAction::AskAgain(id)),
        (JobState::Cancelled, RepeatAction::NewJob),
    ] {
        let jobs = [(id, state, stored.clone())];
        assert_eq!(repeat_action(&stored, &jobs), expected, "{state:?}");
        let mut numbered = stored.clone();
        numbered.out_dir = PathBuf::from("/v/clip-export (2)");
        assert_eq!(repeat_action(&numbered, &jobs), expected, "{state:?}");
    }
    let jobs = [(id, JobState::Queued, stored.clone())];
    let changes: [fn(&mut ExportJobPayload); 4] = [
        |p| p.segments = vec![(0, 2_000)],
        |p| p.stem = "other".into(),
        |p| p.out_dir = PathBuf::from("/elsewhere/clip-export"),
        |p| p.cut = CutMode::Precise,
    ];
    for change in changes {
        let mut new = stored.clone();
        change(&mut new);
        assert_eq!(repeat_action(&new, &jobs), RepeatAction::NewJob);
    }
    // The latest identical job wins.
    let jobs = [
        (JobId(9), JobState::Succeeded, stored.clone()),
        (JobId(3), JobState::Queued, stored.clone()),
    ];
    assert_eq!(
        repeat_action(&stored, &jobs),
        RepeatAction::AskAgain(JobId(9))
    );
}

#[test]
fn old_failed_job_is_still_identical() {
    use vaio_core::domain::export::OutputFormat;

    let id = JobId(11);
    let old_fast = ExportJobPayload {
        source: PathBuf::from("/v/clip.mp4"),
        segments: vec![(0, 1_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: None,
        out_dir: PathBuf::from("/v/clip-export"),
        stem: "clip".into(),
        force_reencode: false,
    };
    let mut new_source = old_fast.clone();
    new_source.format = Some(OutputFormat::Source);
    assert_eq!(
        repeat_action(&new_source, &[(id, JobState::Failed, old_fast.clone())]),
        RepeatAction::Retry(id)
    );
    let mut new_wav = old_fast.clone();
    new_wav.format = Some(OutputFormat::Wav);
    assert_eq!(
        repeat_action(&new_wav, &[(id, JobState::Failed, old_fast)]),
        RepeatAction::NewJob
    );

    let old_precise = ExportJobPayload {
        source: PathBuf::from("/v/clip.mp4"),
        segments: vec![(0, 1_000)],
        cut: CutMode::Precise,
        export: ExportMode::Separate,
        format: None,
        out_dir: PathBuf::from("/v/clip-export"),
        stem: "clip".into(),
        force_reencode: false,
    };
    let mut new_mp4 = old_precise.clone();
    new_mp4.format = Some(OutputFormat::Mp4);
    assert_eq!(
        repeat_action(&new_mp4, &[(id, JobState::Failed, old_precise)]),
        RepeatAction::Retry(id)
    );
}

#[test]
fn repeat_batch_with_default_folder() {
    let f = fixture("repeat");
    let draft = || Some(rows(&[("0", "1")]));
    let inputs = [input(&f, "a.mp4", draft()), input(&f, "b.mp4", draft())];
    let first = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs[..1]).unwrap();
    assert_eq!(first.jobs.len(), 1);
    // One source already queued: only the other is submitted.
    let second = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();
    assert_eq!(second.jobs.len(), 1);
    assert!(f.dir.join("a-export").is_dir());
    let third = process_all(f.scheduler(), Some(f.store.as_ref()), &inputs).unwrap();
    assert_eq!(third.jobs, Vec::<JobId>::new());
    assert_eq!(third.busy, 2);
    assert_eq!(f.store.list().unwrap().len(), 2);
    assert!(!f.dir.join("a-export (2)").exists());
    assert!(!f.dir.join("b-export (2)").exists());
}

#[gpui_kit::test]
async fn format_dropdown_is_wired(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt;

    let ui = open_with_language(cx, "format-dropdown", Language::Vietnamese, 1400., 1600.);
    let a = add_source(cx, &ui, "a.mp4").await;
    click(cx, &ui, "segment-add".into());

    let choose_next_format = |cx: &mut TestAppContext| {
        click(cx, &ui, "export-format".into());
        cx.update_window(ui.handle, |_, window, cx| {
            window.press("down", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
    };

    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("Theo nguồn".to_owned())
    );
    // Choosing MP4 sets cut Precise.
    choose_next_format(cx);
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("MP4".to_owned())
    );
    assert_eq!(
        find(cx, &ui, "export-cut-precise").unwrap().checked(),
        Some(true)
    );

    // Clicking Fast resets format to Source, and Chính xác sets format to MP4.
    click(cx, &ui, "export-cut-fast".into());
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("Theo nguồn".to_owned())
    );
    click(cx, &ui, "export-cut-precise".into());
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("MP4".to_owned())
    );

    // Choosing WAV disables both mode controls and shows "WAV chỉ xuất âm thanh".
    choose_next_format(cx);
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("WAV".to_owned())
    );
    assert_eq!(
        find(cx, &ui, "export-cut-fast").unwrap().disabled(),
        Some(true)
    );
    assert_eq!(
        find(cx, &ui, "export-cut-precise").unwrap().disabled(),
        Some(true)
    );
    cx.update_window(ui.handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("WAV chỉ xuất âm thanh").is_some());
    })
    .unwrap();

    // Add source B as MP4, switch A -> B -> A and verify A keeps WAV.
    let b = add_source(cx, &ui, "b.mp4").await;
    click(cx, &ui, "segment-add".into());
    click(cx, &ui, "export-cut-precise".into());
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("MP4".to_owned())
    );
    select(cx, &ui, &a);
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("WAV".to_owned())
    );
    assert_eq!(
        find(cx, &ui, "export-cut-fast").unwrap().disabled(),
        Some(true)
    );
    select(cx, &ui, &b);
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("MP4".to_owned())
    );
    select(cx, &ui, &a);
    assert_eq!(
        find(cx, &ui, "export-format")
            .unwrap()
            .value()
            .map(str::to_owned),
        Some("WAV".to_owned())
    );

    // Process All submits A=WAV and B=MP4.
    click(cx, &ui, "process-all-button".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while ui.fixture.store.list().unwrap().len() < 2 {
        assert!(std::time::Instant::now() < deadline);
        runtime()
            .spawn(async { tokio::time::sleep(Duration::from_millis(10)).await })
            .await
            .unwrap();
        cx.run_until_parked();
    }
    let payloads: Vec<_> = ui
        .fixture
        .store
        .list()
        .unwrap()
        .into_iter()
        .map(|stored| ExportJobPayload::from_json(&stored.payload).unwrap())
        .collect();
    let a_job = payloads.iter().find(|p| p.source == a).unwrap();
    let b_job = payloads.iter().find(|p| p.source == b).unwrap();
    assert_eq!(a_job.output_format(), OutputFormat::Wav);
    assert_eq!(b_job.output_format(), OutputFormat::Mp4);
}

#[test]
fn the_summary_says_how_many_videos_are_busy_or_already_exported() {
    let outcome = vaio_desktop::commands::batch::BatchOutcome {
        jobs: vec![],
        skipped: 0,
        unavailable: vec![],
        busy: 1,
        done: 2,
    };
    for language in [Language::English, Language::Vietnamese] {
        assert_eq!(
            outcome_message(language, &outcome),
            format!(
                "{} {}",
                tr_fmt(language, Text::ProcessAllBusy, &["1"]),
                tr_fmt(language, Text::ProcessAllDone, &["2"])
            )
        );
    }
}
