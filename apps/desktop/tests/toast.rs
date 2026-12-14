use gpui_kit::component::WindowExt;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{px, size, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc};
use vaio_core::{
    domain::job::{FailureKind, FailureStage, JobId, JobState},
    feedback::ToastId,
    i18n::{tr, tr_fmt, Language, Text},
    ports::{
        events::{EventSender, FailureReport, JobEvent},
        JobStore,
    },
    services::job_scheduler::{JobScheduler, Limits},
    settings::Settings,
    update::UpdateState,
};
use vaio_desktop::{
    state::AppState,
    ui::{
        modal::open_modal,
        settings::SettingsView,
        toast::{notify, notify_action, notify_titled, ToastCenter, ToastLevel},
        workspace::WorkspaceView,
    },
};
use vaio_media::{export_runner::FfmpegExportRunner, ffmpeg::FfmpegPaths};
use vaio_platform::{channel::Channel, settings_store::SettingsStore};
use vaio_storage::{Database, SqliteJobStore};

#[test]
fn app_owned_icons_resolve_to_vendored_phosphor() {
    use gpui_kit::AssetSource;
    use std::path::Path;
    use vaio_desktop::assets::AppAssets;

    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let prefix = "icons/phosphor/regular/";
    for (level, glyph) in [
        (ToastLevel::Info, "info"),
        (ToastLevel::Success, "check-circle"),
        (ToastLevel::Warning, "warning"),
        (ToastLevel::Error, "x-circle"),
    ] {
        assert_eq!(
            level.icon().path().to_string(),
            format!("{prefix}{glyph}.svg"),
            "{level:?} must resolve to its Phosphor icon"
        );
    }

    for glyph in [
        "info",
        "check-circle",
        "warning",
        "x-circle",
        "x",
        "dots-three",
    ] {
        let icon_path = format!("{prefix}{glyph}.svg");
        let vendored = std::fs::read(assets.join(&icon_path)).unwrap();
        assert_eq!(
            AppAssets.load(&icon_path).unwrap().as_deref(),
            Some(vendored.as_slice()),
            "{icon_path} must be served by the app asset source"
        );
    }
}

#[test]
fn app_owned_icons_exclude_lucide_in_toast_and_workspace() {
    use std::path::Path;

    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let mut directories = vec![ui.join("toast"), ui.join("workspace")];
    let mut lucide = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let file = entry.unwrap().path();
            if file.is_dir() {
                directories.push(file);
            } else if file.extension().is_some_and(|extension| extension == "rs")
                && std::fs::read_to_string(&file)
                    .unwrap()
                    .contains("IconName::")
            {
                lucide.push(file.strip_prefix(&ui).unwrap().to_owned());
            }
        }
    }
    lucide.sort();
    assert!(lucide.is_empty(), "Lucide icon names in {lucide:?}");
}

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

/// Reads what the toast center of the harness window shows.
fn read_center<R>(
    cx: &mut TestAppContext,
    harness: &Harness,
    read: impl FnOnce(&ToastCenter) -> R,
) -> R {
    cx.update_window(harness.handle, |_, window, cx| {
        let center = ToastCenter::for_window(window, cx);
        read(center.read(cx))
    })
    .unwrap()
}

fn toast_count(cx: &mut TestAppContext, harness: &Harness) -> usize {
    read_center(cx, harness, |center| center.queue().visible().len())
}

/// The ids of the toasts on screen, oldest first.
fn toast_ids(cx: &mut TestAppContext, harness: &Harness) -> Vec<ToastId> {
    read_center(cx, harness, |center| {
        center
            .queue()
            .visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect()
    })
}

/// How much of a toast's lifetime is left, from 1.0 down to 0.0; `None` once it is gone.
fn remaining(cx: &mut TestAppContext, harness: &Harness, id: ToastId) -> Option<f32> {
    read_center(cx, harness, |center| {
        center
            .queue()
            .visible()
            .into_iter()
            .find(|(visible, _, _)| *visible == id)
            .map(|(_, _, ratio)| ratio)
    })
}

