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
mod tests;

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
