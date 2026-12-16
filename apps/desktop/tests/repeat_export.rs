//! Repeated presses of the export button never queue the same export twice.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{px, size, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc, sync::Semaphore};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::job::{FailureKind, Job, JobKind, JobState},
    i18n::{tr, tr_fmt, Language, Text},
    ports::{
        events::EventSender,
        export_runner::{ExportRunner, RunFailure, RunFuture},
        JobStore,
    },
    services::job_scheduler::{JobScheduler, Limits, NewJob},
    settings::Settings,
    update::UpdateState,
};
use vaio_desktop::{
    state::AppState,
    ui::{
        settings::SettingsView,
        workspace::{RevealFolder, WorkspaceView},
    },
};
use vaio_media::ffmpeg::FfmpegPaths;
use vaio_platform::{channel::Channel, settings_store::SettingsStore};
use vaio_storage::{Database, SqliteJobStore};

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| Runtime::new().unwrap())
}

/// What the test makes the runner do.
#[derive(Default)]
struct Faults {
    fail: AtomicBool,
    hold_cleanup: AtomicBool,
}

/// A runner that finishes one job for each permit the test adds.
struct Gate(Arc<Semaphore>, Arc<Faults>);
impl ExportRunner for Gate {
    fn run<'a>(
        &'a self,
        _: &'a Job,
        _: &'a mut (dyn FnMut(f32) + Send),
        _: CancellationToken,
    ) -> RunFuture<'a> {
        Box::pin(async move {
            self.0.acquire().await.unwrap().forget();
            if self.1.fail.load(Ordering::SeqCst) {
                return Err(RunFailure::new(FailureKind::DiskFull, "disk full".into()));
            }
            Ok(vec![])
        })
    }
    fn cleanup_temp(&self, _: &Job) -> Result<(), RunFailure> {
        // Keeps a retry in flight; the deadline stops a failed test from hanging.
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.1.hold_cleanup.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

struct Harness {
    window: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    store: Arc<dyn JobStore>,
    gate: Arc<Semaphore>,
    faults: Arc<Faults>,
    revealed: Rc<RefCell<Vec<PathBuf>>>,
}

fn clip(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    assert!(std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=64x48:rate=10"
        ])
        .args(["-t", "10", "-c:v", "libx264"])
        .arg(&path)
        .status()
        .unwrap()
        .success());
    path
}

