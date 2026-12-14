//! Unit tests of the seek tolerance and the end-seek settle rule.
use super::*;

#[test]
fn the_tolerance_follows_the_frame_rate_within_bounds() {
    let long = TimeMs(60_000);
    assert_eq!(frame_tolerance_ms(Some(25.), long), 40);
    assert_eq!(frame_tolerance_ms(Some(10.), long), 100);
    assert_eq!(frame_tolerance_ms(Some(24.), long), 42);
    assert_eq!(frame_tolerance_ms(Some(120.), long), 40);
}

#[test]
fn a_very_low_frame_rate_is_capped_by_250_ms_and_a_fifth_of_the_clip() {
    assert_eq!(frame_tolerance_ms(Some(0.2), TimeMs(60_000)), 250);
    assert_eq!(frame_tolerance_ms(Some(0.2), TimeMs(1_000)), 200);
    assert_eq!(frame_tolerance_ms(Some(0.05), TimeMs(60_000)), 40);
}

#[test]
fn a_missing_or_malformed_frame_rate_falls_back_to_40_ms() {
    let long = TimeMs(60_000);
    for fps in [
        None,
        Some(0.),
        Some(-5.),
        Some(f64::NAN),
        Some(f64::INFINITY),
        Some(1e-308),
        Some(1e12),
    ] {
        assert_eq!(frame_tolerance_ms(fps, long), 40, "{fps:?}");
    }
}

#[test]
fn a_frame_that_stays_far_from_a_normal_seek_target_never_settles() {
    let t0 = Instant::now();
    let mut settle = Settle::new(false);
    for ms in (0..2_000).step_by(10) {
        let now = t0 + Duration::from_millis(ms);
        assert!(!settle.observe(now, t0, Some(TimeMs(0)), true));
    }
}

#[test]
fn an_end_seek_settles_after_200_ms_of_the_same_frame_and_position() {
    let t0 = Instant::now();
    let mut settle = Settle::new(true);
    assert!(!settle.observe(t0, t0, Some(TimeMs(2_000)), true));
    assert!(!settle.observe(
        t0 + Duration::from_millis(199),
        t0,
        Some(TimeMs(2_000)),
        true
    ));
    assert!(settle.observe(
        t0 + Duration::from_millis(200),
        t0,
        Some(TimeMs(2_000)),
        true
    ));
}

#[test]
fn a_new_frame_or_position_restarts_the_settle_count() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut settle = Settle::new(true);
    assert!(!settle.observe(t0, t0, Some(TimeMs(2_000)), true));
    // A new frame arrives just before the 200 ms mark: the count starts over.
    assert!(!settle.observe(t0 + ms(199), t0 + ms(150), Some(TimeMs(2_000)), true));
    assert!(!settle.observe(t0 + ms(250), t0 + ms(150), Some(TimeMs(2_000)), true));
    // A moved position restarts it too.
    assert!(!settle.observe(t0 + ms(300), t0 + ms(150), Some(TimeMs(2_040)), true));
    assert!(!settle.observe(t0 + ms(499), t0 + ms(150), Some(TimeMs(2_040)), true));
    assert!(settle.observe(t0 + ms(500), t0 + ms(150), Some(TimeMs(2_040)), true));
}

#[test]
fn an_end_seek_needs_a_known_position_and_a_fresh_frame() {
    let t0 = Instant::now();
    let mut settle = Settle::new(true);
    for ms in (0..1_000).step_by(10) {
        let now = t0 + Duration::from_millis(ms);
        assert!(!settle.observe(now, t0, None, true));
        assert!(!settle.observe(now, t0, Some(TimeMs(2_000)), false));
    }
}

#[test]
fn only_a_seek_at_or_near_the_end_is_an_end_seek() {
    let clip = TimeMs(20_000);
    assert!(!is_end_seek(TimeMs(0), clip, 40));
    assert!(!is_end_seek(TimeMs(19_900), clip, 40));
    assert!(is_end_seek(TimeMs(19_920), clip, 40));
    assert!(is_end_seek(clip, clip, 40));
    assert!(is_end_seek(TimeMs(20_001), clip, 40));
}

#[test]
fn the_tolerance_never_drops_below_40_ms_even_for_a_tiny_clip() {
    assert_eq!(frame_tolerance_ms(Some(25.), TimeMs(100)), 40);
    assert_eq!(frame_tolerance_ms(Some(25.), TimeMs(4)), 40);
    assert_eq!(frame_tolerance_ms(None, TimeMs(0)), 40);
}

#[test]
fn playing_to_the_end_sets_at_end_and_keeps_last_frame() {
    let clip = std::env::temp_dir().join(format!("vaio-at-end-{}.mp4", std::process::id()));
    let output = std::process::Command::new("ffmpeg")
        .args(
            "-v error -nostdin -y -f lavfi -i testsrc2=size=64x48:rate=10 -t 1".split_whitespace(),
        )
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
        ])
        .arg(&clip)
        .output()
        .expect("generate short fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut player = MpvPlayer::new(64, 48).unwrap().with_audio(false).unwrap();
    assert!(!player.at_end());
    player.load(&clip).unwrap();
    assert!(!player.at_end());
    player.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !player.at_end() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        player.at_end(),
        "player should report at_end() after playing to EOF"
    );
    let frame = player
        .current_frame()
        .expect("last frame should stay available at end");
    let has_non_black = frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0);
    assert!(has_non_black, "last frame at EOF must not be black");
    player.seek(TimeMs(0)).unwrap();
    assert!(!player.at_end(), "seeking to 0 must clear at_end()");
    std::fs::remove_file(&clip).ok();
}

