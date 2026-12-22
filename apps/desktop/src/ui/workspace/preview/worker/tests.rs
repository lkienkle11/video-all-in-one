use super::*;
use vaio_core::ports::player::PlayerError;

fn report_with_output(output: Option<&str>) -> AudioReport {
    AudioReport {
        codec: Some("aac".into()),
        params: None,
        output: output.map(str::to_owned),
        device: None,
    }
}

#[test]
fn audio_failed_when_no_report_after_three_seconds() {
    assert!(audio_failed(None, Duration::from_millis(3100), true));
}

#[test]
fn audio_failed_when_output_missing_or_null_after_three_seconds() {
    let waited = Duration::from_millis(3100);
    assert!(audio_failed(Some(&report_with_output(None)), waited, true));
    assert!(audio_failed(
        Some(&report_with_output(Some("null"))),
        waited,
        true
    ));
}

#[test]
fn audio_not_failed_when_output_named_or_still_waiting() {
    assert!(!audio_failed(
        Some(&report_with_output(Some("coreaudio"))),
        Duration::from_millis(3100),
        true
    ));
    assert!(!audio_failed(None, Duration::from_secs(2), true));
    assert!(!audio_failed(None, Duration::from_millis(3100), false));
}

#[derive(Default)]
struct Recorder {
    calls: Vec<String>,
    fail_seek: bool,
    at_end: bool,
    output: Option<String>,
}
impl VideoPlayer for Recorder {
    fn load(&mut self, _: &Path) -> Result<MediaInfo, PlayerError> {
        self.calls.push("load".into());
        Ok(MediaInfo {
            duration: TimeMs(10_000),
            container: "fake".into(),
            file_size: None,
            bit_rate: None,
            video: None,
            audio: vec![],
            subtitles: Vec::new(),
        })
    }
    fn play(&mut self) {
        self.calls.push("play".into());
    }
    fn pause(&mut self) {
        self.calls.push("pause".into());
    }
    fn set_muted(&mut self, muted: bool) {
        self.calls.push(format!("mute {muted}"));
    }
    fn seek(&mut self, to: TimeMs) -> Result<(), PlayerError> {
        self.calls.push(format!("seek {}", to.0));
        if self.fail_seek {
            return Err(PlayerError::Backend("timed out".into()));
        }
        if to == TimeMs(0) {
            self.at_end = false;
        }
        Ok(())
    }
    fn position(&self) -> TimeMs {
        TimeMs(0)
    }
    fn at_end(&self) -> bool {
        self.at_end
    }
    fn current_frame(&self) -> Option<Frame> {
        None
    }
    fn audio_report(&self) -> Option<AudioReport> {
        Some(report_with_output(self.output.as_deref()))
    }
    fn silence_audio(&mut self) {
        self.calls.push("silence".into());
        self.output = Some("null".into());
    }
    fn retry_audio(&mut self) {
        self.calls.push("retry".into());
        self.output = Some("coreaudio".into());
    }
}

fn long_ago() -> Option<Instant> {
    Instant::now().checked_sub(Duration::from_millis(3100))
}

#[gpui_kit::test]
fn audio_failed_output_is_silenced_until_a_retry_clears_it(cx: &mut gpui_kit::TestAppContext) {
    let svg = cx.update(|cx| cx.svg_renderer());
    let mut player = Recorder::default();
    let mut snapshot = Snapshot::default();
    let mut pixels = None;
    // A named decoder with no output yet is not a verdict: keep waiting.
    let mut waiting = Some(Instant::now());
    tick(
        &mut player,
        &mut snapshot,
        &mut pixels,
        &mut waiting,
        true,
        &svg,
    )
    .unwrap();
    assert!(waiting.is_some());

    waiting = long_ago();
    tick(
        &mut player,
        &mut snapshot,
        &mut pixels,
        &mut waiting,
        true,
        &svg,
    )
    .unwrap();
    assert!(snapshot.audio_error);
    assert_eq!(player.calls, ["silence"]);

    // Play again stays on the silent output and keeps the error.
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(snapshot.audio_error && waiting.is_none());

    apply(
        &mut player,
        &mut snapshot,
        [Command::RetryAudio],
        &mut waiting,
    )
    .unwrap();
    assert!(!snapshot.audio_error && waiting.is_some());
    tick(
        &mut player,
        &mut snapshot,
        &mut pixels,
        &mut waiting,
        true,
        &svg,
    )
    .unwrap();
    assert!(!snapshot.audio_error && waiting.is_none());
    assert_eq!(player.calls, ["silence", "play", "retry"]);
}

