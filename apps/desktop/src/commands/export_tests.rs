use super::*;
use vaio_core::domain::{
    media::{MediaInfo, VideoStream},
    time::TimeMs,
};

fn sample_info() -> MediaInfo {
    MediaInfo {
        duration: TimeMs(30_000),
        container: "matroska,webm".into(),
        file_size: None,
        bit_rate: None,
        video: Some(VideoStream {
            codec: "h264".into(),
            width: 320,
            height: 240,
            frame_rate: None,
        }),
        audio: vec![],
    }
}

#[test]
fn fast_merge_mkv_into_own_folder_with_same_stem_is_allowed() {
    let dir = std::env::temp_dir().join("vaio-export-cmd-test");
    let mkv = dir.join("clip.mkv");
    let rows = [Segment::new(TimeMs(6_000), TimeMs(10_000))];
    let options = ExportOptions::new(
        CutMode::Fast,
        ExportMode::Merged,
        OutputFormat::Source,
        dir.clone(),
        "clip".into(),
    );
    assert!(plan_export_job(&mkv, &sample_info(), &rows, &options).is_ok());

    let mp4 = dir.join("clip.mp4");
    let err = plan_export_job(&mp4, &sample_info(), &rows, &options)
        .err()
        .expect("same-name mp4 into own folder must still be refused");
    assert_eq!(err, ExportCommandError::Plan(PlanError::OutputEqualsSource));
}

#[test]
fn reexport_changes_only_what_was_asked() {
    // Absolute on every platform: "/a" is not on Windows.
    let dir = std::env::temp_dir().join("vaio-reexport-test");
    let old = ExportJobPayload {
        source: dir.join("video.mkv"),
        segments: vec![(6_000, 10_000)],
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: Some(OutputFormat::Source),
        out_dir: dir.clone(),
        stem: "result".into(),
    };
    let precise = reexport_payload(&old, Reexport::Precise);
    assert_eq!(precise.cut, CutMode::Precise);
    assert_eq!(precise.format, Some(OutputFormat::Mp4));
    assert_eq!(precise.source, old.source);
    assert_eq!(precise.segments, old.segments);
    assert_eq!(precise.export, old.export);
    assert_eq!(precise.out_dir, old.out_dir);
    assert_eq!(precise.stem, old.stem);
    let plan = plan_export(
        &ExportRequest {
            info: &sample_info(),
            source: &precise.source,
            segments: &[Segment::new(TimeMs(6_000), TimeMs(10_000))],
            cut: precise.cut,
            export: precise.export,
            format: precise.output_format(),
            out_dir: &precise.out_dir,
            stem: &precise.stem,
            precise_encoder: H264Encoder::OpenH264,
            reencode: &[],
            job_id: None,
        },
        &|_| false,
    )
    .unwrap();
    assert_eq!(plan.outputs, vec![dir.join("result.mp4")]);

    let moved = reexport_payload(&old, Reexport::Folder("/b".into()));
    assert_eq!(moved.out_dir, Path::new("/b"));
    assert_eq!(moved.source, old.source);
    assert_eq!(moved.cut, old.cut);
    assert_eq!(moved.segments, old.segments);
    assert_eq!(moved.export, old.export);
    assert_eq!(moved.stem, old.stem);
}

