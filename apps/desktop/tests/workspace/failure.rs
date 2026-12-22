use super::*;
use std::{
    cell::RefCell,
    collections::HashSet,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::export::OutputFormat,
    ports::{
        events::EventSender,
        export_runner::{ExportRunner, RunFailure, RunFuture},
        JobStore,
    },
    services::job_scheduler::{JobScheduler, Limits, NewJob},
};
use vaio_desktop::ui::workspace::{
    failure_action, newly_failed_sources, row_percent, FailureAction, PickReexportFolder,
    RevealFolder,
};
use vaio_media::export_runner::FfmpegExportRunner;
use vaio_storage::{Database, SqliteJobStore};

#[gpui_kit::test]
fn queue_panel_can_be_collapsed(cx: &mut TestAppContext) {
    let (handle, _, tx) = open(cx, Language::English);
    tx.send(JobEvent::StateChanged(JobId(8), JobState::Queued))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("job-8").visible());
        window.click("queue-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("job-8").is_none());
        assert!(window.find("workspace-queue").visible());
        window.click("queue-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("job-8").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn details_button_expands_and_row_retries(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let dir = directory("failed-queue-details");
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let tools = || FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let mut payload = ExportJobPayload::from_json(&export_payload_json("/tmp/video.mp4")).unwrap();
    payload.out_dir = dir.clone();
    let payload = payload.to_json().unwrap();
    for _ in 0..30 {
        store.insert(JobKind::Cut, &payload).unwrap();
    }
    let id = store.insert(JobKind::Cut, &payload).unwrap();
    store.transition(id, JobState::Running, None).unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        JobScheduler::new(
            store.clone(),
            Arc::new(FfmpegExportRunner::new(store.clone(), tools())),
            EventSender(tx.clone()),
            Limits {
                downloads: 0,
                encodes: 0,
            },
        )
    };
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(Language::Vietnamese),
            ..Default::default()
        })
        .unwrap();
    let (handle, _) = cx.update(|cx| {
        let state = cx.new(|_| {
            let mut state = AppState::new(runtime().handle().clone(), Some(tools()), rx)
                .with_scheduler(Arc::new(scheduler))
                .with_job_store(store.clone());
            for job in store.list().unwrap() {
                state.apply_stored_job(&job);
            }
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
        gpui_kit::open_window(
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
        .unwrap()
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let target = window.find(format!("job-{}", id.0)).bounds();
        let queue = window.find("workspace-queue").bounds();
        assert!(target.top() >= queue.bottom(), "the row starts off screen");
        window.click("queue-toggle", cx);
    })
    .unwrap();
    store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )
        .unwrap();
    tx.send(JobEvent::StateChanged(id, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("queue-rows").is_none());
        assert_eq!(window.find("toast-1-action").label(), Some("Xem chi tiết"));
        window.click("toast-1-action", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let viewport = window.find("queue-rows").bounds();
        let row = window.find(format!("job-row-{}", id.0)).bounds();
        assert!(
            contains_bounds(viewport, row),
            "{row:?} outside {viewport:?}"
        );
        let retry = format!("job-retry-{}", id.0);
        assert_eq!(window.find(retry.clone()).label(), Some("Thử lại"));
        window.click(retry, cx);
    })
    .unwrap();
    runtime()
        .spawn(async move {
            tokio::time::timeout(Duration::from_secs(3), async {
                while store.get(id).unwrap().job.state() != JobState::Queued {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(store.list().unwrap().len(), 31);
        })
        .await
        .unwrap();
}

#[test]
fn newly_failed_sources_and_failure_action_rules() {
    let mut previous = HashSet::new();
    previous.insert(JobId(1));
    let sources = newly_failed_sources(
        &previous,
        &[
            (JobId(1), PathBuf::from("/tmp/old.mp4")),
            (JobId(2), PathBuf::from("/tmp/dup.mp4")),
            (JobId(3), PathBuf::from("/tmp/dup.mp4")),
        ],
    );
    assert_eq!(sources, vec![PathBuf::from("/tmp/dup.mp4")]);

    let only_old = newly_failed_sources(&previous, &[(JobId(1), PathBuf::from("/tmp/old.mp4"))]);
    assert!(only_old.is_empty());

    assert_eq!(
        failure_action(FailureKind::DiskFull, CutMode::Fast, OutputFormat::Source),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::NoPermission,
            CutMode::Fast,
            OutputFormat::Source
        ),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::NoPermission,
            CutMode::Precise,
            OutputFormat::Mp4
        ),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::FolderMissing,
            CutMode::Fast,
            OutputFormat::Source
        ),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::FolderMissing,
            CutMode::Precise,
            OutputFormat::Mp4
        ),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::DurationMismatch,
            CutMode::Fast,
            OutputFormat::Source
        ),
        FailureAction::RetryPrecise
    );
    assert_eq!(
        failure_action(FailureKind::Unknown, CutMode::Precise, OutputFormat::Mp4),
        FailureAction::Retry
    );
}