/// Moves the test clock and lets the toast timer react.
fn advance(cx: &mut TestAppContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn focus_toast(cx: &mut TestAppContext, harness: &Harness, id: ToastId) {
    cx.update_window(harness.handle, |_, window, cx| {
        let center = ToastCenter::for_window(window, cx);
        let handle = center
            .read(cx)
            .focus_handle(id)
            .expect("the toast is on screen");
        // A window that is not active gets no focus events, as in the real app.
        window.activate_window();
        window.focus(&handle, cx);
        // Focus events reach their listeners when the window draws.
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn element_id(id: ToastId, part: &str) -> String {
    if part.is_empty() {
        format!("toast-{}", id.0)
    } else {
        format!("toast-{}-{part}", id.0)
    }
}

fn press(cx: &mut TestAppContext, harness: &Harness, key: &'static str) {
    cx.update_window(harness.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    cx.run_until_parked();
}

fn click_id(cx: &mut TestAppContext, harness: &Harness, id: String) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn hover_id(cx: &mut TestAppContext, harness: &Harness, id: String) {
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        window.hover(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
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

#[gpui_kit::test]
fn toasts_appear_at_the_top_right(cx: &mut TestAppContext) {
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
fn every_level_has_a_close_button_and_a_countdown_without_hover(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    for level in [
        ToastLevel::Info,
        ToastLevel::Success,
        ToastLevel::Warning,
        ToastLevel::Error,
    ] {
        show(cx, &harness, level, "Something happened");
        let id = *toast_ids(cx, &harness).last().unwrap();
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find(element_id(id, "")).visible());
            assert!(window.find(element_id(id, "close")).visible());
            assert!(window.find(element_id(id, "countdown")).visible());
        })
        .unwrap();
        click_id(cx, &harness, element_id(id, "close"));
    }
}

#[gpui_kit::test]
fn the_countdown_bar_shrinks_as_the_time_runs_out(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Error, "Broken");
    let id = toast_ids(cx, &harness)[0];
    let width = |cx: &mut TestAppContext| {
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            window.find(element_id(id, "countdown")).bounds().size.width
        })
        .unwrap()
    };
    let full = width(cx);
    advance(cx, 4_000);
    let half = width(cx);
    assert!(
        half < full * 0.6 && half > full * 0.4,
        "{half:?} of {full:?}"
    );
}

#[gpui_kit::test]
fn an_error_disappears_after_eight_seconds(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Error, "Broken");
    advance(cx, 7_000);
    assert_eq!(toast_count(cx, &harness), 1, "still open after 7 s");
    advance(cx, 1_200);
    assert_eq!(toast_count(cx, &harness), 0, "closed after 8 s");
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("toast-message").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn info_closes_before_an_error_does(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Info, "Saved");
    show(cx, &harness, ToastLevel::Error, "Broken");
    assert_eq!(toast_count(cx, &harness), 2);
    advance(cx, 4_500);
    assert_eq!(toast_count(cx, &harness), 1);
    assert_eq!(
        label(cx, &harness, "toast-message").as_deref(),
        Some("Broken")
    );
}

#[gpui_kit::test]
fn hovering_a_toast_pauses_its_countdown(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Error, "Broken");
    let id = toast_ids(cx, &harness)[0];
    advance(cx, 2_000);
    hover_id(cx, &harness, element_id(id, ""));
    let paused = remaining(cx, &harness, id).unwrap();
    advance(cx, 20_000);
    assert_eq!(
        remaining(cx, &harness, id),
        Some(paused),
        "hover must pause the timer"
    );
    hover_id(cx, &harness, "workspace-toolbar".into());
    advance(cx, 6_500);
    assert_eq!(toast_count(cx, &harness), 0, "the timer resumes on leave");
}

#[gpui_kit::test]
fn keyboard_focus_pauses_a_toast_like_hover(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Error, "Broken");
    let id = toast_ids(cx, &harness)[0];
    focus_toast(cx, &harness, id);
    let paused = remaining(cx, &harness, id).unwrap();
    advance(cx, 20_000);
    assert_eq!(
        remaining(cx, &harness, id),
        Some(paused),
        "focus must pause the timer"
    );
    cx.update_window(harness.handle, |_, window, cx| window.blur(cx))
        .unwrap();
    cx.run_until_parked();
    advance(cx, 8_500);
    assert_eq!(toast_count(cx, &harness), 0, "the timer resumes on blur");
}

#[gpui_kit::test]
fn escape_dismisses_only_a_focused_toast(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    show(cx, &harness, ToastLevel::Error, "First");
    show(cx, &harness, ToastLevel::Error, "Second");
    let ids = toast_ids(cx, &harness);
    press(cx, &harness, "escape");
    assert_eq!(toast_count(cx, &harness), 2, "nothing is focused");
    focus_toast(cx, &harness, ids[0]);
    press(cx, &harness, "escape");
    assert_eq!(
        toast_ids(cx, &harness),
        vec![ids[1]],
        "only the focused toast closes"
    );
}

#[gpui_kit::test]
fn the_close_button_closes_a_toast_while_a_dialog_is_open(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    cx.update_window(harness.handle, |_, window, cx| {
        open_modal(window, cx, "A dialog".into(), "Body", vec![]);
    })
    .unwrap();
    cx.run_until_parked();
    show(cx, &harness, ToastLevel::Error, "Broken");
    let id = toast_ids(cx, &harness)[0];
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("modal-title").visible());
    })
    .unwrap();
    click_id(cx, &harness, element_id(id, "close"));
    assert_eq!(toast_count(cx, &harness), 0);
}

