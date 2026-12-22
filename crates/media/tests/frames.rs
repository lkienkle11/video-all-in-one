use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::time::TimeMs;
use vaio_media::{
    ffmpeg::FfmpegPaths,
    frames::{extract_frame, FrameError},
};

fn tools() -> FfmpegPaths {
    FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    }
}

fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("vaio-frames-{}-{name}", std::process::id()))
}

fn generate(out: &Path, args: &[&str]) {
    let status = Command::new(&tools().ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test]
async fn extracts_a_png_of_the_requested_width() {
    let source = path("khung hình.mp4");
    let out = path("frame.png");
    generate(
        &source,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=10",
            "-t",
            "2",
            "-c:v",
            "libx264",
        ],
    );
    extract_frame(
        &source,
        TimeMs(1000),
        160,
        &out,
        &tools(),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let png = std::fs::read(&out).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    // The width is the first field of the IHDR chunk.
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 160);
    std::fs::remove_file(source).unwrap();
    std::fs::remove_file(out).unwrap();
}

#[tokio::test]
async fn audio_only_source_has_no_frame() {
    let source = path("audio.m4a");
    let out = path("audio.png");
    generate(
        &source,
        &["-f", "lavfi", "-i", "sine=duration=1", "-c:a", "aac"],
    );
    let result = extract_frame(
        &source,
        TimeMs(0),
        160,
        &out,
        &tools(),
        CancellationToken::new(),
    )
    .await;
    assert!(matches!(result, Err(FrameError::NoVideo)), "{result:?}");
    assert!(!out.exists());
    std::fs::remove_file(source).unwrap();
}
