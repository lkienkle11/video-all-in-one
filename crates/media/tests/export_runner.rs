use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, OutputFormat},
        job::{FailureKind, Job, JobId, JobKind, JobState},
    },
    ports::{export_runner::ExportRunner, JobStore, StoreError, StoredJob},
};
use vaio_media::{
    export_runner::{ExportJobPayload, FfmpegExportRunner, ToolPathsCell},
    ffmpeg::FfmpegPaths,
    ffprobe::{ffprobe_args, parse_ffprobe_json},
};

// Only payload lookup is used by the adapter; persistence/recovery is tested in desktop.
struct Stored(StoredJob);
impl JobStore for Stored {
    fn get(&self, id: JobId) -> Result<StoredJob, StoreError> {
        if id == self.0.job.id() {
            Ok(self.0.clone())
        } else {
            Err(StoreError::NotFound(id))
        }
    }
    fn insert(&self, _: JobKind, _: &str) -> Result<JobId, StoreError> {
        unreachable!()
    }
    fn list(&self) -> Result<Vec<StoredJob>, StoreError> {
        unreachable!()
    }
    fn transition_with_failure_kind(
        &self,
        _: JobId,
        _: JobState,
        _: Option<&str>,
        _: Option<FailureKind>,
    ) -> Result<(), StoreError> {
        unreachable!()
    }
    fn recover_interrupted(&self) -> Result<Vec<JobId>, StoreError> {
        unreachable!()
    }
    fn claim_next(&self) -> Result<Option<StoredJob>, StoreError> {
        unreachable!()
    }
    fn list_by_state(&self, _: JobState) -> Result<Vec<StoredJob>, StoreError> {
        unreachable!()
    }
}
#[cfg(unix)]
/// Shell lines for an FFmpeg wrapper: the stream copy of the 4-7 s cut runs to 8 s, so it fails
/// verification whatever this FFmpeg's own rounding is.
const OVERSHOOT_SECOND_COPY: &str = r#"case "$*" in *"-ss 4.000 -to 7.000"*"-c copy"*)
  for a do shift; [ "$a" = 7.000 ] && a=8.000; set -- "$@" "$a"; done ;;
esac"#;

fn runner(payload: String) -> (FfmpegExportRunner, Job) {
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload,
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    (FfmpegExportRunner::new(store, tools()), job)
}
fn tools() -> FfmpegPaths {
    FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    }
}

mod export_runner {
    use super::*;
    use std::io::{Error, ErrorKind};
    use vaio_media::export_runner::classify_io_error;

    #[test]
    fn permission_denied_io_error_is_no_permission() {
        assert_eq!(
            classify_io_error(&Error::from(ErrorKind::PermissionDenied)),
            FailureKind::NoPermission
        );
    }

    #[test]
    fn disk_full_io_error_is_disk_full() {
        assert_eq!(
            classify_io_error(&Error::from(ErrorKind::StorageFull)),
            FailureKind::DiskFull
        );
    }

