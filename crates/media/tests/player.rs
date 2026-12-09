use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
use vaio_core::{
    domain::time::TimeMs,
    ports::player::{PlayerError, VideoPlayer},
};
use vaio_media::player::MpvPlayer;

fn fixture() -> &'static PathBuf {
    static FIXTURE: OnceLock<PathBuf> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let path = std::env::temp_dir().join(format!("vaio-player-{}.mp4", std::process::id()));
        let output = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "8",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "25",
                "-c:a",
                "aac",
            ])
            .arg(&path)
            .output()
            .expect("generate fixture with ffmpeg");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        path
    })
}

fn player() -> MpvPlayer {
    MpvPlayer::new(160, 120).unwrap().with_audio(false).unwrap()
}

#[test]
fn load_returns_duration_and_stream_info() {
    let mut player = player();
    let info = player.load(fixture()).unwrap();
    assert!(info.duration.0.abs_diff(8_000) <= 40, "{info:?}");
    let video = info.video.unwrap();
    assert_eq!((video.width, video.height), (320, 240));
    assert_eq!(video.codec, "h264");
    assert!(!info.container.is_empty());
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].codec, "aac");
    assert_eq!(info.audio[0].channels, 1);
    assert!(player.position().0 <= 40);
    thread::sleep(Duration::from_millis(100));
    assert!(player.position().0 <= 40, "load must leave playback paused");
}

#[test]
fn seek_to_exact_time_sets_position_and_frame_dimensions() {
    let mut player = player();
    player.load(fixture()).unwrap();
    let started = Instant::now();
    player.seek(TimeMs(2_360)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(player.position().0.abs_diff(2_360) <= 40);
    let frame = player.current_frame().unwrap();
    assert_eq!((frame.width, frame.height), (160, 120));
    assert_eq!(frame.rgba.len(), 160 * 120 * 4);
    assert!(frame.position.0.abs_diff(2_360) <= 40);
    assert!(frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == 255));
    assert!(Arc::ptr_eq(
        &frame.rgba,
        &player.current_frame().unwrap().rgba
    ));
}

#[test]
fn frames_change_after_seek() {
    let mut player = player();
    player.load(fixture()).unwrap();
    player.seek(TimeMs(1_000)).unwrap();
    let first = player.current_frame().unwrap();
    player.seek(TimeMs(6_000)).unwrap();
    let second = player.current_frame().unwrap();
    assert_ne!(first.rgba, second.rgba, "seek must publish new pixels");
    player.seek(TimeMs(1_000)).unwrap();
    assert_eq!(first.rgba, player.current_frame().unwrap().rgba);
}

#[test]
fn play_advances_position_and_pause_stops_it() {
    let mut player = player();
    player.load(fixture()).unwrap();
    let before = player.position();
    player.play();
    let deadline = Instant::now() + Duration::from_secs(2);
    while player.position().0 <= before.0 + 200 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(player.position().0 > before.0 + 200);
    player.pause();
    let paused = player.position();
    thread::sleep(Duration::from_millis(180));
    assert!(player.position().0.abs_diff(paused.0) <= 40);
}

#[test]
fn seek_before_load_is_not_loaded_error() {
    let mut player = player();
    assert_eq!(player.seek(TimeMs(1_000)), Err(PlayerError::NotLoaded));
    assert!(player.current_frame().is_none());
}

#[test]
fn seek_past_the_end_is_out_of_range_error() {
    let mut player = player();
    let info = player.load(fixture()).unwrap();
    assert_eq!(
        player.seek(TimeMs(9_000)),
        Err(PlayerError::OutOfRange {
            requested: TimeMs(9_000),
            duration: info.duration,
        })
    );
}

#[test]
fn unsupported_file_is_an_error_not_a_panic() {
    let path = std::env::temp_dir().join(format!("vaio-not-video-{}.mp4", std::process::id()));
    std::fs::write(&path, "this is not a video").unwrap();
    let mut player = player();
    assert!(matches!(
        player.load(&path),
        Err(PlayerError::Unsupported(_))
    ));
    assert!(player.current_frame().is_none());
    assert_eq!(player.seek(TimeMs(0)), Err(PlayerError::NotLoaded));
}

#[test]
fn dropping_the_player_stops_the_render_thread() {
    let mut player = player();
    player.load(fixture()).unwrap();
    player.seek(TimeMs(1_000)).unwrap();
    let frame = player.current_frame().unwrap();
    let pixels = Arc::downgrade(&frame.rgba);
    drop(frame);
    assert!(pixels.upgrade().is_some());
    let started = Instant::now();
    drop(player);
    assert!(started.elapsed() < Duration::from_secs(5));
    // The render thread owns the latest-frame slot for its entire lifetime.
    // Its final buffer must be released synchronously, before Drop returns.
    assert!(
        pixels.upgrade().is_none(),
        "render thread still owns its frame slot"
    );
}

