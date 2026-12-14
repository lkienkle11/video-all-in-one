//! Rules that the first test file left unpinned: the duration check of `verify`
//! and the rollback of files owned by an execution that is dropped.
use super::files::Created;
use super::parse_h264_encoders;
use super::tests::Fixture;
use super::{execute, ExecError, FfmpegPaths};
use crate::{
    ffprobe::{ffprobe_args, parse_ffprobe_json},
    verification::{verify, VerifyFailure},
};
use std::{ffi::OsString, fs, path::Path, process::Command, time::Duration};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, H264Encoder, OutputFormat},
        segment::Segment,
        time::TimeMs,
    },
    services::media_planner::{plan_export, ExportRequest},
};

#[tokio::test]
async fn verify_rejects_a_file_whose_duration_is_wrong() {
    let f = Fixture::new();
    let error = verify(
        &f.source,
        Duration::from_secs(3),
        Duration::from_millis(140),
        &f.tools,
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, VerifyFailure::Duration { .. }), "{error:?}");
}

#[tokio::test]
async fn wav_verifier_accepts_rf64() {
    let f = Fixture::new();
    let output = f.dir.join("rf64.wav");
    let result = Command::new(&f.tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(&f.source)
        .args(["-t", "1", "-map", "0:a:0", "-c:a", "pcm_s16le"])
        .args(["-rf64", "always"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(&fs::read(&output).unwrap()[..4], b"RF64");
    crate::verification::verify_wav(
        &output,
        Duration::from_secs(1),
        Duration::ZERO,
        &f.tools,
        CancellationToken::new(),
    )
    .await
    .unwrap();
}

#[test]
fn dropping_created_removes_the_files_it_published() {
    let f = Fixture::new();
    let (temp, published) = (f.dir.join("a.part"), f.dir.join("a.mp4"));
    fs::write(&temp, b"x").unwrap();
    {
        let mut created = Created::default();
        created.publish(&temp, &published).unwrap();
        assert!(published.exists());
    }
    assert!(!published.exists(), "an abandoned export left a final file");
}

#[test]
fn disarmed_created_keeps_the_published_files() {
    let f = Fixture::new();
    let (temp, published) = (f.dir.join("b.part"), f.dir.join("b.mp4"));
    fs::write(&temp, b"x").unwrap();
    {
        let mut created = Created::default();
        created.publish(&temp, &published).unwrap();
        created.disarm();
    }
    assert!(published.exists());
}

#[test]
fn parse_h264_encoders_reads_the_encoders_listing() {
    let listing = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n \
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n \
 V....D libx264rgb           libx264 H.264 / AVC RGB (codec h264)\n \
 V....D libopenh264          OpenH264 H.264 / AVC (codec h264)\n \
 V....D h264_videotoolbox    VideoToolbox H.264 Encoder (codec h264)\n \
 V....D h264_mf              H264 via MediaFoundation (codec h264)\n \
 V....D mpeg4                MPEG-4 part 2\n \
 A....D aac                  AAC (Advanced Audio Coding)\n";
    assert_eq!(
        parse_h264_encoders(listing),
        ["libopenh264", "libx264", "h264_mf", "h264_videotoolbox"]
    );
    assert!(parse_h264_encoders("Encoders:\n ------\n A....D aac  AAC\n").is_empty());
}

struct LongGopFixture {
    dir: std::path::PathBuf,
    source: std::path::PathBuf,
    tools: FfmpegPaths,
}
impl LongGopFixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-long-gop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let source = dir.join("long-gop.mp4");
        let output = Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=30000/1001",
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
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Self { dir, source, tools }
    }
    fn probe(&self, path: &Path) -> vaio_core::domain::media::MediaInfo {
        let output = Command::new(&self.tools.ffprobe)
            .args(ffprobe_args(path).unwrap())
            .output()
            .unwrap();
        assert!(output.status.success());
        parse_ffprobe_json(std::str::from_utf8(&output.stdout).unwrap()).unwrap()
    }
    fn plan(
        &self,
        export: ExportMode,
        ranges: &[(u64, u64)],
    ) -> vaio_core::domain::export::ExportPlan {
        let info = self.probe(&self.source);
        let segments: Vec<_> = ranges
            .iter()
            .map(|&(a, b)| Segment::new(TimeMs(a), TimeMs(b)))
            .collect();
        plan_export(
            &ExportRequest {
                info: &info,
                source: &self.source,
                segments: &segments,
                cut: CutMode::Fast,
                export,
                format: OutputFormat::Source,
                out_dir: &self.dir,
                stem: "out",
                precise_encoder: H264Encoder::X264,
                reencode: &[],
                job_id: None,
            },
            &Path::exists,
        )
        .unwrap()
    }
}
impl Drop for LongGopFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn copy_tolerance_is_frame_plus_100ms() {
    let f = LongGopFixture::new();
    let plan = f.plan(ExportMode::Separate, &[(6_000, 21_000)]);
    let expected_e = Duration::from_secs_f64(1001.0 / 30000.0) + Duration::from_millis(100);
    let expectations = super::durations::expectations(&plan, &f.tools, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(expectations.len(), 1);
    assert_eq!(expectations[0].0, Duration::from_secs(15));
    assert!(
        expectations[0].1.abs_diff(expected_e) <= Duration::from_millis(1),
        "got tolerance {:?}, expected {:?}",
        expectations[0].1,
        expected_e
    );
}

#[tokio::test]
async fn copy_piece_seconds_too_long_is_rejected() {
    let f = LongGopFixture::new();
    let mut plan = f.plan(ExportMode::Separate, &[(6_000, 21_000)]);
    let out_pos = plan.steps[0].args.len() - 1;
    plan.steps[0].args.splice(
        out_pos..out_pos,
        ["-avoid_negative_ts", "make_zero"].map(OsString::from),
    );
    let err = execute(&plan, &f.tools, |_| {}, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(err, ExecError::Verification(VerifyFailure::Duration { .. })),
        "expected Duration mismatch, got {err:?}"
    );
    assert!(!plan.outputs[0].exists());
}

#[tokio::test]
async fn merge_sums_allowances() {
    let f = LongGopFixture::new();
    let plan = f.plan(ExportMode::Merged, &[(5_000, 20_000), (30_000, 40_000)]);
    let expected_e = Duration::from_secs_f64(1001.0 / 30000.0) + Duration::from_millis(100);
    let expectations = super::durations::expectations(&plan, &f.tools, &CancellationToken::new())
        .await
        .unwrap();
    let (duration, tolerance) = *expectations.last().unwrap();
    assert_eq!(duration, Duration::from_secs(25));
    assert!(
        tolerance.abs_diff(expected_e * 2) <= Duration::from_millis(2),
        "got merged tolerance {:?}, expected {:?}",
        tolerance,
        expected_e * 2
    );
}

#[tokio::test]
async fn verifier_rejects_overlong_and_truncated_variants() {
    let f = LongGopFixture::new();
    let tolerance = Duration::from_secs_f64(1001.0 / 30000.0) + Duration::from_millis(100);
    let long_copy = f.dir.join("long-copy.mp4");
    let out = Command::new(&f.tools.ffmpeg)
        .args([
            "-v", "error", "-nostdin", "-y", "-ss", "6.000", "-to", "21.000", "-i",
        ])
        .arg(&f.source)
        .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"])
        .arg(&long_copy)
        .output()
        .unwrap();
    assert!(out.status.success());
    let err = verify(
        &long_copy,
        Duration::from_secs(15),
        tolerance,
        &f.tools,
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, VerifyFailure::Duration { .. }), "{err:?}");

    let truncated = f.dir.join("truncated-10s.mp4");
    let out = Command::new(&f.tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(&long_copy)
        .args(["-t", "10", "-c", "copy"])
        .arg(&truncated)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(f.probe(&truncated).duration <= TimeMs(11_000));
    let err = verify(
        &truncated,
        Duration::from_secs(15),
        tolerance,
        &f.tools,
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, VerifyFailure::Duration { .. }), "{err:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn source_keyframes_rejects_stream_with_all_zero_key_flags() {
    use crate::verification::source_keyframes;
    use std::os::unix::fs::PermissionsExt;
    let f = LongGopFixture::new();
    let fake_ffprobe = f.dir.join("fake-ffprobe");
    let real_ffprobe = Command::new("which")
        .arg(&f.tools.ffprobe)
        .output()
        .unwrap();
    let real_path = String::from_utf8_lossy(&real_ffprobe.stdout)
        .trim()
        .to_owned();
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    printf 'key_frame=0|best_effort_timestamp_time=0.000000\\nkey_frame=0|best_effort_timestamp_time=0.033367\\n'\n    ;;\n  *)\n    exec '{}' \"$@\"\n    ;;\nesac\n",
        real_path
    );
    fs::write(&fake_ffprobe, script).unwrap();
    fs::set_permissions(&fake_ffprobe, fs::Permissions::from_mode(0o755)).unwrap();
    let tools = FfmpegPaths {
        ffmpeg: f.tools.ffmpeg.clone(),
        ffprobe: fake_ffprobe,
    };
    let err = source_keyframes(&f.source, &tools, CancellationToken::new())
        .await
        .err()
        .expect("all key_frame=0 should fail");
    assert!(
        matches!(err, VerifyFailure::KeyframeUnavailable),
        "expected KeyframeUnavailable, got {err:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn keyframe_times_passes_skip_frame_nokey() {
    use crate::verification::keyframe_times;
    use std::os::unix::fs::PermissionsExt;
    let f = LongGopFixture::new();
    let real_ffprobe = Command::new("which")
        .arg(&f.tools.ffprobe)
        .output()
        .unwrap();
    let real_path = String::from_utf8_lossy(&real_ffprobe.stdout)
        .trim()
        .to_owned();
    let args_log = f.dir.join("ffprobe-args.log");
    let log_ffprobe = f.dir.join("ffprobe-log");
    fs::write(
        &log_ffprobe,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    printf '%s\\n' \"$@\" > '{}'\n    ;;\nesac\nexec '{}' \"$@\"\n",
            args_log.display(),
            real_path
        ),
    )
    .unwrap();
    fs::set_permissions(&log_ffprobe, fs::Permissions::from_mode(0o755)).unwrap();
    let tools = FfmpegPaths {
        ffmpeg: f.tools.ffmpeg.clone(),
        ffprobe: log_ffprobe,
    };
    let keys = keyframe_times(&f.source, &tools, CancellationToken::new())
        .await
        .unwrap();
    assert!(!keys.is_empty());
    let logged_args: Vec<String> = fs::read_to_string(&args_log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        logged_args
            .windows(2)
            .any(|pair| pair[0] == "-skip_frame" && pair[1] == "nokey"),
        "expected -skip_frame nokey in ffprobe args: {logged_args:?}"
    );
}