#[test]
fn submit_reexport_reads_stored_payload_and_queues_new_job() {
    use std::sync::Arc;
    use vaio_core::{
        ports::{events::EventSender, JobStore},
        services::job_scheduler::{JobScheduler, Limits},
    };
    use vaio_media::{
        export_runner::{ExportJobPayload, FfmpegExportRunner},
        ffmpeg::FfmpegPaths,
    };
    use vaio_storage::{Database, SqliteJobStore};

    let dir = std::env::temp_dir().join(format!("vaio-reexport-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let initial_out = dir.join("out-a");
    let chosen_out = dir.join("out-b");
    std::fs::create_dir_all(&initial_out).unwrap();
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let old = ExportJobPayload {
        source: dir.join("video.mkv"),
        segments: vec![(6_000, 10_000)],
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: None,
        out_dir: initial_out.clone(),
        stem: "result".into(),
    };
    let old_id = store
        .insert(JobKind::Merge, &old.to_json().unwrap())
        .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let scheduler = JobScheduler::new(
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
    );

    let Submitted::Queued(precise_id) =
        submit_reexport(&scheduler, store.as_ref(), old_id, Reexport::Precise, false).unwrap()
    else {
        panic!("expected new precise job");
    };
    assert_ne!(precise_id, old_id);
    let stored_precise = store.get(precise_id).unwrap();
    assert_eq!(stored_precise.job.kind(), JobKind::Merge);
    let decoded_precise = ExportJobPayload::from_json(&stored_precise.payload).unwrap();
    assert_eq!(decoded_precise.cut, CutMode::Precise);
    assert_eq!(decoded_precise.out_dir, initial_out);

    let Submitted::Queued(folder_id) = submit_reexport(
        &scheduler,
        store.as_ref(),
        old_id,
        Reexport::Folder(chosen_out.clone()),
        false,
    )
    .unwrap() else {
        panic!("expected new folder job");
    };
    assert_ne!(folder_id, old_id);
    let decoded_folder =
        ExportJobPayload::from_json(&store.get(folder_id).unwrap().payload).unwrap();
    assert_eq!(decoded_folder.cut, CutMode::Fast);
    assert_eq!(decoded_folder.out_dir, chosen_out);
    assert!(chosen_out.is_dir());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn submit_reexport_skips_duplicate_and_retries_failed_job() {
    use std::sync::Arc;
    use vaio_core::{
        domain::job::JobState,
        ports::{events::EventSender, JobStore},
        services::job_scheduler::{JobScheduler, Limits},
    };
    use vaio_media::{
        export_runner::{ExportJobPayload, FfmpegExportRunner},
        ffmpeg::FfmpegPaths,
    };
    use vaio_storage::{Database, SqliteJobStore};

    let dir = std::env::temp_dir().join(format!("vaio-reexport-dup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let initial_out = dir.join("out-a");
    let skipped_out = dir.join("out-missing");
    let finished_out = dir.join("out-finished");
    std::fs::create_dir_all(&initial_out).unwrap();
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let old = ExportJobPayload {
        source: dir.join("video.mkv"),
        segments: vec![(6_000, 10_000)],
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: None,
        out_dir: initial_out,
        stem: "result".into(),
    };
    let old_id = store
        .insert(JobKind::Merge, &old.to_json().unwrap())
        .unwrap();
    store.transition(old_id, JobState::Running, None).unwrap();
    store
        .transition(old_id, JobState::Failed, Some("failed"))
        .unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let scheduler = JobScheduler::new(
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
    );

    // First Precise re-export queues job 2.
    assert!(matches!(
        submit_reexport(&scheduler, store.as_ref(), old_id, Reexport::Precise, false).unwrap(),
        Submitted::Queued(_)
    ));
    assert_eq!(store.list().unwrap().len(), 2);

    // Second Precise re-export while job 2 is Queued must queue nothing.
    assert_eq!(
        submit_reexport(&scheduler, store.as_ref(), old_id, Reexport::Precise, false).unwrap(),
        Submitted::Busy
    );
    assert_eq!(store.list().unwrap().len(), 2);

    // When a matching Folder job already exists as Failed, re-export retries it and creates no
    // new row or missing folder.
    let mut folder_payload = old.clone();
    folder_payload.out_dir = skipped_out.clone();
    let failed_folder_id = store
        .insert(JobKind::Merge, &folder_payload.to_json().unwrap())
        .unwrap();
    store
        .transition(failed_folder_id, JobState::Running, None)
        .unwrap();
    store
        .transition(failed_folder_id, JobState::Failed, Some("failed"))
        .unwrap();
    assert_eq!(
        submit_reexport(
            &scheduler,
            store.as_ref(),
            old_id,
            Reexport::Folder(skipped_out.clone()),
            false,
        )
        .unwrap(),
        Submitted::Queued(failed_folder_id)
    );
    assert_eq!(store.list().unwrap().len(), 3);
    assert!(!skipped_out.exists());

    // While a retry is pending in the scheduler, repeating the same re-export returns Busy.
    assert_eq!(
        submit_reexport(
            &scheduler,
            store.as_ref(),
            old_id,
            Reexport::Folder(skipped_out),
            false,
        )
        .unwrap(),
        Submitted::Busy
    );
    assert_eq!(store.list().unwrap().len(), 3);

    // A finished identical export returns Exported when !again, and queues a new job when again.
    let mut finished_payload = old.clone();
    finished_payload.out_dir = finished_out.clone();
    let finished_id = store
        .insert(JobKind::Merge, &finished_payload.to_json().unwrap())
        .unwrap();
    store
        .transition(finished_id, JobState::Running, None)
        .unwrap();
    store
        .transition(finished_id, JobState::Succeeded, None)
        .unwrap();
    assert_eq!(
        submit_reexport(
            &scheduler,
            store.as_ref(),
            old_id,
            Reexport::Folder(finished_out.clone()),
            false,
        )
        .unwrap(),
        Submitted::Exported {
            folder: finished_out.clone()
        }
    );
    assert_eq!(store.list().unwrap().len(), 4);

    let Submitted::Queued(again_id) = submit_reexport(
        &scheduler,
        store.as_ref(),
        old_id,
        Reexport::Folder(finished_out.clone()),
        true,
    )
    .unwrap() else {
        panic!("expected new job when again = true");
    };
    assert_ne!(again_id, finished_id);
    assert_eq!(store.list().unwrap().len(), 5);
    assert!(finished_out.is_dir());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn submit_reexport_to_numbered_folder_queues_new_job() {
    use std::sync::Arc;
    use vaio_core::{
        domain::job::JobState, ports::events::EventSender, services::job_scheduler::Limits,
    };
    use vaio_media::{export_runner::FfmpegExportRunner, ffmpeg::FfmpegPaths};
    use vaio_storage::{Database, SqliteJobStore};

    let dir = std::env::temp_dir().join(format!("vaio-reexport-numbered-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(SqliteJobStore::new(
        Database::open(&dir.join("jobs.db")).unwrap(),
    ));
    let old = ExportJobPayload {
        source: dir.join("video.mkv"),
        segments: vec![(6_000, 10_000)],
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: None,
        out_dir: dir.join("video-export"),
        stem: "result".into(),
    };
    let old_id = store
        .insert(JobKind::Merge, &old.to_json().unwrap())
        .unwrap();
    store.transition(old_id, JobState::Running, None).unwrap();
    store
        .transition(old_id, JobState::Failed, Some("failed"))
        .unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let runner = Arc::new(FfmpegExportRunner::new(
        store.clone(),
        FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        },
    ));
    let scheduler = JobScheduler::new(
        store.clone(),
        runner,
        EventSender(tx),
        Limits {
            downloads: 0,
            encodes: 0,
        },
    );

    let chosen = dir.join("video-export (2)");
    let Submitted::Queued(new_id) = submit_reexport(
        &scheduler,
        store.as_ref(),
        old_id,
        Reexport::Folder(chosen.clone()),
        false,
    )
    .unwrap() else {
        panic!("expected a queued export");
    };
    assert_ne!(new_id, old_id);
    let payload = ExportJobPayload::from_json(&store.get(new_id).unwrap().payload).unwrap();
    assert_eq!(payload.out_dir, chosen);
    assert!(chosen.is_dir());
}