#[test]
fn replay_at_end_seeks_promptly_when_video_starts_after_audio() {
    let clip =
        std::env::temp_dir().join(format!("vaio-late-video-at-end-{}.mp4", std::process::id()));
    let output = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "lavfi",
            "-t",
            "7",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-itsoffset",
            "4",
            "-f",
            "lavfi",
            "-t",
            "3",
            "-i",
            "testsrc2=size=64x48:rate=10",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ])
        .arg(&clip)
        .output()
        .expect("generate late-video fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut player = MpvPlayer::new(64, 48).unwrap().with_audio(false).unwrap();
    player.load(&clip).unwrap();
    player.seek(TimeMs(6_500)).unwrap();
    player.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !player.at_end() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        player.at_end(),
        "player should report at_end() after playing to EOF"
    );
    let started = Instant::now();
    let seek_result = player.seek(TimeMs(0));
    let elapsed = started.elapsed();
    std::fs::remove_file(&clip).ok();
    assert!(seek_result.is_ok(), "seek(0) failed: {seek_result:?}");
    assert!(elapsed < Duration::from_secs(2), "seek(0) took {elapsed:?}");
    assert!(!player.at_end(), "seeking to 0 must clear at_end()");
}

#[test]
fn at_end_clears_when_a_seek_moves_playback_but_times_out() {
    let clip = std::env::temp_dir().join(format!("vaio-seek-timeout-{}.mp4", std::process::id()));
    let output = std::process::Command::new("ffmpeg")
        .args("-v error -nostdin -y -f lavfi -t 7 -i sine=frequency=440".split_whitespace())
        .args("-itsoffset 4 -f lavfi -t 3 -i testsrc2=size=64x48:rate=10".split_whitespace())
        .args("-c:v libx264 -pix_fmt yuv420p -preset ultrafast -c:a aac".split_whitespace())
        .arg(&clip)
        .output()
        .expect("generate late-video fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut player = MpvPlayer::new(64, 48).unwrap().with_audio(false).unwrap();
    let info = player.load(&clip).unwrap();
    player.seek(info.duration).unwrap();
    assert!(player.at_end());
    let end_position = player.position();

    // A seek before the first picture can land too far from the requested time to settle.
    let seek_result = player.seek(TimeMs(1_000));
    std::fs::remove_file(&clip).ok();
    assert!(
        matches!(&seek_result, Err(PlayerError::Backend(message))
            if message == "no settled post-command frame within 5 seconds"),
        "expected a settle timeout: {seek_result:?}"
    );
    assert!(
        player.position() < end_position,
        "the seek should move playback"
    );
    assert!(!player.at_end(), "the old end marker should be cleared");
}

#[test]
fn at_end_waits_until_position_stops_advancing_when_audio_outlasts_video() {
    let clip = std::env::temp_dir().join(format!(
        "vaio-audio-longer-at-end-{}.mp4",
        std::process::id()
    ));
    let output = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "lavfi",
            "-t",
            "1",
            "-i",
            "testsrc2=size=64x48:rate=10",
            "-f",
            "lavfi",
            "-t",
            "2",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ])
        .arg(&clip)
        .output()
        .expect("generate audio-longer-than-video fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut player = MpvPlayer::new(64, 48).unwrap().with_audio(false).unwrap();
    player.load(&clip).unwrap();
    player.play();
    let deadline = Instant::now() + Duration::from_secs(6);
    while !player.at_end() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        player.at_end(),
        "player should report at_end() after playing to EOF"
    );
    let pos_at_end = player.position();
    let hold_until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < hold_until {
        thread::sleep(Duration::from_millis(20));
        assert!(
            player.at_end(),
            "at_end() must stay true once playback has finished"
        );
        assert_eq!(
            player.position(),
            pos_at_end,
            "position kept advancing after at_end() became true: {pos_at_end:?} -> {:?}",
            player.position()
        );
    }
    std::fs::remove_file(&clip).ok();
}

#[test]
fn seeking_to_the_end_while_paused_reports_at_end() {
    let clip = std::env::temp_dir().join(format!("vaio-seek-end-{}.mp4", std::process::id()));
    let output = std::process::Command::new("ffmpeg")
        .args(
            "-v error -nostdin -y -f lavfi -i testsrc2=size=64x48:rate=10 -t 1".split_whitespace(),
        )
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
        ])
        .arg(&clip)
        .output()
        .expect("generate short fixture with ffmpeg");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut player = MpvPlayer::new(64, 48).unwrap().with_audio(false).unwrap();
    let info = player.load(&clip).unwrap();
    player.seek(info.duration).unwrap();
    let pos_at_duration = player.position();
    let at_end_at_duration = player.at_end();
    player.seek(TimeMs(0)).unwrap();
    let at_end_at_zero = player.at_end();
    std::fs::remove_file(&clip).ok();
    assert!(
        at_end_at_duration,
        "player should report at_end() after seeking to duration while paused (pos={pos_at_duration:?}, duration={:?})",
        info.duration
    );
    assert!(!at_end_at_zero, "seeking to 0 must clear at_end()");
}

#[test]
fn with_log_file_creates_the_mpv_log_at_the_given_path() {
    let dir = std::env::temp_dir().join(format!("vaio-mpv-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("mpv.log");
    let _ = std::fs::remove_file(&path);
    let player = MpvPlayer::new(64, 48)
        .unwrap()
        .with_log_file(&path)
        .unwrap();
    drop(player);
    assert!(path.exists(), "mpv should create the log file at {path:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
