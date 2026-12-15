//! The preview worker: owns the mpv player on a blocking thread and answers UI commands.
use crate::diagnostics::record_audio;
use gpui_kit::component::slider::{SliderEvent, SliderValue};
use gpui_kit::{Image, ImageFormat, RenderImage, SvgRenderer};
use std::{
    path::Path,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use tokio::sync::watch;
use vaio_core::{
    domain::{audio_report::AudioReport, media::MediaInfo, time::TimeMs},
    ports::player::{Frame, VideoPlayer},
};
use vaio_media::player::MpvPlayer;

#[derive(Clone)]
pub(super) struct Snapshot {
    pub(super) image: Option<Arc<RenderImage>>,
    pub(super) position: TimeMs,
    pub(super) duration: TimeMs,
    pub(super) loaded: bool,
    pub(super) playing: bool,
    pub(super) failed: bool,
    /// The audio output failed; playback keeps running on a silent output.
    pub(super) audio_error: bool,
    pub(super) seek_id: u64,
}
/// A picture is the same only when it is the same allocation: pixels are never compared.
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        // Naming every field makes a new one a compile error here until it is compared.
        let Self {
            image,
            position,
            duration,
            loaded,
            playing,
            failed,
            audio_error,
            seek_id,
        } = self;
        image.as_ref().map(Arc::as_ptr) == other.image.as_ref().map(Arc::as_ptr)
            && (*position, *duration, *seek_id) == (other.position, other.duration, other.seek_id)
            && (*loaded, *playing, *failed, *audio_error)
                == (other.loaded, other.playing, other.failed, other.audio_error)
    }
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            image: None,
            position: TimeMs(0),
            duration: TimeMs(0),
            loaded: false,
            playing: false,
            failed: false,
            audio_error: false,
            seek_id: 0,
        }
    }
}

pub(super) enum Command {
    Toggle,
    Seek { id: u64, target: TimeMs },
    Mute(bool),
    RetryAudio,
}

/// The seek target for a slider event: live while dragging (`Change`) and on `Release`.
/// The slider runs 0..=1000; the target is that fraction of the duration.
pub(super) fn seek_for(event: &SliderEvent, duration: TimeMs) -> Option<TimeMs> {
    let (SliderEvent::Change(SliderValue::Single(value))
    | SliderEvent::Release(SliderValue::Single(value))) = event
    else {
        return None;
    };
    let fraction = f64::from(*value).clamp(0., 1000.) / 1000.;
    Some(TimeMs((duration.0 as f64 * fraction) as u64))
}

/// Loads the file, then applies the saved mute state so a new file keeps the user's choice.
pub(super) fn open(
    player: &mut dyn VideoPlayer,
    path: &Path,
    muted: bool,
) -> Result<MediaInfo, String> {
    let info = player.load(path).map_err(|error| format!("{error:?}"))?;
    if muted {
        player.set_muted(true);
    }
    Ok(info)
}

/// Whether the audio output failed: after three seconds with a source that has audio, the
/// report names no output (missing, empty or `null`), or no report exists at all.
pub(super) fn audio_failed(
    report: Option<&AudioReport>,
    waited: Duration,
    has_audio: bool,
) -> bool {
    if !has_audio || waited <= Duration::from_secs(3) {
        return false;
    }
    match report {
        None => true,
        Some(report) => matches!(report.output.as_deref(), None | Some("") | Some("null")),
    }
}

/// Applies a batch of commands in order. Play, pause and mute act at once; only the newest
/// seek target runs, so a fast drag never queues stale seeks (latest wins).
pub(super) fn apply(
    player: &mut dyn VideoPlayer,
    snapshot: &mut Snapshot,
    commands: impl IntoIterator<Item = Command>,
    waiting_for_audio: &mut Option<Instant>,
) -> Result<(), String> {
    let mut seek = None;
    for command in commands {
        match command {
            Command::Toggle => {
                if !snapshot.playing && player.at_end() {
                    if let Err(error) = player.seek(TimeMs(0)) {
                        eprintln!("Preview restart seek to 0 ms failed: {error:?}");
                    }
                }
                snapshot.playing = !snapshot.playing;
                if snapshot.playing {
                    player.play();
                    // A failed output stays silent until a retry, which starts its own wait.
                    if !snapshot.audio_error {
                        *waiting_for_audio = Some(Instant::now());
                    }
                } else {
                    player.pause();
                    *waiting_for_audio = None;
                }
            }
            Command::Seek { id, target } => seek = Some((id, target)),
            Command::Mute(muted) => player.set_muted(muted),
            Command::RetryAudio => {
                player.retry_audio();
                snapshot.audio_error = false;
                // Not playing: the next Play starts the wait.
                *waiting_for_audio = snapshot.playing.then(Instant::now);
            }
        }
    }
    if let Some((id, target)) = seek {
        // A seek that fails or times out is soft: keep the last shown frame and the loaded
        // preview, and acknowledge the id so the UI shows the position it really has.
        if let Err(error) = player.seek(target) {
            eprintln!("Preview seek to {} ms failed: {error:?}", target.0);
        }
        snapshot.seek_id = id;
    }
    Ok(())
}