/// A window with one video that has one segment; a blocker job holds the only runner slot.
async fn open(cx: &mut TestAppContext, name: &str) -> (Harness, Entity<WorkspaceView>, PathBuf) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let dir = std::env::temp_dir().join(format!("vaio-repeat-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(Language::Vietnamese),
            ..Default::default()
        })
        .unwrap();
    let store: Arc<dyn JobStore> = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let gate = Arc::new(Semaphore::new(0));
    let faults = Arc::new(Faults::default());
    let (tx, rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        Arc::new(JobScheduler::new(
            store.clone(),
            Arc::new(Gate(gate.clone(), faults.clone())),
            EventSender(tx),
            Limits {
                downloads: 1,
                encodes: 1,
            },
        ))
    };
    scheduler
        .submit(NewJob {
            kind: JobKind::Cut,
            payload: "{}".into(),
        })
        .unwrap();
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let revealed = Rc::new(RefCell::new(Vec::new()));
    let log = revealed.clone();
    let (window, view, state) = cx.update(|cx| {
        cx.set_global(RevealFolder(Rc::new(
            move |path: &Path, _: &mut gpui_kit::App| log.borrow_mut().push(path.to_owned()),
        )));
        let state = cx.new(|_| {
            AppState::new(runtime().handle().clone(), Some(tools), rx)
                .with_scheduler(scheduler)
                .with_job_store(store.clone())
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
        let (window, view) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1200.), px(800.)),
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
    let harness = Harness {
        window,
        state,
        store,
        gate,
        faults,
        revealed,
    };
    let source = clip(&dir, "a.mp4");
    add(cx, &harness, &view, source.clone()).await;
    harness.click(cx, "segment-add");
    (harness, view, dir)
}

async fn add(cx: &mut TestAppContext, h: &Harness, view: &Entity<WorkspaceView>, path: PathBuf) {
    cx.update_window(h.window, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
}

impl Harness {
    fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn label(&self, cx: &mut TestAppContext, id: &'static str) -> Option<String> {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find(id)
                .and_then(|node| node.label().map(str::to_owned))
        })
        .unwrap()
    }
    /// Waits until store and screen agree on the exports' states; retried jobs have no order.
    fn wait(&self, cx: &mut TestAppContext, states: &[JobState]) {
        for _ in 0..500 {
            cx.run_until_parked();
            let stored: Vec<_> = self.store.list().unwrap()[1..]
                .iter()
                .map(|job| job.job.state())
                .collect();
            let shown = cx.update(|cx| {
                let jobs = self.state.read(cx).jobs();
                jobs.iter()
                    .skip(1)
                    .filter_map(|row| row.state())
                    .collect::<Vec<_>>()
            });
            if stored == shown && (stored == states || stored.iter().rev().eq(states)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("jobs never reached {states:?}");
    }
    /// Waits until the last press has been answered and `id` is on screen.
    fn answer(&self, cx: &mut TestAppContext, id: &'static str) -> String {
        let submitting = tr(Language::Vietnamese, Text::ExportSubmitting);
        for _ in 0..500 {
            match self.label(cx, id) {
                Some(label) if label != submitting => return label,
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
            cx.run_until_parked();
        }
        panic!("{id} never appeared");
    }
    /// Gives a rejected command time to report, then checks that no row carries an error.
    fn assert_no_errors(&self, cx: &mut TestAppContext) {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(10));
            cx.run_until_parked();
        }
        cx.update(|cx| {
            for row in self.state.read(cx).jobs().iter().skip(1) {
                assert_eq!(row.error(), None, "job {:?}", row.id());
            }
        });
    }
    fn exports(&self) -> usize {
        self.store.list().unwrap().len() - 1
    }
}

#[gpui_kit::test]
async fn export_button_stays_busy(cx: &mut TestAppContext) {
    let (h, view, dir) = open(cx, "busy").await;
    assert_eq!(h.label(cx, "export-button").as_deref(), Some("Xuất"));
    cx.update_window(h.window, |_, window, cx| {
        for _ in 0..10 {
            window.render_frame(cx);
            window.click("export-button", cx);
        }
    })
    .unwrap();
    h.wait(cx, &[JobState::Queued]);
    for state in [JobState::Queued, JobState::Running] {
        if state == JobState::Running {
            h.gate.add_permits(1);
            h.wait(cx, &[state]);
        }
        assert_eq!(h.label(cx, "export-button").as_deref(), Some("Đang xuất…"));
        h.click(cx, "export-button");
        assert_eq!(h.exports(), 1, "{state:?}");
    }
    add(cx, &h, &view, clip(&dir, "b.mp4")).await;
    assert_eq!(h.label(cx, "export-button").as_deref(), Some("Xuất"));
    let first = gpui_kit::SharedString::from(format!("source:{}", dir.join("a.mp4").display()));
    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(first, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(h.label(cx, "export-button").as_deref(), Some("Đang xuất…"));
}

#[gpui_kit::test]
async fn finished_export_asks_again(cx: &mut TestAppContext) {
    let (h, _view, dir) = open(cx, "again").await;
    h.click(cx, "export-button");
    h.gate.add_permits(2);
    h.wait(cx, &[JobState::Succeeded]);
    h.click(cx, "export-button");
    assert_eq!(
        h.label(cx, "modal-title").as_deref(),
        Some("Đoạn này đã xuất rồi")
    );
    assert_eq!(
        h.label(cx, "export-again-open").as_deref(),
        Some("Mở thư mục")
    );
    assert_eq!(
        h.label(cx, "export-again-new").as_deref(),
        Some("Xuất thêm bản nữa")
    );
    h.click(cx, "export-again-open");
    assert_eq!(*h.revealed.borrow(), vec![dir.join("a-export")]);
    assert_eq!(h.exports(), 1);
    h.click(cx, "export-button");
    h.click(cx, "export-again-new");
    h.gate.add_permits(1);
    h.wait(cx, &[JobState::Succeeded, JobState::Succeeded]);
    assert_eq!(h.exports(), 2);
}

#[gpui_kit::test]
async fn export_buttons_follow_videos_with_cuts(cx: &mut TestAppContext) {
    let (h, view, dir) = open(cx, "labels").await;
    assert_eq!(h.label(cx, "export-button").as_deref(), Some("Xuất"));
    assert_eq!(h.label(cx, "process-all-button"), None);
    add(cx, &h, &view, clip(&dir, "b.mp4")).await;
    assert_eq!(h.label(cx, "export-button").as_deref(), Some("Xuất"));
    assert_eq!(h.label(cx, "process-all-button"), None);
    h.click(cx, "segment-add");
    assert_eq!(
        h.label(cx, "export-button").as_deref(),
        Some("Xuất video này")
    );
    assert_eq!(
        h.label(cx, "process-all-button").as_deref(),
        Some("Xuất cả 2 video")
    );
}

#[gpui_kit::test]
async fn a_second_press_does_not_retry_again(cx: &mut TestAppContext) {
    let (h, _view, _dir) = open(cx, "retry-once").await;
    h.click(cx, "export-button");
    h.faults.fail.store(true, Ordering::SeqCst);
    h.gate.add_permits(2);
    h.wait(cx, &[JobState::Failed]);
    h.faults.fail.store(false, Ordering::SeqCst);
    h.faults.hold_cleanup.store(true, Ordering::SeqCst);
    h.click(cx, "export-button");
    h.answer(cx, "export-status");
    let busy = tr(Language::Vietnamese, Text::ExportBusy);
    assert_eq!(h.label(cx, "export-button").as_deref(), Some(busy));
    h.click(cx, "export-button");
    h.faults.hold_cleanup.store(false, Ordering::SeqCst);
    h.wait(cx, &[JobState::Running]);
    h.assert_no_errors(cx);
    assert_eq!(h.exports(), 1);
}

#[gpui_kit::test]
async fn a_second_export_all_does_not_retry_again(cx: &mut TestAppContext) {
    let (h, view, dir) = open(cx, "retry-all").await;
    add(cx, &h, &view, clip(&dir, "b.mp4")).await;
    h.click(cx, "segment-add");
    h.click(cx, "process-all-button");
    h.faults.fail.store(true, Ordering::SeqCst);
    h.gate.add_permits(3);
    h.wait(cx, &[JobState::Failed, JobState::Failed]);
    h.faults.fail.store(false, Ordering::SeqCst);
    h.faults.hold_cleanup.store(true, Ordering::SeqCst);
    h.click(cx, "process-all-button");
    h.answer(cx, "batch-status");
    h.click(cx, "process-all-button");
    let busy = tr_fmt(Language::Vietnamese, Text::ProcessAllBusy, &["2"]);
    assert_eq!(h.answer(cx, "batch-status"), busy);
    h.faults.hold_cleanup.store(false, Ordering::SeqCst);
    h.wait(cx, &[JobState::Running, JobState::Queued]);
    h.assert_no_errors(cx);
    assert_eq!(h.exports(), 2);
}

#[gpui_kit::test]
async fn switching_videos_during_a_repeat_export_still_says_it_was_exported(
    cx: &mut TestAppContext,
) {
    let (h, view, dir) = open(cx, "switched").await;
    h.click(cx, "export-button");
    h.gate.add_permits(2);
    h.wait(cx, &[JobState::Succeeded]);
    add(cx, &h, &view, clip(&dir, "b.mp4")).await;
    let source =
        |name: &str| gpui_kit::SharedString::from(format!("source:{}", dir.join(name).display()));
    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(source("a.mp4"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click("export-button", cx);
        window.render_frame(cx);
        window.click(source("b.mp4"), cx);
    })
    .unwrap();
    let told = |cx: &mut TestAppContext| {
        cx.update_window(h.window, |_, window, cx| {
            vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
                .read(cx)
                .queue()
                .visible()
                .into_iter()
                .any(|(_, spec, _)| {
                    spec.title.as_deref() == Some("Đoạn này đã xuất rồi") && spec.message == "a.mp4"
                })
        })
        .unwrap()
    };
    for _ in 0..500 {
        cx.run_until_parked();
        if told(cx) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(told(cx), "the press on a.mp4 went unanswered");
    assert_eq!(h.label(cx, "modal-title"), None);
    assert_eq!(h.exports(), 1);
}
