use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{domain::export::ExportMode, services::media_planner::reencode_flags};
use vaio_media::{analysis::analyze_source, ffmpeg::FfmpegPaths, starts_on_keyframe, SourceKeys};

#[test]
fn cut_from_zero_accepts_a_first_keyframe_within_one_frame() {
    let path = Path::new("clip.mkv");
    let end = Duration::from_secs(6);
    let mut source = SourceKeys {
        keys: vec![Duration::from_millis(23), Duration::from_millis(5100)],
        start_time: Duration::ZERO,
        frame: Duration::from_millis(33),
    };
    assert!(starts_on_keyframe(path, Duration::ZERO, end, &source));
    assert!(!starts_on_keyframe(
        path,
        Duration::from_millis(5000),
        end,
        &source
    ));
    source.keys[0] = source.frame;
    assert!(starts_on_keyframe(path, Duration::ZERO, end, &source));
    source.keys[0] = Duration::from_millis(200);
    assert!(!starts_on_keyframe(path, Duration::ZERO, end, &source));
}

#[test]
fn a_late_first_keyframe_counts_only_for_mkv_and_merge_still_reencodes() {
    let keys = SourceKeys {
        keys: vec![Duration::from_millis(23), Duration::from_millis(5100)],
        start_time: Duration::ZERO,
        frame: Duration::from_millis(33),
    };
    let end = Duration::from_secs(6);
    let decisions = ["clip.mkv", "clip.m4v", "clip.mp4"].map(|source| {
        let source = Path::new(source);
        let on_keyframe = starts_on_keyframe(source, Duration::ZERO, end, &keys);
        assert_eq!(
            reencode_flags(source, ExportMode::Merged, &[on_keyframe]),
            [true]
        );
        on_keyframe
    });
    assert_eq!(decisions, [true, false, false]);
}

#[test]
fn only_at_or_just_after_a_keyframe() {
    let path = Path::new("clip.mp4");
    let end = Duration::from_secs(6);
    let mut source = SourceKeys {
        keys: vec![Duration::from_millis(5005)],
        start_time: Duration::ZERO,
        frame: Duration::from_millis(33),
    };
    assert!(!starts_on_keyframe(
        path,
        Duration::from_millis(5000),
        end,
        &source
    ));
    assert!(starts_on_keyframe(
        path,
        Duration::from_millis(5005),
        end,
        &source
    ));
    assert!(starts_on_keyframe(
        path,
        Duration::from_millis(5030),
        end,
        &source
    ));
    assert!(!starts_on_keyframe(
        path,
        Duration::from_millis(5050),
        end,
        &source
    ));
    source.start_time = Duration::from_millis(1400);
    source.keys = vec![Duration::from_millis(6405)];
    assert!(starts_on_keyframe(
        path,
        Duration::from_millis(5005),
        end,
        &source
    ));
}

fn tools() -> FfmpegPaths {
    FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    }
}

fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("vaio-analysis-{}-{name}", std::process::id()))
}

#[tokio::test]
async fn analyzes_a_real_generated_fixture() {
    let path = path("nguồn video.mp4");
    let status = Command::new(&tools().ffmpeg)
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
            "libx264",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let info = analyze_source(&path, &tools(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(info.duration.0, 1000);
    assert_eq!(info.video.unwrap().width, 64);
}

#[tokio::test]
async fn non_media_and_unreadable_files_return_errors() {
    let path = path("not-media.txt");
    std::fs::write(&path, "not a media file").unwrap();
    assert!(analyze_source(&path, &tools(), CancellationToken::new())
        .await
        .is_err());
    assert!(analyze_source(
        &path.with_extension("absent"),
        &tools(),
        CancellationToken::new()
    )
    .await
    .is_err());
}

#[tokio::test]
async fn cancelled_analysis_returns_an_error() {
    let token = CancellationToken::new();
    token.cancel();
    assert!(analyze_source(&path("cancelled"), &tools(), token)
        .await
        .is_err());
}