#[test]
fn audio_report_of_a_fixture_with_sound_names_a_decoder() {
    let mut player = player();
    player.load(fixture()).unwrap();
    player.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    let report = loop {
        let report = player.audio_report().expect("mpv player reports audio");
        if report.codec.is_some() || Instant::now() >= deadline {
            break report;
        }
        thread::sleep(Duration::from_millis(50));
    };
    player.pause();
    assert!(report.codec.is_some(), "{report:?}");
    assert_eq!(report.output.as_deref(), Some("null"), "{report:?}");
    assert!(report.params.is_some(), "{report:?}");
}

/// A clip whose demuxer does not report the picture size (MPEG-4 part 2 in MP4 is one).
#[test]
fn a_video_whose_demuxer_gives_no_picture_size_still_loads_with_the_decoded_size() {
    let path = std::env::temp_dir().join(format!("vaio-mpeg4-{}.mp4", std::process::id()));
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=25")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "2", "-c:v", "mpeg4", "-c:a", "aac"])
        .arg(&path)
        .output()
        .expect("generate fixture with ffmpeg");
    assert!(output.status.success());
    let mut player = player();
    let info = player.load(&path).unwrap();
    let video = info.video.unwrap();
    assert_eq!((video.width, video.height), (320, 240));
    std::fs::remove_file(&path).ok();
}

#[test]
fn set_muted_is_reported_by_is_muted_and_can_be_undone() {
    let mut player = player();
    assert!(!player.is_muted());
    player.set_muted(true);
    assert!(player.is_muted());
    player.load(fixture()).unwrap();
    player.set_muted(false);
    assert!(!player.is_muted());
}

fn clip(name: &str, rate: u32, seconds: u32) -> PathBuf {
    let path = std::env::temp_dir().join(format!("vaio-{name}-{}.mp4", std::process::id()));
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=320x240:rate={rate}"))
        .args(["-t", &seconds.to_string(), "-c:v", "libx264"])
        .args(["-pix_fmt", "yuv420p", "-g", "10"])
        .arg(&path)
        .output()
        .expect("generate fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    path
}

#[test]
fn seek_between_frames_of_a_10_fps_clip_returns_quickly_near_the_target() {
    let path = clip("10fps", 10, 5);
    let mut player = player();
    player.load(&path).unwrap();
    let started = Instant::now();
    player.seek(TimeMs(2_050)).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert!(
        player.position().0.abs_diff(2_050) <= 100,
        "{:?}",
        player.position()
    );
    assert!(player.current_frame().is_some());
    std::fs::remove_file(&path).ok();
}

#[test]
fn seek_to_the_end_of_a_24_fps_clip_lands_on_the_last_frame() {
    let path = clip("24fps", 24, 3);
    let mut player = player();
    let info = player.load(&path).unwrap();
    for target in [info.duration, TimeMs(info.duration.0.saturating_sub(10))] {
        let started = Instant::now();
        player.seek(target).unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(player.position().0.abs_diff(info.duration.0) <= 100);
        assert!(player.current_frame().is_some());
    }
    std::fs::remove_file(&path).ok();
}

fn ffmpeg(args: &[&str]) {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .output()
        .expect("generate fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn assert_end_seek_stays_loaded(player: &mut MpvPlayer, duration: TimeMs) {
    for target in [duration, TimeMs(duration.0.saturating_sub(10))] {
        let started = Instant::now();
        player.seek(target).unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(player.current_frame().is_some());
        assert!(
            player.position().0.abs_diff(duration.0) <= 1_000,
            "{:?} vs {duration:?}",
            player.position()
        );
    }
}

#[test]
fn seek_to_the_end_of_a_clip_whose_audio_outlasts_its_video_settles_quickly() {
    let path = std::env::temp_dir().join(format!("vaio-long-audio-{}.mp4", std::process::id()));
    let out = path.to_str().unwrap();
    ffmpeg(&[
        "-f",
        "lavfi",
        "-t",
        "2",
        "-i",
        "testsrc2=size=320x240:rate=24",
        "-f",
        "lavfi",
        "-t",
        "5",
        "-i",
        "sine=frequency=440:sample_rate=48000",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "10",
        "-c:a",
        "aac",
        out,
    ]);
    let mut player = player();
    let info = player.load(&path).unwrap();
    assert!(info.duration.0 >= 4_000, "{info:?}");
    assert_end_seek_stays_loaded(&mut player, info.duration);
    assert!(player.seek(TimeMs(info.duration.0 + 1)).is_err());
    std::fs::remove_file(&path).ok();
}

#[test]
fn seek_to_the_end_of_a_clip_without_a_container_frame_rate_settles_quickly() {
    let path = std::env::temp_dir().join(format!("vaio-nofps-{}.ts", std::process::id()));
    let out = path.to_str().unwrap();
    ffmpeg(&[
        "-f",
        "lavfi",
        "-t",
        "3",
        "-i",
        "testsrc2=size=320x240:rate=15",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "10",
        "-f",
        "mpegts",
        out,
    ]);
    let mut player = player();
    let info = player.load(&path).unwrap();
    assert_end_seek_stays_loaded(&mut player, info.duration);
    std::fs::remove_file(&path).ok();
}