#[test]
fn audio_wait_is_cancelled_by_pause_and_started_again_by_play() {
    let mut player = Recorder::default();
    let mut snapshot = Snapshot::default();
    let mut waiting = None;
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(waiting.is_some());
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(waiting.is_none());
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(waiting.is_some());
}

#[gpui_kit::test]
fn audio_wait_is_cancelled_when_the_clip_ends(cx: &mut gpui_kit::TestAppContext) {
    let svg = cx.update(|cx| cx.svg_renderer());
    let mut player = Recorder {
        at_end: true,
        ..Recorder::default()
    };
    let mut snapshot = test_snap(10_000, 0, true, None);
    let mut pixels = None;
    let mut waiting = long_ago();
    tick(
        &mut player,
        &mut snapshot,
        &mut pixels,
        &mut waiting,
        true,
        &svg,
    )
    .unwrap();
    assert!(waiting.is_none() && !snapshot.audio_error);
    assert!(player.calls.is_empty(), "{:?}", player.calls);
}

#[test]
fn audio_retry_while_not_playing_waits_for_the_next_play() {
    let mut player = Recorder::default();
    let mut snapshot = Snapshot {
        audio_error: true,
        ..Snapshot::default()
    };
    let mut waiting = None;
    apply(
        &mut player,
        &mut snapshot,
        [Command::RetryAudio],
        &mut waiting,
    )
    .unwrap();
    assert!(!snapshot.audio_error && waiting.is_none());
    assert_eq!(player.calls, ["retry"]);
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(waiting.is_some());
}

fn clip_with_sound(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("vaio-preview-{name}-{}.mp4", std::process::id()));
    let status = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=25")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "12", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&path)
        .status()
        .expect("generate fixture with ffmpeg");
    assert!(status.success());
    path
}

#[gpui_kit::test]
fn a_preview_opened_without_sound_reports_no_audio_error(cx: &mut gpui_kit::TestAppContext) {
    let svg = cx.update(|cx| cx.svg_renderer());
    let path = clip_with_sound("silent");
    let (commands, receiver) = mpsc::channel();
    let (sender, snapshots) = watch::channel(Snapshot::default());
    let driver = std::thread::spawn(move || {
        commands.send(Command::Toggle).unwrap();
        std::thread::sleep(Duration::from_millis(4500));
        let snapshot = snapshots.borrow().clone();
        (snapshot.playing, snapshot.audio_error)
    });
    // Returns once the driver drops the command sender.
    playback(&path, false, false, receiver, &sender, svg).unwrap();
    assert_eq!(driver.join().unwrap(), (true, false));
}

#[gpui_kit::test]
fn audio_failed_injected_output_keeps_the_position_advancing(cx: &mut gpui_kit::TestAppContext) {
    let svg = cx.update(|cx| cx.svg_renderer());
    let mut player = MpvPlayer::new(160, 120).unwrap();
    player.set_audio_output("vaio-invalid").unwrap();
    player.load(&clip_with_sound("dead-ao")).unwrap();
    let mut snapshot = Snapshot::default();
    let mut pixels = None;
    let mut waiting = None;
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    while waiting.is_some() && Instant::now() < deadline {
        tick(
            &mut player,
            &mut snapshot,
            &mut pixels,
            &mut waiting,
            true,
            &svg,
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(33));
    }
    assert!(snapshot.audio_error);
    let before = player.position();
    std::thread::sleep(Duration::from_millis(1000));
    assert!(player.position().0 >= before.0 + 500, "{before:?}");
    assert_eq!(
        player.audio_report().unwrap().output.as_deref(),
        Some("null")
    );
}

include!("command_tests.rs");
