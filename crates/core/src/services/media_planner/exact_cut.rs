//! Lengths and arguments of the pieces of a merge. Every separately encoded file is padded or
//! rounded to whole frames, so the pieces are cut to shares of the running total and hold PCM:
//! the joined audio is then encoded once.

use std::ffi::OsString;

use crate::domain::media::{AudioStream, MediaInfo, VideoStream};
use crate::domain::segment::Segment;

/// Source read past the end of a piece, so that the filters never run out of picture or sound.
pub(super) const READ_AHEAD_MS: u64 = 500;

/// How long one piece of a merge is.
pub(super) struct Piece {
    /// Video frames and their rate, when the source has video with a known rate.
    frames: Option<(u64, u32, u32)>,
    /// Samples of each audio stream.
    samples: Vec<u64>,
    /// Length in microseconds.
    micros: u64,
}

fn rounded(value: u64, numerator: u64, denominator: u64) -> u64 {
    let wide = u128::from(value) * u128::from(numerator) + u128::from(denominator / 2);
    (wide / u128::from(denominator)) as u64
}

fn sample_rate(stream: &AudioStream) -> u32 {
    stream
        .sample_rate
        .filter(|&rate| rate > 0)
        .unwrap_or(48_000)
}

/// The pieces for `segments`. Rounding never adds up: each piece ends where the running total
/// of the requested lengths does, to the nearest frame.
pub(super) fn pieces(info: &MediaInfo, segments: &[Segment]) -> Vec<Piece> {
    let rate = info
        .video
        .as_ref()
        .and_then(|video| video.frame_rate)
        .filter(|&(num, den)| num > 0 && den > 0);
    let (mut asked, mut frames, mut micros) = (0, 0, 0);
    let mut samples = vec![0; info.audio.len()];
    segments
        .iter()
        .map(|segment| {
            asked += segment.len_ms();
            // The running end, as a count of `tick.1 / tick.0` seconds.
            let (count, tick) = match rate {
                Some((num, den)) => {
                    let end = rounded(asked, num.into(), u64::from(den) * 1_000).max(frames + 1);
                    let share = end - frames;
                    frames = end;
                    (
                        (end, Some((share, num, den))),
                        (u64::from(num), u64::from(den)),
                    )
                }
                None => ((asked, None), (1_000, 1)),
            };
            let (end, share) = count;
            let piece_samples = info
                .audio
                .iter()
                .zip(samples.iter_mut())
                .map(|(stream, done)| {
                    let next = rounded(end, tick.1 * u64::from(sample_rate(stream)), tick.0);
                    let share = next - *done;
                    *done = next;
                    share
                })
                .collect();
            let next = rounded(end, tick.1 * 1_000_000, tick.0);
            let length = next - micros;
            micros = next;
            Piece {
                frames: share,
                samples: piece_samples,
                micros: length,
            }
        })
        .collect()
}

impl Piece {
    /// The audio filters and codec, the length and the muxer of this piece.
    pub(super) fn args(&self, info: &MediaInfo) -> Vec<OsString> {
        let mut args: Vec<String> = Vec::new();
        for (i, (stream, count)) in info.audio.iter().zip(&self.samples).enumerate() {
            let rate = sample_rate(stream);
            args.push(format!("-filter:a:{i}"));
            args.push(format!(
                "aresample={rate}:async=1:first_pts=0,apad=pad_dur=2,atrim=end_sample={count}"
            ));
        }
        if !info.audio.is_empty() {
            args.extend(["-c:a".into(), "pcm_s16le".into()]);
        }
        let length = format!("{}.{:06}", self.micros / 1_000_000, self.micros % 1_000_000);
        // MOV holds PCM with any FFmpeg and keeps exact frame times, whatever the file is named.
        args.extend(["-t".into(), length, "-f".into(), "mov".into()]);
        args.into_iter().map(OsString::from).collect()
    }
}

/// The picture filters of an encoded cut: odd sizes lose their last column or row, because
/// `yuv420p` needs even ones, and a piece of a merge gets its exact count of frames.
pub(super) fn video_filter(video: &VideoStream, piece: Option<&Piece>) -> Vec<OsString> {
    let mut filters = Vec::new();
    if !video.width.is_multiple_of(2) || !video.height.is_multiple_of(2) {
        filters.push("crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0".to_string());
    }
    if let Some((count, num, den)) = piece.and_then(|piece| piece.frames) {
        filters.push(format!(
            "fps=fps={num}/{den}:start_time=0,tpad=stop_mode=clone:stop_duration=1,\
             trim=end_frame={count}"
        ));
    }
    if filters.is_empty() {
        return Vec::new();
    }
    ["-vf".into(), filters.join(",").into()].to_vec()
}

/// The title and language of each audio track of the source, as output options. A piece in
/// MOV holds the title as `name`, which FFmpeg does not write again, so both are stated.
pub fn audio_tags(info: &MediaInfo) -> Vec<OsString> {
    let mut args = Vec::new();
    for (i, stream) in info.audio.iter().enumerate() {
        for (key, value) in [("title", &stream.title), ("language", &stream.language)] {
            if let Some(value) = value {
                args.push(format!("-metadata:s:a:{i}").into());
                args.push(format!("{key}={value}").into());
            }
        }
    }
    args
}

/// How the joined pieces are written: the picture is copied and the audio encoded once.
pub(super) fn join_args(info: &MediaInfo, ext: &str) -> Vec<OsString> {
    if info.audio.is_empty() {
        return ["-c", "copy"].map(OsString::from).to_vec();
    }
    let mut args = vec!["-c:v", "copy"];
    // Other containers get the audio codec FFmpeg picks for them.
    if matches!(ext, "mp4" | "mov" | "mkv" | "m4a") {
        args.extend(["-c:a", "aac"]);
    }
    args.extend(["-b:a", "192k"]);
    let mut args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    args.extend(audio_tags(info));
    args
}