    #[tokio::test]
    async fn missing_source_is_source_missing() {
        let fixture = Fixture::new();
        let mut payload = fixture.payload(CutMode::Fast, ExportMode::Separate, "missing");
        payload.source = fixture.dir.join("missing.mp4");
        let (runner, job) = runner(payload.to_json().unwrap());
        let failure = runner
            .run(
                &job,
                &mut |_| panic!("missing source made progress"),
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(failure.kind(), FailureKind::SourceMissing);
    }

    #[test]
    fn unrecognized_error_is_unknown() {
        assert_eq!(
            classify_io_error(&Error::from(ErrorKind::BrokenPipe)),
            FailureKind::Unknown
        );
    }
}

struct Fixture {
    dir: PathBuf,
    source: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-runner-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let source = dir.join("source é 日本.mp4");
        let result = Command::new(tools().ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:rate=25",
                "-t",
                "8",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-g",
                "25",
                "-sc_threshold",
                "0",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Self { dir, source }
    }
    fn long_gop(ext: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-runner-gop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let source = dir.join(format!("source-gop.{ext}"));
        let result = Command::new(tools().ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:rate=30000/1001",
                "-t",
                "45",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-g",
                "150",
                "-sc_threshold",
                "0",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Self { dir, source }
    }
    fn payload(&self, cut: CutMode, export: ExportMode, stem: &str) -> ExportJobPayload {
        ExportJobPayload {
            source: self.source.clone(),
            segments: vec![(6_000, 9_000), (2_000, 3_000), (1_000, 2_000)],
            cut,
            export,
            format: None,
            out_dir: self.dir.clone(),
            stem: stem.into(),
            force_reencode: false,
        }
    }
}
#[cfg(unix)]
impl Fixture {
    fn remuxed_to_mp4(mut self) -> Self {
        let mp4 = self.dir.join("remuxed.mp4");
        let result = Command::new(tools().ffmpeg)
            .args(["-v", "error", "-nostdin", "-n", "-i"])
            .arg(&self.source)
            .args(["-c", "copy"])
            .arg(&mp4)
            .output()
            .unwrap();
        assert!(result.status.success());
        self.source = mp4;
        self
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn probe_info(path: &Path) -> vaio_core::domain::media::MediaInfo {
    let output = Command::new(tools().ffprobe)
        .args(ffprobe_args(path).unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    parse_ffprobe_json(std::str::from_utf8(&output.stdout).unwrap()).unwrap()
}
fn duration(path: &Path) -> u64 {
    probe_info(path).duration.0
}

#[tokio::test]
async fn runner_exports_a_generated_fixture_end_to_end() {
    let f = Fixture::new();
    let original = fs::read(&f.source).unwrap();
    for (index, (cut, mode)) in [
        (CutMode::Precise, ExportMode::Merged),
        (CutMode::Fast, ExportMode::Separate),
        (CutMode::Fast, ExportMode::Merged),
        (CutMode::Precise, ExportMode::Separate),
    ]
    .into_iter()
    .enumerate()
    {
        let stem = format!("export-{index}");
        let (runner, job) = runner(f.payload(cut, mode, &stem).to_json().unwrap());
        let mut progress = Vec::new();
        let outputs = runner
            .run(&job, &mut |p| progress.push(p), CancellationToken::new())
            .await
            .unwrap();
        let expected = match mode {
            ExportMode::Merged => vec![f.dir.join(format!("{stem}.mp4"))],
            ExportMode::Separate => vec![
                f.dir.join(format!("{stem}-01.mp4")),
                f.dir.join(format!("{stem}-02.mp4")),
            ],
        };
        assert_eq!(outputs, expected);
        for path in &outputs {
            let expected_ms = if mode == ExportMode::Merged {
                4_000
            } else {
                2_000
            };
            assert!(duration(path).abs_diff(expected_ms) <= 140);
        }
        assert_eq!(progress.last(), Some(&1.0));
        assert!(progress
            .iter()
            .all(|p| p.is_finite() && (0.0..=1.0).contains(p)));
        assert!(progress.windows(2).all(|p| p[0] <= p[1]));
        runner.cleanup_temp(&job).unwrap();
        assert!(outputs.iter().all(|p| p.exists()));
    }
    assert_eq!(fs::read(&f.source).unwrap(), original);
    assert!(fs::read_dir(&f.dir).unwrap().all(|p| {
        let p = p.unwrap().path();
        p == f.source || p.extension().unwrap() == "mp4" && !p.to_string_lossy().contains("partial")
    }));
}

#[tokio::test]
async fn bad_payload_is_a_readable_failure() {
    for payload in ["not JSON", r#"{"segments":[]}"#] {
        let (runner, job) = runner(payload.into());
        let failure = runner
            .run(
                &job,
                &mut |_| panic!("bad payload made progress"),
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(failure.detail().contains("export job payload"), "{failure}");
    }
}

#[test]
fn cleanup_removes_only_recomputed_temps_and_preserves_source_and_outputs() {
    let f = Fixture::new();
    let original = fs::read(&f.source).unwrap();
    let completed = f.dir.join("completed.mp4");
    fs::write(&completed, b"completed user output").unwrap();
    for mode in [ExportMode::Merged, ExportMode::Separate] {
        let payload = f.payload(CutMode::Precise, mode, "crash");
        let names = match mode {
            ExportMode::Merged => vec![
                "crash.vaio-job17.partial.mp4",
                "crash.vaio-job17.piece-01.partial.mp4",
                "crash.vaio-job17.piece-02.partial.mp4",
                "crash.vaio-job17.concat.txt",
            ],
            ExportMode::Separate => vec![
                "crash-01.vaio-job17.partial.mp4",
                "crash-02.vaio-job17.partial.mp4",
            ],
        };
        for name in &names {
            fs::write(f.dir.join(name), b"interrupted").unwrap();
        }
        let unrelated = f.dir.join("other.partial.mp4");
        fs::write(&unrelated, b"another job").unwrap();
        let (runner, job) = runner(payload.to_json().unwrap());
        runner.cleanup_temp(&job).unwrap();
        runner.cleanup_temp(&job).unwrap();
        assert!(names.iter().all(|name| !f.dir.join(name).exists()));
        assert_eq!(fs::read(&unrelated).unwrap(), b"another job");
    }
    assert_eq!(fs::read(&f.source).unwrap(), original);
    assert_eq!(fs::read(completed).unwrap(), b"completed user output");
}

#[tokio::test]
async fn a_tool_path_change_is_used_without_rebuilding_the_runner() {
    let f = Fixture::new();
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: f
            .payload(CutMode::Fast, ExportMode::Merged, "late")
            .to_json()
            .unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let cell = ToolPathsCell::new(FfmpegPaths {
        ffmpeg: PathBuf::new(),
        ffprobe: PathBuf::new(),
    });
    let runner = FfmpegExportRunner::with_shared_tools(store, cell.clone());

    let failed = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await;
    assert!(failed.is_err(), "empty tool paths cannot run");
    runner.cleanup_temp(&job).unwrap();

    cell.set(tools());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outputs, vec![f.dir.join("late.mp4")]);
    runner.cleanup_temp(&job).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn precise_export_fails_with_a_plain_reason_when_the_ffmpeg_has_no_h264_encoder() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let fake = f.dir.join("fake-ffmpeg");
    fs::write(
        &fake,
        "#!/bin/sh\nprintf 'Encoders:\\n ------\\n A....D aac   AAC\\n V....D mpeg4   MPEG-4 part 2\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: f
            .payload(CutMode::Precise, ExportMode::Separate, "none")
            .to_json()
            .unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let real = tools();
    let runner = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: fake,
            ffprobe: real.ffprobe,
        },
    );
    let failure = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(failure.detail(), "this FFmpeg has no H.264 encoder");
}

#[tokio::test]
async fn queued_job_whose_folder_was_deleted_recreates_it_before_starting() {
    let f = Fixture::new();
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "recreated");
    payload.out_dir = f.dir.join("deleted-later");
    fs::create_dir(&payload.out_dir).unwrap();
    let (runner, job) = runner(payload.to_json().unwrap());
    fs::remove_dir(&payload.out_dir).unwrap();
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outputs, vec![payload.out_dir.join("recreated.mp4")]);
    assert!(outputs[0].exists());
}

#[cfg(unix)]
#[tokio::test]
async fn queued_job_whose_folder_became_read_only_fails_with_no_permission() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "locked");
    payload.out_dir = f.dir.join("locked-later");
    fs::create_dir(&payload.out_dir).unwrap();
    let (runner, job) = runner(payload.to_json().unwrap());
    fs::set_permissions(&payload.out_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let result = runner
        .run(
            &job,
            &mut |_| panic!("a locked folder made progress"),
            CancellationToken::new(),
        )
        .await;
    fs::set_permissions(&payload.out_dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result.unwrap_err().kind(), FailureKind::NoPermission);
}

#[test]
fn cleanup_removes_reencoded_partials() {
    let f = Fixture::long_gop("mkv");
    let original = fs::read(&f.source).unwrap();
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "crash");
    payload.segments = vec![(6_000, 21_000), (30_000, 40_000)];
    let temp_names = [
        "crash.vaio-job17.partial.mp4",
        "crash.vaio-job17.piece-01.partial.mp4",
        "crash.vaio-job17.piece-02.partial.mp4",
        "crash.vaio-job17.concat.txt",
    ];
    for name in &temp_names {
        fs::write(f.dir.join(name), b"interrupted").unwrap();
    }
    let (runner, job) = runner(payload.to_json().unwrap());
    runner.cleanup_temp(&job).unwrap();
    for name in &temp_names {
        assert!(
            !f.dir.join(name).exists(),
            "{name} should have been removed"
        );
    }
    assert_eq!(fs::read(&f.source).unwrap(), original);
}