#[test]
fn wav_failure_never_offers_precise() {
    use vaio_core::domain::export::{ExportMode, OutputFormat};
    use vaio_desktop::commands::export::{reexport_payload, Reexport};
    use vaio_media::export_runner::ExportJobPayload;

    assert_eq!(
        failure_action(
            FailureKind::DurationMismatch,
            CutMode::Fast,
            OutputFormat::Wav
        ),
        FailureAction::Retry
    );
    assert_eq!(
        failure_action(
            FailureKind::DurationMismatch,
            CutMode::Precise,
            OutputFormat::Wav
        ),
        FailureAction::Retry
    );
    assert_eq!(
        failure_action(FailureKind::DiskFull, CutMode::Fast, OutputFormat::Wav),
        FailureAction::ChooseFolder
    );
    assert_eq!(
        failure_action(
            FailureKind::DurationMismatch,
            CutMode::Fast,
            OutputFormat::Source
        ),
        FailureAction::RetryPrecise
    );

    let wav_job = ExportJobPayload {
        source: PathBuf::from("/a/video.mkv"),
        segments: vec![(0, 5_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: Some(OutputFormat::Wav),
        out_dir: PathBuf::from("/a"),
        stem: "clip".into(),
        force_reencode: false,
    };
    let moved = reexport_payload(&wav_job, Reexport::Folder(PathBuf::from("/b")));
    assert_eq!(moved.output_format(), OutputFormat::Wav);
    assert_eq!(moved.out_dir, PathBuf::from("/b"));
}

#[test]
fn row_percent_hides_failures() {
    assert_eq!(row_percent(JobState::Failed, 0.9999999), None);
    assert_eq!(row_percent(JobState::Failed, 0.0), None);
}

#[test]
fn row_percent_reserves_completion_for_success() {
    assert_eq!(row_percent(JobState::Running, 0.999999), Some(99));
    assert_eq!(row_percent(JobState::Running, 1.0), Some(99));
    assert_eq!(row_percent(JobState::Succeeded, 1.0), Some(100));
}

#[tokio::test]
async fn row_percent_is_absent_while_failure_evidence_is_retained() {
    use vaio_core::{
        domain::job::{DurationEvidence, FailureStage},
        ports::events::FailureReport,
    };

    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, rx);
    let id = JobId(91);
    let report = FailureReport {
        message: "export duration differs from expected".into(),
        kind: FailureKind::DurationMismatch,
        stage: FailureStage::Verification,
        duration: Some(DurationEvidence {
            expected_ms: 15_000,
            measured_ms: 16_074,
            lower_ms: 14_866,
            upper_ms: 15_133,
        }),
        rejected_command: false,
    };
    state.apply_event(JobEvent::Progress(id, 0.999999));
    state.apply_event(JobEvent::StateChanged(id, JobState::Failed));
    state.apply_event(JobEvent::Failed(id, report.clone()));

    let row = &state.jobs()[0];
    assert_eq!(row_percent(row.state().unwrap(), row.progress()), None);
    assert_eq!(row.failure(), Some(&report));
    assert_eq!(row.failure_kind(), Some(FailureKind::DurationMismatch));
    state.apply_event(JobEvent::StateChanged(id, JobState::Queued));
    assert_eq!(state.jobs()[0].failure(), None);
}

#[derive(Default)]
struct ControlledFaults {
    kind: std::sync::Mutex<Option<FailureKind>>,
    cleanup_failure: std::sync::Mutex<Option<RunFailure>>,
    hold_cleanup: AtomicBool,
}

struct ControlledRunner {
    gate: Arc<Semaphore>,
    faults: Arc<ControlledFaults>,
}

impl ExportRunner for ControlledRunner {
    fn run<'a>(
        &'a self,
        _: &'a Job,
        _: &'a mut (dyn FnMut(f32) + Send),
        _: CancellationToken,
    ) -> RunFuture<'a> {
        Box::pin(async move {
            self.gate.acquire().await.unwrap().forget();
            if let Some(kind) = *self.faults.kind.lock().unwrap() {
                return Err(RunFailure::new(kind, "injected failure".into()));
            }
            Ok(vec![])
        })
    }
    fn cleanup_temp(&self, _: &Job) -> Result<(), RunFailure> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.faults.hold_cleanup.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if let Some(failure) = self.faults.cleanup_failure.lock().unwrap().clone() {
            return Err(failure);
        }
        Ok(())
    }
}

struct ControlledHarness {
    handle: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    store: Arc<SqliteJobStore>,
    scheduler: Arc<JobScheduler>,
    tx: mpsc::UnboundedSender<JobEvent>,
    gate: Arc<Semaphore>,
    faults: Arc<ControlledFaults>,
    dir: PathBuf,
}