/// Sends `snapshot` to the view only when it differs from the last one, so an idle preview
/// is never redrawn. Returns `false` when the view no longer listens.
pub(super) fn publish(sender: &watch::Sender<Snapshot>, snapshot: &Snapshot) -> bool {
    sender.send_if_modified(|sent| {
        let changed = sent != snapshot;
        if changed {
            sent.clone_from(snapshot);
        }
        changed
    });
    !sender.is_closed()
}

/// Updates `snapshot` from `player` for one worker loop iteration.
pub(super) fn tick(
    player: &mut dyn VideoPlayer,
    snapshot: &mut Snapshot,
    pixels: &mut Option<Arc<[u8]>>,
    waiting_for_audio: &mut Option<Instant>,
    has_audio: bool,
    svg: &SvgRenderer,
) -> Result<(), String> {
    // An ended clip has no running output to judge.
    if player.at_end() {
        *waiting_for_audio = None;
    }
    if let Some(since) = *waiting_for_audio {
        let waited = since.elapsed();
        let report = player.audio_report();
        // A decoder alone is no verdict: a dead output is only known after three seconds.
        let working = report.as_ref().is_some_and(|report| {
            report.codec.is_some()
                && !matches!(report.output.as_deref(), None | Some("") | Some("null"))
        });
        if working || waited > Duration::from_secs(3) {
            snapshot.audio_error = audio_failed(report.as_ref(), waited, has_audio);
            if snapshot.audio_error {
                player.silence_audio();
            }
            if let Some(report) = report {
                record_audio(report);
            }
            *waiting_for_audio = None;
        }
    }
    if let Some(frame) = player.current_frame() {
        if !pixels
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, &frame.rgba))
        {
            snapshot.image = Some(frame_image(&frame, svg.clone())?);
            *pixels = Some(frame.rgba);
        }
    }
    snapshot.position = player.position();
    if player.at_end() {
        snapshot.playing = false;
    }
    Ok(())
}

/// The mpv log file named by the `VAIO_MPV_LOG` opt-in; an empty value or none keeps logging off.
fn mpv_log_path(value: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    value
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
}

