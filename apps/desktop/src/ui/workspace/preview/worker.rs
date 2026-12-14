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
    domain::{media::MediaInfo, time::TimeMs},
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
            seek_id,
        } = self;
        image.as_ref().map(Arc::as_ptr) == other.image.as_ref().map(Arc::as_ptr)
            && (*position, *duration, *seek_id) == (other.position, other.duration, other.seek_id)
            && (*loaded, *playing, *failed) == (other.loaded, other.playing, other.failed)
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
            seek_id: 0,
        }
    }
}

pub(super) enum Command {
    Toggle,
    Seek { id: u64, target: TimeMs },
    Mute(bool),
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
                    *waiting_for_audio = Some(Instant::now());
                } else {
                    player.pause();
                }
            }
            Command::Seek { id, target } => seek = Some((id, target)),
            Command::Mute(muted) => player.set_muted(muted),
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
    player: &dyn VideoPlayer,
    snapshot: &mut Snapshot,
    pixels: &mut Option<Arc<[u8]>>,
    waiting_for_audio: &mut Option<Instant>,
    svg: &SvgRenderer,
) -> Result<(), String> {
    if let Some(since) = *waiting_for_audio {
        if let Some(report) = player.audio_report() {
            if report.codec.is_some() || since.elapsed() > Duration::from_secs(3) {
                record_audio(report);
                *waiting_for_audio = None;
            }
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
    let info = open(&mut player, path, muted)?;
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
            &player,
            &mut snapshot,
            &mut pixels,
            &mut waiting_for_audio,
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

    #[derive(Default)]
    struct Recorder {
        calls: Vec<String>,
        fail_seek: bool,
        at_end: bool,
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
        let player = Recorder {
            at_end: true,
            ..Recorder::default()
        };
        let mut pixels = None;
        let mut waiting = None;
        tick(&player, &mut snapshot, &mut pixels, &mut waiting, &svg).unwrap();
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