#[tokio::test]
async fn fast_separate_off_keyframe_has_requested_length() {
    let f = Fixture::long_gop("mp4");
    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "sep");
    payload.segments = vec![(6_000, 21_000), (30_000, 40_000)];
    let (runner, job) = runner(payload.to_json().unwrap());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        outputs,
        vec![f.dir.join("sep-01.mp4"), f.dir.join("sep-02.mp4")]
    );
    assert!(
        duration(&outputs[0]).abs_diff(15_000) <= 134,
        "first cut duration {}ms",
        duration(&outputs[0])
    );
    assert!(
        duration(&outputs[1]).abs_diff(10_000) <= 134,
        "second cut duration {}ms",
        duration(&outputs[1])
    );
}

#[tokio::test]
async fn fast_merge_off_keyframe_reencodes() {
    let f = Fixture::long_gop("mp4");
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "merged");
    payload.segments = vec![(6_000, 21_000), (30_000, 40_000)];
    let (runner, job) = runner(payload.to_json().unwrap());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outputs, vec![f.dir.join("merged.mp4")]);
    let info = probe_info(&outputs[0]);
    assert_eq!(info.video.as_ref().map(|v| v.codec.as_str()), Some("h264"));
    assert!(
        info.duration.0.abs_diff(25_000) <= 268,
        "merged duration {}ms",
        info.duration.0
    );
}

#[tokio::test]
async fn fast_separate_mkv_reencodes_and_stays_mkv() {
    let f = Fixture::long_gop("mkv");
    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "mkvsep");
    payload.segments = vec![(6_000, 21_000)];
    let (runner, job) = runner(payload.to_json().unwrap());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outputs, vec![f.dir.join("mkvsep-01.mkv")]);
    let info = probe_info(&outputs[0]);
    assert_eq!(info.video.as_ref().map(|v| v.codec.as_str()), Some("h264"));
    assert!(
        info.duration.0.abs_diff(15_000) <= 134,
        "mkv reencoded duration {}ms",
        info.duration.0
    );
}

impl Fixture {
    fn mkv_bframes_keys_0_4_10(bframes: Option<&str>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-runner-bframes-mkv-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let source = dir.join("bframes.mkv");
        let mut cmd = Command::new(tools().ffmpeg);
        cmd.args([
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=25",
            "-t",
            "12",
            "-c:v",
            "libx264",
            "-g",
            "300",
            "-sc_threshold",
            "0",
            "-force_key_frames",
            "0,4,10",
        ]);
        if let Some(bf) = bframes {
            cmd.args(["-bf", bf]);
        }
        let result = cmd.arg(&source).output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Self { dir, source }
    }

    fn mp4_2997_g90_aac() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-runner-bframes-mp4-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let source = dir.join("bframes-aac.mp4");
        let result = Command::new(tools().ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=30000/1001",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "15",
                "-c:v",
                "libx264",
                "-g",
                "90",
                "-c:a",
                "aac",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Self { dir, source }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn fast_copy_duration_mismatch_mkv_reencodes_only_failing_segment_and_never_overwrites() {
    use std::os::unix::fs::PermissionsExt;
    // Reproduced 7.2 s case (default libx264 B-frames, copy 4-7 s).
    let f_default = Fixture::mkv_bframes_keys_0_4_10(None).remuxed_to_mp4();
    let mut p_single = f_default.payload(CutMode::Fast, ExportMode::Separate, "single");
    p_single.segments = vec![(4_000, 7_000)];
    let (r_single, j_single) = runner(p_single.to_json().unwrap());
    let single_out = r_single
        .run(&j_single, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(single_out, vec![f_default.dir.join("single-01.mp4")]);
    assert!(duration(&single_out[0]).abs_diff(3_000) <= 140);

    // Mixed Separate: 0-3 s copies cleanly to MP4; 4-7 s fails copy duration check and falls back to MP4 only for segment 2.
    let f = Fixture::mkv_bframes_keys_0_4_10(Some("1")).remuxed_to_mp4();
    let existing = f.dir.join("clip-02.mp4");
    fs::write(&existing, b"keep-existing").unwrap();
    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "clip");
    payload.segments = vec![(0, 3_000), (4_000, 7_000)];
    let wrapper = f.dir.join("overshoot-ffmpeg");
    let script = format!("#!/bin/sh\n{OVERSHOOT_SECOND_COPY}\nexec ffmpeg \"$@\"\n");
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let runner = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: wrapper,
            ffprobe: tools().ffprobe,
        },
    );
    let mut progress = Vec::new();
    let outputs = runner
        .run(&job, &mut |p| progress.push(p), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        outputs,
        vec![f.dir.join("clip-01.mp4"), f.dir.join("clip-02 (2).mp4")]
    );
    assert!(duration(&outputs[0]).abs_diff(3_000) <= 140);
    assert!(duration(&outputs[1]).abs_diff(3_000) <= 140);
    assert_eq!(fs::read(&existing).unwrap(), b"keep-existing");
    assert!(!f.dir.join("clip-02.partial.mp4").exists());
    assert_eq!(progress.last(), Some(&1.0));
    assert!(progress
        .iter()
        .all(|p| p.is_finite() && (0.0..=1.0).contains(p)));
    assert!(progress.windows(2).all(|p| p[0] <= p[1]));
    assert!(progress[..progress.len() - 1].iter().all(|&p| p < 1.0));
}