pub(super) fn playback(
    path: &Path,
    audio: bool,
    muted: bool,
    receiver: mpsc::Receiver<Command>,
    sender: &watch::Sender<Snapshot>,
    svg: SvgRenderer,
) -> Result<(), String> {
    let mut player = MpvPlayer::new(640, 360).map_err(|error| format!("{error:?}"))?;
    if !audio {
        player = player
            .with_audio(false)
            .map_err(|error| format!("{error:?}"))?;
    }
    if let Some(log) = mpv_log_path(std::env::var_os("VAIO_MPV_LOG")) {
        player = player
            .with_log_file(&log)
            .map_err(|error| format!("{error:?}"))?;
    }
    let info = open(&mut player, path, muted)?;
    // Without sound the output is `null` on purpose, so it is never an audio failure.
    let has_audio = audio && !info.audio.is_empty();
    let mut snapshot = Snapshot {
        loaded: true,
        duration: info.duration,
        ..Snapshot::default()
    };
    let mut pixels: Option<Arc<[u8]>> = None;
    if let Some(report) = player.audio_report() {
        record_audio(report);
    }
    // The decoder and the output start with playback, so the report is read again after Play
    // until a decoder is named (at most 3 seconds) and kept for "Copy information for support".
    let mut waiting_for_audio: Option<Instant> = None;
    loop {
        tick(
            &mut player,
            &mut snapshot,
            &mut pixels,
            &mut waiting_for_audio,
            has_audio,
            &svg,
        )?;
        if !publish(sender, &snapshot) {
            return Ok(());
        }
        let command = match receiver.recv_timeout(Duration::from_millis(33)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        let commands = std::iter::once(command).chain(receiver.try_iter());
        apply(&mut player, &mut snapshot, commands, &mut waiting_for_audio)?;
    }
}

/// GPUI Kit exposes the BMP decoder but not its image::Frame type.
/// Decode a top-down, uncompressed bitmap on the worker, as in the player spike.
#[cfg(test)]
pub(super) fn test_snap(
    pos: u64,
    seek_id: u64,
    playing: bool,
    image: Option<Arc<RenderImage>>,
) -> Snapshot {
    Snapshot {
        loaded: true,
        playing,
        duration: TimeMs(25_000),
        position: TimeMs(pos),
        seek_id,
        image,
        ..Snapshot::default()
    }
}

#[cfg(test)]
pub(super) fn test_frame(r: u8, svg: SvgRenderer) -> Arc<RenderImage> {
    let frame = Frame {
        width: 1,
        height: 1,
        rgba: Arc::from([r, 0, 0, 255]),
        position: TimeMs(0),
    };
    frame_image(&frame, svg).unwrap()
}

fn frame_image(frame: &Frame, svg: SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let mut bmp = vec![0_u8; 54 + frame.rgba.len()];
    let bytes = u32::try_from(bmp.len()).map_err(|error| error.to_string())?;
    let width = i32::try_from(frame.width).map_err(|error| error.to_string())?;
    let height = i32::try_from(frame.height).map_err(|error| error.to_string())?;
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&bytes.to_le_bytes());
    bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&width.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-height).to_le_bytes());
    bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
    for (source, target) in frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bmp[54..].as_chunks_mut::<4>().0.iter_mut())
    {
        target.copy_from_slice(&[source[2], source[1], source[0], 255]);
    }
    Image::from_bytes(ImageFormat::Bmp, bmp)
        .to_image_data(svg)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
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
        let path =
            std::env::temp_dir().join(format!("vaio-preview-{name}-{}.mp4", std::process::id()));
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
    fn audio_failed_injected_output_keeps_the_position_advancing(
        cx: &mut gpui_kit::TestAppContext,
    ) {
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

    fn run(player: &mut Recorder, commands: Vec<Command>) -> Snapshot {
        let mut waiting = None;
        let mut snapshot = Snapshot::default();
        apply(player, &mut snapshot, commands, &mut waiting).unwrap();
        snapshot
    }

    #[test]
    fn mute_command_reaches_the_player() {
        let mut player = Recorder::default();
        let snapshot = run(&mut player, vec![Command::Mute(true), Command::Mute(false)]);
        assert_eq!(player.calls, ["mute true", "mute false"]);
        assert_eq!(snapshot.seek_id, 0);
    }

    #[test]
    fn a_worker_started_muted_mutes_after_load() {
        let mut player = Recorder::default();
        open(&mut player, Path::new("a.mp4"), true).unwrap();
        assert_eq!(player.calls, ["load", "mute true"]);
        let mut player = Recorder::default();
        open(&mut player, Path::new("a.mp4"), false).unwrap();
        assert_eq!(player.calls, ["load"]);
    }

    #[test]
    fn only_the_newest_queued_seek_runs_and_records_its_id() {
        let mut player = Recorder::default();
        let snapshot = run(
            &mut player,
            vec![
                Command::Seek {
                    id: 1,
                    target: TimeMs(1),
                },
                Command::Mute(true),
                Command::Seek {
                    id: 2,
                    target: TimeMs(9),
                },
            ],
        );
        assert_eq!(player.calls, ["mute true", "seek 9"]);
        assert_eq!(snapshot.seek_id, 2);
    }

    #[test]
    fn change_and_release_both_give_a_seek_target() {
        let duration = TimeMs(10_000);
        let change = SliderEvent::Change(SliderValue::Single(250.));
        let release = SliderEvent::Release(SliderValue::Single(1000.));
        assert_eq!(seek_for(&change, duration), Some(TimeMs(2_500)));
        assert_eq!(seek_for(&release, duration), Some(TimeMs(10_000)));
    }

    #[test]
    fn a_seek_that_fails_keeps_the_preview_and_acknowledges_the_seek() {
        let mut player = Recorder {
            fail_seek: true,
            ..Recorder::default()
        };
        let mut waiting = None;
        let mut snapshot = Snapshot {
            loaded: true,
            ..Snapshot::default()
        };
        let commands = vec![Command::Seek {
            id: 7,
            target: TimeMs(9),
        }];
        assert!(apply(&mut player, &mut snapshot, commands, &mut waiting).is_ok());
        assert!(snapshot.loaded && !snapshot.failed);
        assert_eq!(snapshot.seek_id, 7);
    }

    #[gpui_kit::test]
    fn one_worker_tick_at_end_clears_playing_and_keeps_image(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let image = test_frame(42, svg.clone());
        let mut snapshot = test_snap(10_000, 0, true, Some(image.clone()));
        let mut player = Recorder {
            at_end: true,
            ..Recorder::default()
        };
        let mut pixels = None;
        let mut waiting = None;
        tick(
            &mut player,
            &mut snapshot,
            &mut pixels,
            &mut waiting,
            false,
            &svg,
        )
        .unwrap();
        assert!(!snapshot.playing);
        assert!(Arc::ptr_eq(snapshot.image.as_ref().unwrap(), &image));
    }

    #[test]
    fn toggle_at_end_seeks_to_zero_and_plays() {
        let mut player = Recorder {
            at_end: true,
            ..Recorder::default()
        };
        let mut snapshot = Snapshot {
            loaded: true,
            playing: false,
            ..Snapshot::default()
        };
        let mut waiting = None;
        apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
        assert!(snapshot.playing);
        assert!(!player.at_end());
        assert_eq!(player.calls, ["seek 0", "play"]);
    }
}

#[cfg(test)]
mod mpv_log_tests {
    use super::mpv_log_path;
    use std::ffi::OsString;

    #[test]
    fn no_mpv_log_path_without_the_opt_in_variable() {
        assert_eq!(mpv_log_path(None), None);
    }

    #[test]
    fn an_empty_opt_in_variable_does_not_enable_the_mpv_log() {
        assert_eq!(mpv_log_path(Some(OsString::new())), None);
    }

    #[test]
    fn a_set_opt_in_variable_names_the_mpv_log_file() {
        assert_eq!(
            mpv_log_path(Some(OsString::from("/tmp/mpv.log"))),
            Some(std::path::PathBuf::from("/tmp/mpv.log"))
        );
    }
}