fn open_with_controlled_runner(cx: &mut TestAppContext, name: &str) -> ControlledHarness {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let dir = directory(name);
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let gate = Arc::new(Semaphore::new(0));
    let faults = Arc::new(ControlledFaults::default());
    let (tx, rx) = mpsc::unbounded_channel();
    let scheduler = {
        let _guard = runtime().enter();
        Arc::new(JobScheduler::new(
            store.clone(),
            Arc::new(ControlledRunner {
                gate: gate.clone(),
                faults: faults.clone(),
            }),
            EventSender(tx.clone()),
            Limits {
                downloads: 1,
                encodes: 1,
            },
        ))
    };
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(Language::Vietnamese),
            ..Default::default()
        })
        .unwrap();
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let (handle, state) = cx.update(|cx| {
        let state = cx.new(|_| {
            AppState::new(runtime().handle().clone(), Some(tools), rx)
                .with_scheduler(scheduler.clone())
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
        let (window, _) = gpui_kit::open_window(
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
        (window, state)
    });
    ControlledHarness {
        handle,
        state,
        store,
        scheduler,
        tx,
        gate,
        faults,
        dir,
    }
}

#[gpui_kit::test]
async fn failure_toast_offers_precise_folder_and_retry_actions(cx: &mut TestAppContext) {
    let ControlledHarness {
        handle,
        state,
        store,
        scheduler,
        tx: _tx,
        gate,
        faults,
        dir,
    } = open_with_controlled_runner(cx, "toast-actions");
    let out_a = dir.join("out-a");
    let out_b = dir.join("out-b");
    std::fs::create_dir_all(&out_a).unwrap();

    let submit_payload = |cut: CutMode, source: &str| {
        let payload = ExportJobPayload {
            source: PathBuf::from(source),
            segments: vec![(0, 1_000)],
            cut,
            export: ExportMode::Separate,
            format: None,
            out_dir: out_a.clone(),
            stem: "clip".into(),
            force_reencode: false,
        }
        .to_json()
        .unwrap();
        scheduler
            .submit(vaio_core::services::job_scheduler::NewJob {
                kind: JobKind::Cut,
                payload,
            })
            .unwrap()
    };

    let latest_error_toast = |window: &gpui_kit::Window, cx: &mut gpui_kit::App| -> u64 {
        vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
            .read(cx)
            .queue()
            .visible()
            .into_iter()
            .rev()
            .find(|(_, spec, _)| spec.level == vaio_core::feedback::Level::Error)
            .map(|(id, _, _)| id.0)
            .expect("expected a visible error toast")
    };

    // 1. DurationMismatch + Fast -> "Xuất lại bằng Chính xác" submits a new Precise job.
    *faults.kind.lock().unwrap() = Some(FailureKind::DurationMismatch);
    let fast_id = submit_payload(CutMode::Fast, "/tmp/fast.mp4");
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(fast_id).unwrap().job.state() == JobState::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    let count_before = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        assert_eq!(
            window.find(format!("toast-{toast_id}-action")).label(),
            Some("Xem chi tiết")
        );
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Xuất lại bằng Chính xác")
        );
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..200 {
        cx.run_until_parked();
        if store.list().unwrap().len() == count_before + 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let jobs = store.list().unwrap();
    assert_eq!(jobs.len(), count_before + 1);
    let new_payload = ExportJobPayload::from_json(&jobs.last().unwrap().payload).unwrap();
    assert!(new_payload.force_reencode);
    assert_eq!(new_payload.cut, CutMode::Fast);
    // Let the re-exported job succeed cleanly.
    *faults.kind.lock().unwrap() = None;
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store
            .get(jobs.last().unwrap().job.id())
            .unwrap()
            .job
            .state()
            == JobState::Succeeded
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    // 2. DiskFull -> "Chọn thư mục khác": cancel submits nothing, pick submits with chosen folder.
    let picked: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let picked_reader = picked.clone();
    cx.update(|cx| {
        cx.set_global(PickReexportFolder(Rc::new(move || {
            picked_reader.borrow().clone()
        })));
    });
    *faults.kind.lock().unwrap() = Some(FailureKind::DiskFull);
    let disk_id = submit_payload(CutMode::Fast, "/tmp/disk.mp4");
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(disk_id).unwrap().job.state() == JobState::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    let count_before_cancel = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        assert_eq!(
            window.find(format!("toast-{toast_id}-action")).label(),
            Some("Xem chi tiết")
        );
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Chọn thư mục khác")
        );
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..20 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(store.list().unwrap().len(), count_before_cancel);

    // Trigger another DiskFull toast and pick out_b.
    *picked.borrow_mut() = Some(out_b.clone());
    let disk_id_2 = submit_payload(CutMode::Fast, "/tmp/disk2.mp4");
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(disk_id_2).unwrap().job.state() == JobState::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Chọn thư mục khác")
        );
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..200 {
        cx.run_until_parked();
        if store.list().unwrap().len() == count_before_cancel + 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let jobs = store.list().unwrap();
    assert_eq!(jobs.len(), count_before_cancel + 2);
    let moved_payload = ExportJobPayload::from_json(&jobs.last().unwrap().payload).unwrap();
    assert_eq!(moved_payload.out_dir, out_b);
    *faults.kind.lock().unwrap() = None;
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store
            .get(jobs.last().unwrap().job.id())
            .unwrap()
            .job
            .state()
            == JobState::Succeeded
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    // 3. Unknown + Precise -> "Thử lại" retries the same job id.
    *faults.kind.lock().unwrap() = Some(FailureKind::Unknown);
    let retry_id = submit_payload(CutMode::Precise, "/tmp/precise.mp4");
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(retry_id).unwrap().job.state() == JobState::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    *faults.kind.lock().unwrap() = None;
    let total_before_retry = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Thử lại")
        );
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(retry_id).unwrap().job.state() == JobState::Succeeded {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(store.list().unwrap().len(), total_before_retry);
    let _ = state;
}

#[gpui_kit::test]
async fn failure_toast_counts_distinct_sources_renotifies_and_skips_pending_retry(
    cx: &mut TestAppContext,
) {
    let ControlledHarness {
        handle,
        state,
        store,
        scheduler,
        tx,
        gate,
        faults,
        dir,
    } = open_with_controlled_runner(cx, "toast-distinct");
    let insert_job = |source: &str| {
        let payload = ExportJobPayload {
            source: PathBuf::from(source),
            segments: vec![(0, 1_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: None,
            out_dir: dir.clone(),
            stem: "clip".into(),
            force_reencode: false,
        }
        .to_json()
        .unwrap();
        let id = store.insert(JobKind::Cut, &payload).unwrap();
        store.transition(id, JobState::Running, None).unwrap();
        store
            .transition_with_failure_kind(
                id,
                JobState::Failed,
                Some("disk full"),
                Some(FailureKind::DiskFull),
            )
            .unwrap();
        id
    };

    // Two jobs for the same source failing in one update -> single-video toast (no count).
    let a1 = insert_job("/tmp/same.mp4");
    let a2 = insert_job("/tmp/same.mp4");
    tx.send(JobEvent::StateChanged(a1, JobState::Failed))
        .unwrap();
    tx.send(JobEvent::StateChanged(a2, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some("Không thể xuất “same.mp4”")
        );
        window.click("toast-1-close", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // Two distinct sources failing in one update -> count is 2 (not 3 or 4).
    let b = insert_job("/tmp/b.mp4");
    let c = insert_job("/tmp/c.mp4");
    tx.send(JobEvent::StateChanged(b, JobState::Failed))
        .unwrap();
    tx.send(JobEvent::StateChanged(c, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some("Không thể xuất 2 video")
        );
        window.click("toast-2-close", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // Pending retry in scheduler must not toast again; after retry runs and fails again,
    // it notifies again with the video name and no count.
    *faults.kind.lock().unwrap() = Some(FailureKind::DiskFull);
    faults.hold_cleanup.store(true, Ordering::SeqCst);
    scheduler.retry(b);
    // While retry is pending in the scheduler, triggering an observer pass must not toast.
    cx.update(|cx| state.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("toast-title").is_none());
    })
    .unwrap();

    // Release cleanup and let the retried job fail again -> notifies again with no count.
    faults.hold_cleanup.store(false, Ordering::SeqCst);
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        let jobs = store.list().unwrap();
        if gate.available_permits() == 0
            && scheduler.retrying().is_empty()
            && jobs.iter().find(|j| j.job.id() == b).unwrap().job.state() == JobState::Failed
            && cx.update(|cx| {
                state
                    .read(cx)
                    .jobs()
                    .iter()
                    .find(|r| r.id() == b)
                    .is_some_and(|r| r.state() == Some(JobState::Failed))
            })
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some("Không thể xuất “b.mp4”")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn batched_retry_refailure_notifies_again(cx: &mut TestAppContext) {
    let ControlledHarness {
        handle,
        store,
        tx,
        dir,
        ..
    } = open_with_controlled_runner(cx, "toast-batched-refail");
    let payload = ExportJobPayload {
        source: PathBuf::from("/tmp/batched.mp4"),
        segments: vec![(0, 1_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: None,
        out_dir: dir,
        stem: "clip".into(),
        force_reencode: false,
    }
    .to_json()
    .unwrap();
    let id = store.insert(JobKind::Cut, &payload).unwrap();
    store.transition(id, JobState::Running, None).unwrap();
    store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )
        .unwrap();
    tx.send(JobEvent::StateChanged(id, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some("Không thể xuất “batched.mp4”")
        );
        window.click("toast-1-close", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // All three transitions arrive before the UI observer wakes up.
    tx.send(JobEvent::StateChanged(id, JobState::Queued))
        .unwrap();
    tx.send(JobEvent::StateChanged(id, JobState::Running))
        .unwrap();
    tx.send(JobEvent::StateChanged(id, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toast-title").label(),
            Some("Không thể xuất “batched.mp4”")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn reexport_toast_button_dedups_retries_and_asks_again(cx: &mut TestAppContext) {
    let ControlledHarness {
        handle,
        store,
        scheduler,
        gate,
        faults,
        dir,
        ..
    } = open_with_controlled_runner(cx, "toast-reexport-repeat");
    let out_a = dir.join("out-a");
    std::fs::create_dir_all(&out_a).unwrap();

    let revealed: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let revealed_writer = revealed.clone();
    cx.update(|cx| {
        cx.set_global(RevealFolder(Rc::new(move |folder, _| {
            revealed_writer.borrow_mut().push(folder.to_path_buf());
        })));
    });

    let submit_payload = |force_reencode: bool, source: &str| {
        let payload = ExportJobPayload {
            source: PathBuf::from(source),
            segments: vec![(0, 1_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: None,
            out_dir: out_a.clone(),
            stem: "clip".into(),
            force_reencode,
        }
        .to_json()
        .unwrap();
        scheduler
            .submit(vaio_core::services::job_scheduler::NewJob {
                kind: JobKind::Cut,
                payload,
            })
            .unwrap()
    };

    let wait_state = |cx: &mut TestAppContext, id: JobId, expected: JobState| {
        for _ in 0..200 {
            cx.run_until_parked();
            if store.get(id).unwrap().job.state() == expected {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "job {id:?} did not reach {expected:?}, got {:?}",
            store.get(id).unwrap().job.state()
        );
    };

    let latest_error_toast = |window: &gpui_kit::Window, cx: &mut gpui_kit::App| -> u64 {
        vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
            .read(cx)
            .queue()
            .visible()
            .into_iter()
            .rev()
            .find(|(_, spec, _)| spec.level == vaio_core::feedback::Level::Error)
            .map(|(id, _, _)| id.0)
            .expect("expected a visible error toast")
    };

    // 1. Succeeded identical Precise export -> toast action opens "Already exported" modal.
    let ok_precise = submit_payload(true, "/tmp/re.mp4");
    gate.add_permits(1);
    wait_state(cx, ok_precise, JobState::Succeeded);

    *faults.kind.lock().unwrap() = Some(FailureKind::DurationMismatch);
    let fast_fail_1 = submit_payload(false, "/tmp/re.mp4");
    gate.add_permits(1);
    wait_state(cx, fast_fail_1, JobState::Failed);
    cx.run_until_parked();

    let count_before = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..50 {
        cx.run_until_parked();
        let opened = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("modal-title").is_some()
            })
            .unwrap();
        if opened {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(store.list().unwrap().len(), count_before);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("modal-title").label(),
            Some("Đoạn này đã xuất rồi")
        );
        window.click("export-again-open", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(*revealed.borrow(), vec![out_a.clone()]);
    assert_eq!(store.list().unwrap().len(), count_before);

    // 2. Clicking "Xuất thêm bản nữa" queues a new Precise job; a second click while it is
    //    Running/Queued does not queue another.
    let fast_fail_2 = submit_payload(false, "/tmp/re.mp4");
    gate.add_permits(1);
    wait_state(cx, fast_fail_2, JobState::Failed);
    cx.run_until_parked();
    let count_before_new = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..50 {
        cx.run_until_parked();
        let opened = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("export-again-new").is_some()
            })
            .unwrap();
        if opened {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    *faults.kind.lock().unwrap() = Some(FailureKind::Unknown);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("export-again-new", cx);
    })
    .unwrap();
    for _ in 0..100 {
        cx.run_until_parked();
        if store.list().unwrap().len() == count_before_new + 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let jobs = store.list().unwrap();
    assert_eq!(jobs.len(), count_before_new + 1);
    let busy_precise_id = jobs.last().unwrap().job.id();
    // Let busy_precise_id fail so we can test Busy and Retry cleanly next.
    gate.add_permits(1);
    wait_state(cx, busy_precise_id, JobState::Failed);

    // 3. While an identical Precise job is Running, toast click queues nothing and opens no modal.
    *faults.kind.lock().unwrap() = Some(FailureKind::DurationMismatch);
    let fast_fail_3 = submit_payload(false, "/tmp/re.mp4");
    gate.add_permits(1);
    wait_state(cx, fast_fail_3, JobState::Failed);
    cx.run_until_parked();
    *faults.kind.lock().unwrap() = Some(FailureKind::Unknown);
    let running_precise = submit_payload(true, "/tmp/re.mp4");
    for _ in 0..50 {
        cx.run_until_parked();
        if store.get(running_precise).unwrap().job.state() == JobState::Running {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let count_while_busy = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    for _ in 0..20 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(store.list().unwrap().len(), count_while_busy);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("modal-title").is_none());
    })
    .unwrap();

    // 4. Let running_precise fail, then a toast click retries that failed job id (no new job).
    gate.add_permits(1);
    wait_state(cx, running_precise, JobState::Failed);
    *faults.kind.lock().unwrap() = Some(FailureKind::DurationMismatch);
    let fast_fail_4 = submit_payload(false, "/tmp/re.mp4");
    gate.add_permits(1);
    wait_state(cx, fast_fail_4, JobState::Failed);
    *faults.kind.lock().unwrap() = None;
    cx.run_until_parked();
    let count_before_retry = store.list().unwrap().len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toast_id = latest_error_toast(window, cx);
        window.click(format!("toast-{toast_id}-action-1"), cx);
    })
    .unwrap();
    gate.add_permits(1);
    wait_state(cx, running_precise, JobState::Succeeded);
    assert_eq!(store.list().unwrap().len(), count_before_retry);
}

#[gpui_kit::test]
async fn failed_report_without_state_change_notifies_and_updates_already_failed_row(
    cx: &mut TestAppContext,
) {
    let ControlledHarness {
        handle,
        state,
        store,
        tx,
        dir,
        ..
    } = open_with_controlled_runner(cx, "failed-report-no-state-change");
    let payload = ExportJobPayload {
        source: PathBuf::from("/tmp/retry-fail.mp4"),
        segments: vec![(0, 1_000)],
        cut: CutMode::Fast,
        export: ExportMode::Separate,
        format: None,
        out_dir: dir,
        stem: "clip".into(),
        force_reencode: false,
    }
    .to_json()
    .unwrap();
    let id = store.insert(JobKind::Cut, &payload).unwrap();
    store.transition(id, JobState::Running, None).unwrap();
    store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("disk full"),
            Some(FailureKind::DiskFull),
        )
        .unwrap();

    // Normal failure: StateChanged + Failed across separate frames -> exactly 1 toast.
    tx.send(JobEvent::StateChanged(id, JobState::Failed))
        .unwrap();
    cx.run_until_parked();
    tx.send(JobEvent::Failed(
        id,
        FailureReport {
            message: "disk full".into(),
            kind: FailureKind::DiskFull,
            stage: FailureStage::Execution,
            duration: None,
            rejected_command: false,
        },
    ))
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let visible = vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
            .read(cx)
            .queue()
            .visible();
        assert_eq!(visible.len(), 1);
        assert_eq!(
            window.find("toast-message").label(),
            Some(tr(Language::Vietnamese, Text::ExportFailureDiskFull))
        );
        window.click("toast-1-close", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // A Failed report without StateChanged on the already-failed row notifies again and
    // updates the row's error and reason without leaking paths or raw error text.
    let raw_cleanup_error =
        "could not read export output folder /tmp/secret-out: permission denied";
    tx.send(JobEvent::Failed(
        id,
        FailureReport {
            message: raw_cleanup_error.into(),
            kind: FailureKind::NoPermission,
            stage: FailureStage::Finalization,
            duration: None,
            rejected_command: false,
        },
    ))
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toasts = vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
            .read(cx)
            .queue()
            .visible();
        assert_eq!(toasts.len(), 1);
        let toast_id = toasts[0].0 .0;
        let title = window.find("toast-title").label().unwrap().to_owned();
        let message = window.find("toast-message").label().unwrap().to_owned();
        assert_eq!(title, "Không thể xuất “retry-fail.mp4”");
        assert_eq!(
            message,
            tr(Language::Vietnamese, Text::ExportFailureNoPermission)
        );
        assert!(!title.contains("/tmp/secret-out") && !title.contains("permission denied"));
        assert!(!message.contains("/tmp/secret-out") && !message.contains("permission denied"));
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Chọn thư mục khác")
        );
        let row_label = window
            .find(format!("job-{}", id.0))
            .label()
            .unwrap()
            .to_owned();
        assert!(
            row_label.contains(tr(Language::Vietnamese, Text::ExportFailureNoPermission)),
            "{row_label}"
        );
        assert!(
            !row_label.contains("/tmp/secret-out") && !row_label.contains("permission denied"),
            "{row_label}"
        );
        assert_eq!(
            window.find(format!("job-retry-{}", id.0)).label(),
            Some("Thử lại")
        );
        let row = state.read(cx).jobs().iter().find(|r| r.id() == id).unwrap();
        assert_eq!(row.state(), Some(JobState::Failed));
        assert_eq!(row.failure_kind(), Some(FailureKind::NoPermission));
        assert_eq!(row.error(), Some(raw_cleanup_error));
        window.click(format!("toast-{toast_id}-close"), cx);
    })
    .unwrap();
    cx.run_until_parked();

    // Even Unknown replaces the old stored failure_kind rather than falling back to DiskFull.
    tx.send(JobEvent::Failed(
        id,
        FailureReport::unknown("temp file is locked".into()),
    ))
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toasts = vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
            .read(cx)
            .queue()
            .visible();
        assert_eq!(toasts.len(), 1);
        let toast_id = toasts[0].0 .0;
        assert_eq!(
            window.find("toast-message").label(),
            Some(tr(Language::Vietnamese, Text::ErrorGeneric))
        );
        assert_eq!(
            window.find(format!("toast-{toast_id}-action-1")).label(),
            Some("Thử lại")
        );
        let row = state.read(cx).jobs().iter().find(|r| r.id() == id).unwrap();
        assert_eq!(row.failure_kind(), Some(FailureKind::Unknown));
        assert_eq!(row.error(), Some("temp file is locked"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn failed_retry_from_row_toast_and_repeat_export_notify_and_stay_retryable(
    cx: &mut TestAppContext,
) {
    use vaio_core::domain::{
        media::{MediaInfo, VideoStream},
        segment::Segment,
        time::TimeMs,
    };
    use vaio_desktop::commands::export::{submit_export, ExportOptions, Submitted};

    let ControlledHarness {
        handle,
        state,
        store,
        scheduler,
        gate,
        faults,
        dir,
        ..
    } = open_with_controlled_runner(cx, "failed-retry-triggers");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let source = dir.join("clip.mp4");
    std::fs::write(&source, b"fake").unwrap();

    let options = ExportOptions::new(
        CutMode::Fast,
        ExportMode::Separate,
        OutputFormat::Source,
        out_dir,
        "clip".into(),
    );
    let info = MediaInfo {
        container: "mp4".into(),
        duration: TimeMs(5_000),
        file_size: None,
        bit_rate: None,
        video: Some(VideoStream {
            codec: "h264".into(),
            width: 320,
            height: 240,
            frame_rate: Some((30, 1)),
        }),
        audio: vec![],
        subtitles: Vec::new(),
    };
    let segments = vec![Segment::new(TimeMs(0), TimeMs(1_000))];

    // Initial export fails with DiskFull.
    *faults.kind.lock().unwrap() = Some(FailureKind::DiskFull);
    let Submitted::Queued(id) = submit_export(
        &scheduler,
        Some(store.as_ref()),
        &source,
        &info,
        &segments,
        &options,
        false,
    )
    .unwrap() else {
        panic!("expected queued job");
    };
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(id).unwrap().job.state() == JobState::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();

    let wait_toast_count = |cx: &mut TestAppContext, expected_kind: FailureKind| {
        for _ in 0..200 {
            cx.run_until_parked();
            let matched = cx
                .update_window(handle, |_, window, cx| {
                    window.render_frame(cx);
                    let toasts = vaio_desktop::ui::toast::ToastCenter::for_window(window, cx)
                        .read(cx)
                        .queue()
                        .visible();
                    let row_ok = state
                        .read(cx)
                        .jobs()
                        .iter()
                        .find(|r| r.id() == id)
                        .is_some_and(|r| r.failure_kind() == Some(expected_kind));
                    if toasts.len() == 1 && row_ok {
                        Some(toasts[0].0 .0)
                    } else {
                        None
                    }
                })
                .unwrap();
            if let Some(toast_id) = matched {
                return toast_id;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("expected toast and row update for {expected_kind:?}");
    };

    // Dismiss initial DiskFull toast.
    let first_toast = wait_toast_count(cx, FailureKind::DiskFull);
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("toast-{first_toast}-close"), cx);
    })
    .unwrap();
    cx.run_until_parked();

    // 1. "Try again" on the row fails in cleanup_temp (unreadable output folder -> NoPermission).
    let locked_path = dir.join("out-secret");
    *faults.cleanup_failure.lock().unwrap() = Some(RunFailure {
        kind: FailureKind::NoPermission,
        stage: FailureStage::Finalization,
        message: format!(
            "could not read export output folder {}: permission denied",
            locked_path.display()
        ),
        duration: None,
    });
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("job-retry-{}", id.0), cx);
    })
    .unwrap();
    let toast_from_row = wait_toast_count(cx, FailureKind::NoPermission);
    cx.update_window(handle, |_, window, cx| {
        let msg = window.find("toast-message").label().unwrap().to_owned();
        assert_eq!(
            msg,
            tr(Language::Vietnamese, Text::ExportFailureNoPermission)
        );
        assert!(!msg.contains("out-secret") && !msg.contains("permission denied"));
        let row_label = window
            .find(format!("job-{}", id.0))
            .label()
            .unwrap()
            .to_owned();
        assert!(row_label.contains(tr(Language::Vietnamese, Text::ExportFailureNoPermission)));
        assert!(!row_label.contains("out-secret") && !row_label.contains("permission denied"));
        assert!(window.find(format!("job-retry-{}", id.0)).visible());
        window.click(format!("toast-{toast_from_row}-close"), cx);
    })
    .unwrap();
    cx.run_until_parked();

    // 2. Repeated Export press (RepeatAction::Retry) fails in cleanup_temp with Unknown (offers Retry on toast).
    *faults.cleanup_failure.lock().unwrap() = Some(RunFailure::new(
        FailureKind::Unknown,
        "temp file is locked".into(),
    ));
    let Submitted::Queued(retried_id) = submit_export(
        &scheduler,
        Some(store.as_ref()),
        &source,
        &info,
        &segments,
        &options,
        false,
    )
    .unwrap() else {
        panic!("expected retry of existing failed job");
    };
    assert_eq!(retried_id, id);
    let toast_from_export = wait_toast_count(cx, FailureKind::Unknown);
    cx.update_window(handle, |_, window, _cx| {
        assert_eq!(
            window.find("toast-message").label(),
            Some(tr(Language::Vietnamese, Text::ErrorGeneric))
        );
        assert_eq!(
            window
                .find(format!("toast-{toast_from_export}-action-1"))
                .label(),
            Some("Thử lại")
        );
    })
    .unwrap();

    // 3. Toast's Retry button fails in cleanup_temp with NoPermission again -> new toast + row update.
    *faults.cleanup_failure.lock().unwrap() = Some(RunFailure {
        kind: FailureKind::NoPermission,
        stage: FailureStage::Finalization,
        message: "could not read export output folder".into(),
        duration: None,
    });
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("toast-{toast_from_export}-action-1"), cx);
    })
    .unwrap();
    let _toast_from_toast = wait_toast_count(cx, FailureKind::NoPermission);

    // 4. Clearing cleanup failure lets the job stay retryable and succeed without duplicates.
    *faults.cleanup_failure.lock().unwrap() = None;
    *faults.kind.lock().unwrap() = None;
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("job-retry-{}", id.0), cx);
    })
    .unwrap();
    gate.add_permits(1);
    for _ in 0..200 {
        cx.run_until_parked();
        if store.get(id).unwrap().job.state() == JobState::Succeeded {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(store.get(id).unwrap().job.state(), JobState::Succeeded);
    assert_eq!(store.list().unwrap().len(), 1);
}

#[tokio::test]
async fn rejected_command_failed_event_does_not_overwrite_latest_failure() {
    use vaio_core::{
        domain::job::{DurationEvidence, FailureStage},
        ports::events::FailureReport,
        services::job_scheduler::NewJob,
    };

    let dir = directory("rejected-command-diagnostics");
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let gate = Arc::new(Semaphore::new(0));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let scheduler = JobScheduler::new(
        store.clone(),
        Arc::new(ControlledRunner {
            gate,
            faults: Arc::new(ControlledFaults::default()),
        }),
        EventSender(tx),
        Limits {
            downloads: 0,
            encodes: 0,
        },
    );
    let (_state_tx, state_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, state_rx)
        .with_job_store(store.clone());

    let failed_id = store
        .insert(JobKind::Cut, &export_payload_json("/tmp/failed.mp4"))
        .unwrap();
    store
        .transition(failed_id, JobState::Running, None)
        .unwrap();
    store
        .transition_with_failure_kind(
            failed_id,
            JobState::Failed,
            Some("export duration differs from expected"),
            Some(FailureKind::DurationMismatch),
        )
        .unwrap();
    let evidence = DurationEvidence {
        expected_ms: 15_000,
        measured_ms: 16_074,
        lower_ms: 14_866,
        upper_ms: 15_133,
    };
    state.apply_event(JobEvent::StateChanged(failed_id, JobState::Failed));
    state.apply_event(JobEvent::Failed(
        failed_id,
        FailureReport {
            message: "export duration differs from expected".into(),
            kind: FailureKind::DurationMismatch,
            stage: FailureStage::Verification,
            duration: Some(evidence),
            rejected_command: false,
        },
    ));

    let queued_id = scheduler
        .submit(NewJob {
            kind: JobKind::Cut,
            payload: export_payload_json("/tmp/queued.mp4"),
        })
        .unwrap();
    // Retry on a Queued row and Cancel on a Failed row are both rejected commands.
    scheduler.retry(queued_id);
    scheduler.cancel(failed_id);

    let mut failed_events = 0;
    while failed_events < 2 {
        let event = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event, JobEvent::Failed(_, _)) {
            failed_events += 1;
        }
        state.apply_event(event);
    }

    let latest = state.latest_failure().unwrap();
    assert_eq!(latest.kind, FailureKind::DurationMismatch);
    assert_eq!(latest.stage, FailureStage::Verification);
    assert_eq!(latest.duration, Some(evidence));
    let queued_row = state
        .jobs()
        .iter()
        .find(|row| row.id() == queued_id)
        .unwrap();
    assert_eq!(queued_row.state(), Some(JobState::Queued));
    assert_eq!(queued_row.failure(), None);
}

#[tokio::test]
async fn unknown_export_failure_on_failed_job_is_still_recorded() {
    use vaio_core::{domain::job::FailureStage, ports::events::FailureReport};

    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, rx);

    state.apply_event(JobEvent::StateChanged(JobId(203), JobState::Failed));
    state.apply_event(JobEvent::Failed(
        JobId(203),
        FailureReport {
            message: "verification failed".into(),
            kind: FailureKind::DurationMismatch,
            stage: FailureStage::Verification,
            duration: None,
            rejected_command: false,
        },
    ));

    state.apply_event(JobEvent::StateChanged(JobId(204), JobState::Failed));
    state.apply_event(JobEvent::Failed(
        JobId(204),
        FailureReport::unknown("unexpected export error".into()),
    ));

    let latest = state.latest_failure().unwrap();
    assert_eq!(latest.kind, FailureKind::Unknown);
    assert_eq!(latest.stage, FailureStage::Unknown);
    assert_eq!(latest.duration, None);
}

struct FailingClosingWriteStore {
    inner: Arc<SqliteJobStore>,
    fail_closing: AtomicBool,
}

impl JobStore for FailingClosingWriteStore {
    fn insert(&self, kind: JobKind, payload: &str) -> Result<JobId, vaio_core::ports::StoreError> {
        self.inner.insert(kind, payload)
    }
    fn get(&self, id: JobId) -> Result<StoredJob, vaio_core::ports::StoreError> {
        self.inner.get(id)
    }
    fn list(&self) -> Result<Vec<StoredJob>, vaio_core::ports::StoreError> {
        self.inner.list()
    }
    fn transition_with_failure_kind(
        &self,
        id: JobId,
        to: JobState,
        error: Option<&str>,
        failure_kind: Option<FailureKind>,
    ) -> Result<(), vaio_core::ports::StoreError> {
        if self.fail_closing.load(Ordering::SeqCst)
            && matches!(
                to,
                JobState::Succeeded | JobState::Failed | JobState::Cancelled
            )
        {
            return Err(vaio_core::ports::StoreError::Backend(
                "closing write failed".into(),
            ));
        }
        self.inner
            .transition_with_failure_kind(id, to, error, failure_kind)
    }
    fn recover_interrupted(&self) -> Result<Vec<JobId>, vaio_core::ports::StoreError> {
        self.inner.recover_interrupted()
    }
    fn claim_next(&self) -> Result<Option<StoredJob>, vaio_core::ports::StoreError> {
        self.inner.claim_next()
    }
    fn list_by_state(
        &self,
        state: JobState,
    ) -> Result<Vec<StoredJob>, vaio_core::ports::StoreError> {
        self.inner.list_by_state(state)
    }
}

#[tokio::test]
async fn schedule_store_write_failure_on_running_job_reaches_support_text() {
    use vaio_desktop::diagnostics::{diagnostics_text, Diagnostics};

    let dir = directory("schedule-closing-write-fail");
    let inner = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let store = Arc::new(FailingClosingWriteStore {
        inner,
        fail_closing: AtomicBool::new(false),
    });
    let gate = Arc::new(Semaphore::new(0));
    let faults = Arc::new(ControlledFaults::default());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let scheduler = JobScheduler::new(
        store.clone(),
        Arc::new(ControlledRunner {
            gate: gate.clone(),
            faults,
        }),
        EventSender(tx),
        Limits {
            downloads: 1,
            encodes: 1,
        },
    );
    let (_state_tx, state_rx) = mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, state_rx)
        .with_job_store(store.clone());

    let id = scheduler
        .submit(vaio_core::services::job_scheduler::NewJob {
            kind: JobKind::Cut,
            payload: export_payload_json("/tmp/running.mp4"),
        })
        .unwrap();

    // Wait until the job is Running and apply those events so the row is Running.
    loop {
        let event = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let is_running =
            matches!(event, JobEvent::StateChanged(eid, JobState::Running) if eid == id);
        state.apply_event(event);
        if is_running {
            break;
        }
    }

    // Also place a prior failure first so we prove the closing write failure overwrites it.
    let prior_id = JobId(999);
    state.apply_event(JobEvent::StateChanged(prior_id, JobState::Failed));
    state.apply_event(JobEvent::Failed(
        prior_id,
        vaio_core::ports::events::FailureReport {
            message: "prior".into(),
            kind: FailureKind::DurationMismatch,
            stage: vaio_core::domain::job::FailureStage::Verification,
            duration: None,
            rejected_command: false,
        },
    ));

    store.fail_closing.store(true, Ordering::SeqCst);
    gate.add_permits(1);

    loop {
        let event = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let is_failed = matches!(event, JobEvent::Failed(eid, _) if eid == id);
        state.apply_event(event);
        if is_failed {
            break;
        }
    }

    let row = state.jobs().iter().find(|row| row.id() == id).unwrap();
    assert_eq!(row.state(), Some(JobState::Running));
    assert!(
        row.failure().is_some(),
        "real schedule() failure must be kept on Running row"
    );
    let text = diagnostics_text(&Diagnostics {
        version: "0.5.1",
        os: "macos",
        os_version: None,
        arch: "aarch64",
        source: None,
        audio: None,
        failure: state.latest_failure(),
    });
    assert!(text.contains("stage: unknown\nreason: unknown\n"), "{text}");
}