#[tokio::test]
async fn fast_copy_duration_mismatch_mp4_2997_aac_reencodes_separate_and_merged() {
    let f = Fixture::mp4_2997_g90_aac();
    // Separate: 6-9 s copy gives ~3.176 s (> 3.000 + 0.133 s), falls back to re-encode.
    let mut sep_payload = f.payload(CutMode::Fast, ExportMode::Separate, "sep");
    sep_payload.segments = vec![(6_000, 9_000)];
    let (sep_runner, sep_job) = runner(sep_payload.to_json().unwrap());
    let sep_outputs = sep_runner
        .run(&sep_job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(sep_outputs, vec![f.dir.join("sep-01.mp4")]);
    assert!(
        duration(&sep_outputs[0]).abs_diff(3_000) <= 134,
        "sep duration {}ms",
        duration(&sep_outputs[0])
    );

    // Merged: copy 0-3 s + 6-9 s fails duration check on piece/concat and falls back to re-encoding all pieces.
    let mut merged_payload = f.payload(CutMode::Fast, ExportMode::Merged, "merged");
    merged_payload.segments = vec![(0, 3_000), (6_000, 9_000)];
    let (merged_runner, merged_job) = runner(merged_payload.to_json().unwrap());
    let merged_outputs = merged_runner
        .run(&merged_job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(merged_outputs, vec![f.dir.join("merged.mp4")]);
    assert!(
        duration(&merged_outputs[0]).abs_diff(6_000) <= 268,
        "merged duration {}ms",
        duration(&merged_outputs[0])
    );
}

#[cfg(unix)]
#[tokio::test]
async fn fast_copy_duration_mismatch_without_encoder_reports_duration_failure() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::mkv_bframes_keys_0_4_10(Some("1")).remuxed_to_mp4();
    let fake_ffmpeg = f.dir.join("fake-ffmpeg");
    let real = tools();
    let real_ffmpeg = Command::new("which").arg(&real.ffmpeg).output().unwrap();
    let real_path = String::from_utf8_lossy(&real_ffmpeg.stdout)
        .trim()
        .to_owned();
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *-encoders*)\n    printf 'Encoders:\\n ------\\n A....D aac   AAC\\n V....D mpeg4   MPEG-4 part 2\\n'\n    ;;\n  *)\n    {OVERSHOOT_SECOND_COPY}\n    exec '{}' \"$@\"\n    ;;\nesac\n",
        real_path
    );
    fs::write(&fake_ffmpeg, script).unwrap();
    fs::set_permissions(&fake_ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();

    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "noenc");
    payload.segments = vec![(0, 3_000), (4_000, 7_000)];
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let runner = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: fake_ffmpeg,
            ffprobe: real.ffprobe,
        },
    );
    let mut progress = Vec::new();
    let failure = runner
        .run(&job, &mut |p| progress.push(p), CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(failure.kind(), FailureKind::DurationMismatch);
    assert!(progress.iter().all(|&p| p < 1.0));
    assert!(!f.dir.join("noenc-01.mp4").exists());
    assert!(!f.dir.join("noenc-02.mp4").exists());
    assert!(!f.dir.join("noenc-02.partial.mp4").exists());
}

#[test]
fn cleanup_does_not_delete_another_jobs_finished_export_named_like_temp() {
    let f = Fixture::new();
    let other_finished = f.dir.join("clip.partial.mp4");
    fs::write(&other_finished, b"finished export of stem clip.partial").unwrap();

    // Case 1: job with stem "clip" (Merged) has no concat list on disk (never ran or ran elsewhere).
    let payload = f.payload(CutMode::Fast, ExportMode::Merged, "clip");
    let (r1, job1) = runner(payload.to_json().unwrap());
    r1.cleanup_temp(&job1).unwrap();
    assert_eq!(
        fs::read(&other_finished).unwrap(),
        b"finished export of stem clip.partial"
    );

    // Case 2: job with stem "clip" actually ran as "clip (2)" because clip.partial.mp4 existed,
    // and crashed leaving its own "clip (2).vaio-job17.*" temps.
    let owned_concat = f.dir.join("clip (2).vaio-job17.concat.txt");
    let owned_piece = f.dir.join("clip (2).vaio-job17.piece-01.partial.mp4");
    fs::write(&owned_concat, format!("file '{}'\n", owned_piece.display())).unwrap();
    fs::write(&owned_piece, b"interrupted").unwrap();
    r1.cleanup_temp(&job1).unwrap();
    assert!(!owned_concat.exists());
    assert!(!owned_piece.exists());
    assert_eq!(
        fs::read(&other_finished).unwrap(),
        b"finished export of stem clip.partial"
    );

    // Case 3: MKV Fast Merged job crashed on its .mkv copy plan (concat lists .mkv pieces),
    // while clip.partial.mp4 belongs to another job.
    let f_mkv = Fixture::long_gop("mkv");
    let mkv_other_finished = f_mkv.dir.join("clip.partial.mp4");
    fs::write(&mkv_other_finished, b"finished mp4 from another job").unwrap();
    let mut mkv_payload = f_mkv.payload(CutMode::Fast, ExportMode::Merged, "clip");
    mkv_payload.segments = vec![(0, 4_000)];
    let mkv_concat = f_mkv.dir.join("clip.vaio-job17.concat.txt");
    let mkv_piece = f_mkv.dir.join("clip.vaio-job17.piece-01.partial.mkv");
    fs::write(&mkv_concat, format!("file '{}'\n", mkv_piece.display())).unwrap();
    fs::write(&mkv_piece, b"interrupted mkv").unwrap();
    let (r_mkv, job_mkv) = runner(mkv_payload.to_json().unwrap());
    r_mkv.cleanup_temp(&job_mkv).unwrap();
    assert!(!mkv_concat.exists());
    assert!(!mkv_piece.exists());
    assert_eq!(
        fs::read(&mkv_other_finished).unwrap(),
        b"finished mp4 from another job"
    );
}

