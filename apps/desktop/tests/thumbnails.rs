use gpui_kit::{AppContext as _, Entity, TestAppContext};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use vaio_core::domain::time::TimeMs;
use vaio_desktop::thumbnails::Thumbnails;
use vaio_media::{export_runner::ToolPathsCell, ffmpeg::FfmpegPaths};

struct Harness {
    dir: PathBuf,
    thumbnails: Entity<Thumbnails>,
    rt: tokio::runtime::Runtime,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn harness(cx: &mut TestAppContext, name: &str) -> Harness {
    // FFmpeg runs outside the deterministic test executor.
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("vaio-thumbs-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let tools = ToolPathsCell::new(FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    });
    let thumbnails = cx.new(|_| Thumbnails::new(rt.handle().clone(), dir.join("data"), tools));
    Harness {
        dir,
        thumbnails,
        rt,
    }
}

fn video(path: &Path, seconds: &str) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=10")
        .args(["-t", seconds, "-c:v", "libx264"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

fn request(cx: &mut TestAppContext, h: &Harness, source: &Path) -> Option<Arc<Path>> {
    h.thumbnails.update(cx, |thumbnails, cx| {
        thumbnails.request(source, TimeMs(500), 160, cx)
    })
}

async fn sleep(h: &Harness, cx: &mut TestAppContext, time: Duration) {
    h.rt.spawn(async move { tokio::time::sleep(time).await })
        .await
        .unwrap();
    cx.run_until_parked();
}

async fn ready(h: &Harness, cx: &mut TestAppContext, source: &Path) -> Arc<Path> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if let Some(frame) = request(cx, h, source) {
            return frame;
        }
        assert!(Instant::now() < deadline, "no frame was produced");
        sleep(h, cx, Duration::from_millis(10)).await;
    }
}

fn extractions(cx: &mut TestAppContext, h: &Harness) -> usize {
    h.thumbnails.read_with(cx, |t, _| t.extractions())
}

#[gpui_kit::test]
async fn same_request_is_extracted_once(cx: &mut TestAppContext) {
    let h = harness(cx, "once");
    let source = h.dir.join("clip.mp4");
    video(&source, "1");

    assert!(request(cx, &h, &source).is_none());
    assert!(request(cx, &h, &source).is_none());
    assert_eq!(extractions(cx, &h), 1);

    let frame = ready(&h, cx, &source).await;
    assert!(frame.is_file());
    assert!(frame.starts_with(h.dir.join("data").join("cache").join("frames")));
    assert_eq!(request(cx, &h, &source), Some(frame));
    assert_eq!(extractions(cx, &h), 1);
}

#[gpui_kit::test]
async fn changed_file_gets_a_new_key(cx: &mut TestAppContext) {
    let h = harness(cx, "changed");
    let source = h.dir.join("clip.mp4");
    video(&source, "1");
    let first = ready(&h, cx, &source).await;

    video(&source, "2");
    assert!(request(cx, &h, &source).is_none());
    let second = ready(&h, cx, &source).await;
    assert_ne!(first, second);
    assert_eq!(extractions(cx, &h), 2);
}

#[gpui_kit::test]
async fn forget_drops_pending_results(cx: &mut TestAppContext) {
    let h = harness(cx, "forget");
    let source = h.dir.join("clip.mp4");
    video(&source, "1");

    h.thumbnails.update(cx, |thumbnails, cx| {
        assert!(thumbnails.request(&source, TimeMs(500), 160, cx).is_none());
        assert_eq!(thumbnails.pending(), 1);
        thumbnails.forget(&source);
        assert_eq!(thumbnails.pending(), 0);
    });
    // Long enough for an extraction that was not cancelled to finish.
    sleep(&h, cx, Duration::from_secs(1)).await;

    assert!(
        request(cx, &h, &source).is_none(),
        "a dropped result came back"
    );
    assert_eq!(extractions(cx, &h), 2);
}