#[test]
fn a_failed_retry_is_not_reported_until_its_failure_event_arrives() {
    let dir = directory("retry-report-pending");
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let gate = Arc::new(Semaphore::new(1));
    let faults = Arc::new(ControlledFaults::default());
    *faults.kind.lock().unwrap() = Some(FailureKind::DiskFull);
    *faults.cleanup_failure.lock().unwrap() =
        Some(RunFailure::new(FailureKind::Unknown, "locked".into()));
    let (tx, rx) = mpsc::unbounded_channel();
    let _guard = runtime().enter();
    let scheduler = Arc::new(JobScheduler::new(
        store.clone(),
        Arc::new(ControlledRunner { gate, faults }),
        EventSender(tx),
        Limits {
            downloads: 1,
            encodes: 1,
        },
    ));
    let mut state = AppState::new(
        runtime().handle().clone(),
        None,
        mpsc::unbounded_channel().1,
    )
    .with_scheduler(scheduler.clone())
    .with_job_store(store.clone());
    let id = scheduler
        .submit(NewJob {
            kind: JobKind::Cut,
            payload: "{}".into(),
        })
        .unwrap();
    let wait = |done: &dyn Fn() -> bool| {
        for _ in 0..500 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out");
    };
    wait(&|| store.get(id).unwrap().job.state() == JobState::Failed);
    state.apply_event(JobEvent::StateChanged(id, JobState::Failed));
    let mut rx = rx;
    while rx.try_recv().is_ok() {}
    assert!(!state.retry_report_pending(id));
    scheduler.retry(id);
    wait(&|| scheduler.retry_failure_count(id) == 1 && scheduler.retrying().is_empty());
    assert!(state.retry_report_pending(id));
    let mut event = None;
    for _ in 0..500 {
        if let Ok(next) = rx.try_recv() {
            event = Some(next);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    state.apply_event(event.expect("no failure event"));
    assert!(!state.retry_report_pending(id));
}