#[test]
fn cleanup_removes_only_this_jobs_tagged_temps_without_planning() {
    let f = Fixture::long_gop("mkv");
    let clip_mkv = f.dir.join("clip.mkv");
    fs::rename(&f.source, &clip_mkv).unwrap();
    let original = fs::read(&clip_mkv).unwrap();

    // Case A: clip.mkv with stem "clip" in its own folder (OutputEqualsSource on copy plan),
    // empty tool paths (proves no planning/ffprobe runs), and look-alike finished/sibling files.
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "clip");
    payload.source = clip_mkv.clone();
    payload.segments = vec![(0, 4_000)];
    let job = Job::new(JobId(17), JobKind::Merge);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let runner_no_tools = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
        },
    );

    let own_temps = [
        "clip.vaio-job17.piece-01.partial.mkv",
        "clip.vaio-job17.concat.txt",
        "clip.vaio-job17.partial.mp4",
    ];
    let keep_files = [
        ("clip-01.partial.mp4", b"finished file".as_slice()),
        (
            "holiday.vaio-job17.archive.mp4",
            b"finished export".as_slice(),
        ),
        (
            "clip.vaio-job17.concat.txt.mp4",
            b"finished concat name".as_slice(),
        ),
        (
            "clip.vaio-job17.piece-draft.partial.mp4",
            b"user file".as_slice(),
        ),
        ("clip.vaio-job18.partial.mp4", b"job 18".as_slice()),
        ("clip.vaio-job1.partial.mp4", b"job 1".as_slice()),
        ("clip.vaio-job170.partial.mp4", b"job 170".as_slice()),
        ("clip.piece-01.partial.mp4", b"untagged".as_slice()),
    ];
    for name in &own_temps {
        fs::write(f.dir.join(name), b"temp").unwrap();
    }
    for (name, bytes) in &keep_files {
        fs::write(f.dir.join(name), bytes).unwrap();
    }

    runner_no_tools.cleanup_temp(&job).unwrap();

    for name in &own_temps {
        assert!(!f.dir.join(name).exists(), "{name} should be removed");
    }
    for (name, bytes) in &keep_files {
        assert_eq!(
            fs::read(f.dir.join(name)).unwrap(),
            *bytes,
            "{name} must survive"
        );
    }
    assert_eq!(fs::read(&clip_mkv).unwrap(), original);

    // Case B: stem like "clip.piece-01" still cleans up only this job's tagged temps.
    let mut piece_stem_payload = f.payload(CutMode::Fast, ExportMode::Merged, "clip.piece-01");
    piece_stem_payload.source = clip_mkv.clone();
    piece_stem_payload.segments = vec![(0, 4_000)];
    let (r_piece, j_piece) = runner(piece_stem_payload.to_json().unwrap());
    let piece_temps = [
        "clip.piece-01.vaio-job17.piece-01.partial.mp4",
        "clip.piece-01.vaio-job17.concat.txt",
    ];
    for name in &piece_temps {
        fs::write(f.dir.join(name), b"temp").unwrap();
    }
    r_piece.cleanup_temp(&j_piece).unwrap();
    for name in &piece_temps {
        assert!(!f.dir.join(name).exists(), "{name} should be removed");
    }
    assert_eq!(
        fs::read(f.dir.join("clip-01.partial.mp4")).unwrap(),
        b"finished file"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn runner_uses_job_tag_in_temp_and_concat_names() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let log_file = f.dir.join("ffmpeg-args.log");
    let fake_ffmpeg = f.dir.join("log-ffmpeg");
    let real = tools();
    let real_ffmpeg = Command::new("which").arg(&real.ffmpeg).output().unwrap();
    let real_path = String::from_utf8_lossy(&real_ffmpeg.stdout)
        .trim()
        .to_owned();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
        log_file.display(),
        real_path
    );
    fs::write(&fake_ffmpeg, script).unwrap();
    fs::set_permissions(&fake_ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();

    for (mode, stem) in [
        (ExportMode::Separate, "tagsep"),
        (ExportMode::Merged, "tagmerge"),
    ] {
        let _ = fs::remove_file(&log_file);
        let mut payload = f.payload(CutMode::Fast, mode, stem);
        payload.segments = vec![(0, 2_000), (3_000, 5_000)];
        let job = Job::new(JobId(17), JobKind::Cut);
        let store = Arc::new(Stored(StoredJob {
            job: job.clone(),
            payload: payload.to_json().unwrap(),
            created_at_ms: 0,
            updated_at_ms: 0,
        }));
        let r = FfmpegExportRunner::new(
            store,
            FfmpegPaths {
                ffmpeg: fake_ffmpeg.clone(),
                ffprobe: real.ffprobe.clone(),
            },
        );
        r.run(&job, &mut |_| {}, CancellationToken::new())
            .await
            .unwrap();
        let logged = fs::read_to_string(&log_file).unwrap();
        let lines: Vec<&str> = logged.lines().collect();
        assert!(!lines.is_empty());
        // The encoder list is a probe: it writes no file.
        for line in lines.iter().filter(|line| !line.ends_with("-encoders")) {
            assert!(
                line.contains(".vaio-job17."),
                "ffmpeg invocation must use job-tagged temp/concat names: {line}"
            );
        }
    }
}

#[tokio::test]
async fn fast_merged_mkv_into_own_folder_same_stem_all_keyframes_reencodes_and_takes_a_number() {
    let f = Fixture::mkv_bframes_keys_0_4_10(Some("0"));
    let clip_mkv = f.dir.join("clip.mkv");
    fs::rename(&f.source, &clip_mkv).unwrap();
    let original = fs::read(&clip_mkv).unwrap();

    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "clip");
    payload.source = clip_mkv.clone();
    payload.segments = vec![(0, 4_000), (10_000, 12_000)];
    let (runner, job) = runner(payload.to_json().unwrap());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(outputs, vec![f.dir.join("clip (2).mkv")]);
    assert_eq!(fs::read(&clip_mkv).unwrap(), original);
    let info = probe_info(&outputs[0]);
    assert_eq!(info.video.as_ref().map(|v| v.codec.as_str()), Some("h264"));
    assert!(
        info.duration.0.abs_diff(6_000) <= 268,
        "merged duration {}ms",
        info.duration.0
    );
}