#[gpui_kit::test]
fn an_action_toast_runs_its_action_and_closes(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    let ran = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = ran.clone();
    let id = cx
        .update_window(harness.handle, |_, window, cx| {
            notify_action(
                window,
                cx,
                ToastLevel::Info,
                "Saved",
                "The video is ready.",
                "Open folder",
                move |_, _| counter.set(counter.get() + 1),
            )
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(element_id(id, "action")).label(),
            Some("Open folder")
        );
    })
    .unwrap();
    advance(cx, 9_000);
    assert_eq!(toast_count(cx, &harness), 1, "an action toast lasts 10 s");
    click_id(cx, &harness, element_id(id, "action"));
    assert_eq!(ran.get(), 1);
    assert_eq!(toast_count(cx, &harness), 0);
}

#[gpui_kit::test]
fn a_burst_of_errors_never_shows_more_than_three_toasts(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    for _ in 0..20 {
        show(cx, &harness, ToastLevel::Error, "Broken");
    }
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        let ids: Vec<_> = (1..=20)
            .filter(|n| window.try_find(format!("toast-{n}")).is_some())
            .collect();
        assert_eq!(ids, vec![1, 2, 3], "only the visible toasts are drawn");
    })
    .unwrap();
    // The waiting ones appear as the first ones close.
    advance(cx, 8_500);
    assert_eq!(toast_ids(cx, &harness).first().map(|id| id.0), Some(4));
}

#[gpui_kit::test]
fn a_toast_pushed_out_by_a_newer_one_loses_its_state(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    for message in ["One", "Two", "Three"] {
        show(cx, &harness, ToastLevel::Info, message);
    }
    let evicted = toast_ids(cx, &harness)[0];
    assert!(read_center(cx, &harness, |center| center.focus_handle(evicted)).is_some());
    show(cx, &harness, ToastLevel::Error, "Four");
    assert!(!toast_ids(cx, &harness).contains(&evicted));
    let handle = read_center(cx, &harness, |center| center.focus_handle(evicted));
    assert!(handle.is_none(), "the evicted toast still has state");
    // The others keep counting down.
    advance(cx, 4_500);
    assert_eq!(toast_count(cx, &harness), 1);
}

#[gpui_kit::test]
fn a_rejected_source_file_is_listed_in_the_activity_log(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    let path = harness.dir.join("notes.txt");
    std::fs::write(&path, "not media").unwrap();
    let task = cx
        .update_window(harness.handle, |_, window, cx| {
            harness.view.update(cx, |view, cx| {
                view.add_source_path(path.clone(), window, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    drop(task);
    // The toast is gone, but the log still has the error.
    advance(cx, 12_000);
    assert_eq!(toast_count(cx, &harness), 0);
    click_id(cx, &harness, "activity-log-button".into());
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("activity-log").visible());
        let entry = window.find("activity-log-entry-0");
        let label = entry.label().unwrap();
        assert!(label.contains("Cannot open “notes.txt”"), "{label}");
        assert!(
            label.contains("This file type is not a supported video format."),
            "{label}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_empty_activity_log_says_so_in_both_languages(cx: &mut TestAppContext) {
    for (language, text) in [
        (Language::English, "No notifications yet"),
        (Language::Vietnamese, "Chưa có thông báo"),
    ] {
        assert_eq!(tr(language, Text::ActivityLogEmpty), text);
        let harness = open(cx, language);
        click_id(cx, &harness, "activity-log-button".into());
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("activity-log").visible());
            assert_eq!(window.find("activity-log-empty").label(), Some(text));
            window.close_dialog(cx);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn the_activity_log_button_sits_in_the_export_list_row_collapsed_and_expanded(
    cx: &mut TestAppContext,
) {
    let harness = open(cx, Language::English);
    for _ in 0..2 {
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            let button = window.find("activity-log-button");
            let title = window.find("queue-title");
            let toggle = window.find("queue-toggle");
            assert!(button.visible());
            let center = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| bounds.center().y;
            for other in [title.bounds(), toggle.bounds()] {
                let gap = (center(button.bounds()) - center(other)).abs();
                assert!(gap < px(8.), "not in the same row: {gap:?}");
            }
            assert!(
                button.bounds().right() <= toggle.bounds().left()
                    || button.bounds().left() >= toggle.bounds().right(),
                "overlaps the toggle"
            );
            assert!(
                button.bounds().right() <= title.bounds().left()
                    || button.bounds().left() >= title.bounds().right(),
                "overlaps the title"
            );
        })
        .unwrap();
        click(cx, &harness, "queue-toggle");
    }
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
            JobEvent::Failed(
                JobId(id),
                FailureReport {
                    message: "disk full".into(),
                    kind: FailureKind::DiskFull,
                    stage: FailureStage::Execution,
                    duration: None,
                },
            ),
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
        .send(JobEvent::Failed(
            id,
            FailureReport {
                message: "disk full".into(),
                kind: FailureKind::DiskFull,
                stage: FailureStage::Execution,
                duration: None,
            },
        ))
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