#[cfg(unix)]
#[tokio::test]
async fn separate_fallback_reencodes_only_failed_cut_and_keeps_verified_cut_staged() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::mkv_bframes_keys_0_4_10(Some("1")).remuxed_to_mp4();
    let log_file = f.dir.join("ffmpeg-calls.log");
    let staged_ok = f.dir.join("staged-check.ok");
    let staged_fail = f.dir.join("staged-check.fail");
    let staged_cut1 = f.dir.join("sepstage-01.vaio-job17.partial.mp4");
    let final_cut1 = f.dir.join("sepstage-01.mp4");
    let fake_ffmpeg = f.dir.join("wrap-ffmpeg");
    let real = tools();
    let real_ffmpeg = Command::new("which").arg(&real.ffmpeg).output().unwrap();
    let real_path = String::from_utf8_lossy(&real_ffmpeg.stdout)
        .trim()
        .to_owned();
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *-encoders*)\n    ;;\n  *)\n    printf '%s\\n' \"$*\" >> '{}'\n    case \"$*\" in\n      *-c:v*)\n        if [ -f '{}' ] && [ ! -e '{}' ]; then\n          touch '{}'\n        else\n          touch '{}'\n        fi\n        ;;\n    esac\n    ;;\nesac\n{OVERSHOOT_SECOND_COPY}\nexec '{}' \"$@\"\n",
        log_file.display(),
        staged_cut1.display(),
        final_cut1.display(),
        staged_ok.display(),
        staged_fail.display(),
        real_path
    );
    fs::write(&fake_ffmpeg, script).unwrap();
    fs::set_permissions(&fake_ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();

    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "sepstage");
    payload.segments = vec![(0, 3_000), (4_000, 7_000)];
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: fake_ffmpeg,
            ffprobe: real.ffprobe,
        },
    );
    let outputs = r
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        outputs,
        vec![f.dir.join("sepstage-01.mp4"), f.dir.join("sepstage-02.mp4")]
    );
    assert!(
        staged_ok.exists() && !staged_fail.exists(),
        "cut 1 must remain staged (not published early and not deleted) during cut 2 re-encode"
    );
    let calls: Vec<String> = fs::read_to_string(&log_file)
        .unwrap()
        .lines()
        .filter(|line| line.contains(" -ss "))
        .map(str::to_owned)
        .collect();
    assert_eq!(
        calls.len(),
        3,
        "expected exactly 3 ffmpeg cut calls (copy 1, copy 2, reencode 2), got {calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|line| line.contains("sepstage-01"))
            .count(),
        1,
        "cut 1 must not be redone: {calls:?}"
    );
    assert!(!staged_cut1.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn separate_fallback_rolls_back_staged_cuts_on_failure_and_cancellation() {
    use std::os::unix::fs::PermissionsExt;
    // Subcase A: cut 1 staged OK, cut 2 fails without encoder -> staged cut 1 is rolled back.
    let f = Fixture::mkv_bframes_keys_0_4_10(Some("1")).remuxed_to_mp4();
    let fake_no_enc = f.dir.join("noenc-ffmpeg");
    let real = tools();
    let real_ffmpeg = Command::new("which").arg(&real.ffmpeg).output().unwrap();
    let real_path = String::from_utf8_lossy(&real_ffmpeg.stdout)
        .trim()
        .to_owned();
    let no_enc_script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *-encoders*)\n    printf 'Encoders:\\n ------\\n A....D aac   AAC\\n'\n    ;;\n  *)\n    {OVERSHOOT_SECOND_COPY}\n    exec '{}' \"$@\"\n    ;;\nesac\n",
        real_path
    );
    fs::write(&fake_no_enc, no_enc_script).unwrap();
    fs::set_permissions(&fake_no_enc, fs::Permissions::from_mode(0o755)).unwrap();

    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "rollbackfail");
    payload.segments = vec![(0, 3_000), (4_000, 7_000)];
    let job = Job::new(JobId(17), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: fake_no_enc,
            ffprobe: real.ffprobe.clone(),
        },
    );
    let err = r
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.kind(), FailureKind::DurationMismatch);
    for entry in fs::read_dir(&f.dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with("rollbackfail"),
            "failure must roll back all staged and final files, found {name}"
        );
    }

    // Subcase B: cut 1 staged OK, cancelled during cut 2 -> staged cut 1 and cut 2 temp rolled back.
    let f2 = Fixture::mkv_bframes_keys_0_4_10(Some("1")).remuxed_to_mp4();
    let cut2_started = f2.dir.join("cut2.started");
    let fake_slow = f2.dir.join("slow-ffmpeg");
    let slow_script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *rollbackcancel-02*)\n    touch '{}'\n    sleep 5\n    ;;\nesac\nexec '{}' \"$@\"\n",
        cut2_started.display(),
        real_path
    );
    fs::write(&fake_slow, slow_script).unwrap();
    fs::set_permissions(&fake_slow, fs::Permissions::from_mode(0o755)).unwrap();

    let mut p2 = f2.payload(CutMode::Fast, ExportMode::Separate, "rollbackcancel");
    p2.segments = vec![(0, 3_000), (4_000, 7_000)];
    let j2 = Job::new(JobId(17), JobKind::Cut);
    let s2 = Arc::new(Stored(StoredJob {
        job: j2.clone(),
        payload: p2.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r2 = FfmpegExportRunner::new(
        s2,
        FfmpegPaths {
            ffmpeg: fake_slow,
            ffprobe: real.ffprobe,
        },
    );
    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    let waiter = tokio::spawn(async move {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !cut2_started.exists() {
            assert!(std::time::Instant::now() < deadline, "cut 2 did not start");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        cancel_trigger.cancel();
    });
    let res = r2.run(&j2, &mut |_| {}, cancel).await;
    waiter.await.unwrap();
    assert!(res.is_err());
    for entry in fs::read_dir(&f2.dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with("rollbackcancel"),
            "cancellation must roll back all staged and final files, found {name}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn only_separate_mp4_and_mov_probe_keyframes() {
    use std::os::unix::fs::PermissionsExt;
    let real = tools();
    let real_ffprobe = Command::new("which").arg(&real.ffprobe).output().unwrap();
    let real_ffprobe_path = String::from_utf8_lossy(&real_ffprobe.stdout)
        .trim()
        .to_owned();

    // Subcase A: Fast Separate from .mp4 needs the keyframe probe.
    let f_mp4 = Fixture::long_gop("mp4");
    let forbid_frames = f_mp4.dir.join("no-show-frames-ffprobe");
    fs::write(
        &forbid_frames,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    echo 'keyframe probe should not run' >&2\n    exit 1\n    ;;\n  *)\n    exec '{}' \"$@\"\n    ;;\nesac\n",
            real_ffprobe_path
        ),
    )
    .unwrap();
    fs::set_permissions(&forbid_frames, fs::Permissions::from_mode(0o755)).unwrap();

    let mut mp4_payload = f_mp4.payload(CutMode::Fast, ExportMode::Separate, "sep");
    mp4_payload.segments = vec![(6_000, 21_000)];
    let job_mp4 = Job::new(JobId(17), JobKind::Cut);
    let store_mp4 = Arc::new(Stored(StoredJob {
        job: job_mp4.clone(),
        payload: mp4_payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r_mp4 = FfmpegExportRunner::new(
        store_mp4,
        FfmpegPaths {
            ffmpeg: real.ffmpeg.clone(),
            ffprobe: forbid_frames.clone(),
        },
    );
    let failed = r_mp4
        .run(&job_mp4, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(failed.kind(), FailureKind::KeyframeUnavailable);

    // Subcase B: Fast Separate from .MOV with source collision takes a number.
    let f_mov = Fixture::new();
    let mov_source = f_mov.dir.join("clip-01.MOV");
    let remux = Command::new(&real.ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(&f_mov.source)
        .args(["-c", "copy"])
        .arg(&mov_source)
        .output()
        .unwrap();
    assert!(remux.status.success());
    let mov_original = fs::read(&mov_source).unwrap();

    let mut mov_payload = f_mov.payload(CutMode::Fast, ExportMode::Separate, "clip");
    mov_payload.source = mov_source.clone();
    mov_payload.segments = vec![(0, 4_000)];
    let job_mov = Job::new(JobId(18), JobKind::Cut);
    let store_mov = Arc::new(Stored(StoredJob {
        job: job_mov.clone(),
        payload: mov_payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r_mov = FfmpegExportRunner::new(
        store_mov,
        FfmpegPaths {
            ffmpeg: real.ffmpeg.clone(),
            ffprobe: real.ffprobe.clone(),
        },
    );
    let out_mov = r_mov
        .run(&job_mov, &mut |_| {}, CancellationToken::new())
        .await
        .expect("Fast Separate MOV collision must take a number");
    assert_eq!(out_mov, vec![f_mov.dir.join("clip-01 (2).mov")]);
    assert_eq!(fs::read(&mov_source).unwrap(), mov_original);

    // Subcase C: Fast Merged from .mkv into its own folder with the same stem skips keyframe probe.
    let f_mkv = Fixture::mkv_bframes_keys_0_4_10(Some("0"));
    let clip_mkv = f_mkv.dir.join("clip.mkv");
    fs::rename(&f_mkv.source, &clip_mkv).unwrap();
    let mut mkv_payload = f_mkv.payload(CutMode::Fast, ExportMode::Merged, "clip");
    mkv_payload.source = clip_mkv.clone();
    mkv_payload.segments = vec![(0, 4_000), (10_000, 12_000)];
    let job_mkv = Job::new(JobId(19), JobKind::Merge);
    let store_mkv = Arc::new(Stored(StoredJob {
        job: job_mkv.clone(),
        payload: mkv_payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r_mkv = FfmpegExportRunner::new(
        store_mkv,
        FfmpegPaths {
            ffmpeg: real.ffmpeg.clone(),
            ffprobe: forbid_frames,
        },
    );
    let out_mkv = r_mkv
        .run(&job_mkv, &mut |_| {}, CancellationToken::new())
        .await
        .expect("Fast Merged MKV source-collision fallback must succeed without probing keyframes");
    assert_eq!(out_mkv, vec![f_mkv.dir.join("clip (2).mkv")]);
}

#[cfg(unix)]
#[tokio::test]
async fn fast_export_accepts_ffprobe_stderr_warnings_with_keyframes_and_rejects_empty() {
    use std::os::unix::fs::PermissionsExt;
    let real = tools();
    let real_ffprobe = Command::new("which").arg(&real.ffprobe).output().unwrap();
    let real_ffprobe_path = String::from_utf8_lossy(&real_ffprobe.stdout)
        .trim()
        .to_owned();

    // 1. Decoder warning on stderr + exit 0 + keyframes -> export succeeds.
    let f = Fixture::long_gop("mp4");
    let warn_ok = f.dir.join("warn-ok-ffprobe");
    fs::write(
        &warn_ok,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    echo '[h264 @ 0x1] co located POCs unavailable' >&2\n    exec '{}' \"$@\"\n    ;;\n  *)\n    exec '{}' \"$@\"\n    ;;\nesac\n",
            real_ffprobe_path, real_ffprobe_path
        ),
    )
    .unwrap();
    fs::set_permissions(&warn_ok, fs::Permissions::from_mode(0o755)).unwrap();

    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "warnok");
    payload.segments = vec![(6_000, 21_000)];
    let job = Job::new(JobId(20), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r = FfmpegExportRunner::new(
        store,
        FfmpegPaths {
            ffmpeg: real.ffmpeg.clone(),
            ffprobe: warn_ok,
        },
    );
    let outputs = r
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .expect("ffprobe stderr warnings with exit 0 and keyframes should succeed");
    assert_eq!(outputs, vec![f.dir.join("warnok-01.mp4")]);

    // 2. Decoder warning on stderr + exit 0 + no keyframes -> KeyframeUnavailable.
    let warn_empty = f.dir.join("warn-empty-ffprobe");
    fs::write(
        &warn_empty,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    echo '[h264 @ 0x1] co located POCs unavailable' >&2\n    exit 0\n    ;;\n  *)\n    exec '{}' \"$@\"\n    ;;\nesac\n",
            real_ffprobe_path
        ),
    )
    .unwrap();
    fs::set_permissions(&warn_empty, fs::Permissions::from_mode(0o755)).unwrap();

    let job_fail = Job::new(JobId(21), JobKind::Cut);
    let store_fail = Arc::new(Stored(StoredJob {
        job: job_fail.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let r_fail = FfmpegExportRunner::new(
        store_fail,
        FfmpegPaths {
            ffmpeg: real.ffmpeg,
            ffprobe: warn_empty,
        },
    );
    let err = r_fail
        .run(&job_fail, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.kind(), FailureKind::KeyframeUnavailable);

    // 3. Non-zero exit + stderr warning + keyframes -> KeyframeUnavailable.
    let warn_nonzero = f.dir.join("warn-nonzero-ffprobe");
    fs::write(
        &warn_nonzero,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    echo '[h264 @ 0x1] fatal decode error' >&2\n    printf 'key_frame=1|best_effort_timestamp_time=0.000000\\n'\n    exit 1\n    ;;\n  *)\n    exec '{}' \"$@\"\n    ;;\nesac\n",
            real_ffprobe_path
        ),
    )
    .unwrap();
    fs::set_permissions(&warn_nonzero, fs::Permissions::from_mode(0o755)).unwrap();
    let err_nonzero = vaio_media::verification::source_keyframes(
        &f.source,
        &FfmpegPaths {
            ffmpeg: tools().ffmpeg,
            ffprobe: warn_nonzero,
        },
        CancellationToken::new(),
    )
    .await
    .err()
    .expect("non-zero ffprobe exit must fail even if keyframes printed");
    assert!(
        matches!(
            err_nonzero,
            vaio_media::verification::VerifyFailure::KeyframeUnavailable
        ),
        "{err_nonzero:?}"
    );
}

#[tokio::test]
async fn source_keyframes_skip_frame_nokey_matches_full_decode_on_real_fixtures() {
    let f = Fixture::long_gop("mp4");
    let bframes_mp4 = f.dir.join("bframes.mp4");
    let bframes_mkv = f.dir.join("bframes-offset.mkv");
    for (clip, extra) in [
        (&bframes_mp4, vec!["-bf", "2", "-g", "30"]),
        (
            &bframes_mkv,
            vec!["-bf", "2", "-g", "30", "-output_ts_offset", "1.4"],
        ),
    ] {
        let out = Command::new(tools().ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=30",
                "-t",
                "4",
                "-c:v",
                "libx264",
            ])
            .args(&extra)
            .arg(clip)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    for clip in [&f.source, &bframes_mp4, &bframes_mkv] {
        let full = Command::new(tools().ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_frames",
                "-show_entries",
                "frame=key_frame,best_effort_timestamp_time",
                "-of",
                "compact=p=0",
            ])
            .arg(clip)
            .output()
            .unwrap();
        assert!(full.status.success());
        let expected: Vec<std::time::Duration> = String::from_utf8_lossy(&full.stdout)
            .lines()
            .filter_map(|line| {
                let mut key = false;
                let mut ts = None;
                for field in line.split('|') {
                    if let Some((k, v)) = field.split_once('=') {
                        if k == "key_frame" {
                            key = v == "1";
                        } else if k == "best_effort_timestamp_time" {
                            ts = v
                                .parse::<f64>()
                                .ok()
                                .and_then(|s| std::time::Duration::try_from_secs_f64(s).ok());
                        }
                    }
                }
                key.then_some(ts).flatten()
            })
            .collect();
        let got =
            vaio_media::verification::source_keyframes(clip, &tools(), CancellationToken::new())
                .await
                .unwrap()
                .keys;
        assert!(!got.is_empty());
        assert_eq!(got, expected, "keyframe mismatch for {}", clip.display());
    }
}

#[tokio::test]
async fn silent_wav_exports() {
    let f = Fixture::long_gop("mp4");
    let mut sep_payload = f.payload(CutMode::Fast, ExportMode::Separate, "silent-sep");
    sep_payload.format = Some(OutputFormat::Wav);
    sep_payload.segments = vec![(1_000, 3_000), (5_000, 6_500)];
    let sep_job = Job::new(JobId(101), JobKind::Cut);
    let sep_store = Arc::new(Stored(StoredJob {
        job: sep_job.clone(),
        payload: sep_payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let sep_runner = FfmpegExportRunner::new(sep_store, tools());
    let sep_out = sep_runner
        .run(&sep_job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        sep_out,
        vec![
            f.dir.join("silent-sep-01.wav"),
            f.dir.join("silent-sep-02.wav"),
        ]
    );
    assert!(probe_info(&sep_out[0]).duration.0.abs_diff(2_000) <= 100);
    assert!(probe_info(&sep_out[1]).duration.0.abs_diff(1_500) <= 100);

    let mut merge_payload = f.payload(CutMode::Precise, ExportMode::Merged, "silent-merge");
    merge_payload.format = Some(OutputFormat::Wav);
    merge_payload.segments = vec![(1_000, 3_000), (5_000, 6_500)];
    let merge_job = Job::new(JobId(102), JobKind::Merge);
    let merge_store = Arc::new(Stored(StoredJob {
        job: merge_job.clone(),
        payload: merge_payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let merge_runner = FfmpegExportRunner::new(merge_store, tools());
    let merge_out = merge_runner
        .run(&merge_job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(merge_out, vec![f.dir.join("silent-merge.wav")]);
    let merged_info = probe_info(&merge_out[0]);
    assert!(merged_info.video.is_none());
    assert_eq!(merged_info.audio.len(), 1);
    assert_eq!(merged_info.audio[0].sample_rate, Some(48_000));
    assert_eq!(merged_info.audio[0].channels, 2);
    assert!(merged_info.duration.0.abs_diff(3_500) <= 200);
}

#[tokio::test]
async fn wav_separate_and_merge_skip_keyframe_and_encoder_probes() {
    let f = Fixture::new();
    let mut payload = f.payload(CutMode::Fast, ExportMode::Merged, "audio-merge");
    payload.format = Some(OutputFormat::Wav);
    payload.segments = vec![(1_000, 3_000), (4_000, 5_500)];
    let job = Job::new(JobId(103), JobKind::Merge);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let runner = FfmpegExportRunner::new(store, tools());
    let out = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, vec![f.dir.join("audio-merge.wav")]);
    let info = probe_info(&out[0]);
    assert!(info.video.is_none());
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].codec, "pcm_s16le");
    assert!(info.duration.0.abs_diff(3_500) <= 200);
}

fn min_video_pts(path: &Path) -> f64 {
    let output = Command::new(tools().ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args(["packet=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim_end_matches(',').parse::<f64>().ok())
        .fold(f64::MAX, f64::min)
}

/// 40 s, 30 fps with B-frames and AAC audio, a keyframe every 5 s.
fn keyed_every_5s(ext: &str) -> Fixture {
    let mut f = Fixture::new();
    f.source = f.dir.join(format!("keyed.{ext}"));
    let result = Command::new(tools().ffmpeg)
        .args(["-v", "error", "-nostdin", "-n"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30"])
        .args(["-f", "lavfi", "-i", "sine=sample_rate=48000"])
        .args(["-t", "40", "-c:v", "libx264", "-preset", "veryfast"])
        .args(["-bf", "2", "-g", "150", "-sc_threshold", "0", "-c:a", "aac"])
        .arg(&f.source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    f
}

#[tokio::test]
async fn cut_10_to_30_is_20_seconds() {
    for ext in ["mp4", "mov", "mkv"] {
        let f = keyed_every_5s(ext);
        for (mode, segments, name) in [
            (ExportMode::Separate, vec![(10_000, 30_000)], "sep-01"),
            (ExportMode::Merged, vec![(10_000, 30_000)], "one"),
            (
                ExportMode::Merged,
                (0..8).map(|i| (i * 5_000, i * 5_000 + 2_500)).collect(),
                "many",
            ),
        ] {
            let stem = name.trim_end_matches("-01");
            let mut payload = f.payload(CutMode::Fast, mode, stem);
            payload.segments = segments;
            let (runner, job) = runner(payload.to_json().unwrap());
            let outputs = runner
                .run(&job, &mut |_| {}, CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(outputs, vec![f.dir.join(format!("{name}.{ext}"))]);
            let actual = duration(&outputs[0]);
            assert!(actual.abs_diff(20_000) <= 100, "{ext} {name}: {actual} ms");
            assert!(min_video_pts(&outputs[0]) >= -0.1, "{ext} {name}");
        }
    }
}

#[tokio::test]
async fn forced_reencode_replaces_a_keyframe_copy_and_keeps_the_container() {
    let f = keyed_every_5s("mov");
    let mut payload = f.payload(CutMode::Fast, ExportMode::Separate, "forced");
    payload.segments = vec![(10_000, 30_000)];
    payload.force_reencode = true;
    let (runner, job) = runner(payload.to_json().unwrap());
    let outputs = runner
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outputs, vec![f.dir.join("forced-01.mov")]);
    // The source has 30 fps: an exact re-encode holds 600 frames.
    let frames = Command::new(tools().ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-count_packets"])
        .args(["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
        .arg(&outputs[0])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&frames.stdout).trim(), "600");
}
