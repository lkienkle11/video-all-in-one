//! Puts the source's subtitles, clipped to the kept segments, into a cut video.
//!
//! The video is cut without subtitles: FFmpeg's own trimming leaves cues out of step
//! with the picture, so each stream is extracted whole, clipped here and added back.

use super::{check_cancel, file_error, files::Created, ExecError, FfmpegPaths};
use crate::process_runner::{run, ProcessSpec, Stream};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::PlanStep,
        media::{MediaInfo, SubtitleStream},
        segment::Segment,
    },
    services::{
        media_planner::audio_tags,
        subtitle_cues::{clip_cues_measured, CueError, CueFormat},
        subtitle_pgs::clip_pgs_measured,
    },
};

/// Why subtitles cannot be added to an export.
pub type SubtitleError = ExecError;

/// Where the subtitles of a merged export come from.
#[derive(Clone, Copy)]
pub(crate) struct SubtitleSource<'a> {
    pub(crate) source: &'a Path,
    pub(crate) info: &'a MediaInfo,
    pub(crate) segments: &'a [Segment],
}

impl SubtitleSource<'_> {
    /// Adds the subtitles to `video`, the cut of segment `index` alone.
    pub(crate) async fn add(
        self,
        video: &Path,
        index: usize,
        tools: &FfmpegPaths,
        cancel: &CancellationToken,
    ) -> Result<(), SubtitleError> {
        let segment = &self.segments[index..=index];
        add_subtitles(
            video,
            self.source,
            self.info,
            segment,
            &[],
            tools,
            cancel.clone(),
        )
        .await
    }

    /// Adds the subtitles to `video`, which joins `pieces`, one for each segment.
    pub(super) async fn add_to_joined(
        self,
        video: &Path,
        pieces: &[PlanStep],
        tools: &FfmpegPaths,
        cancel: &CancellationToken,
    ) -> Result<(), SubtitleError> {
        if kept(video, self.info).is_empty() {
            return Ok(());
        }
        let mut measured = Vec::with_capacity(pieces.len());
        for piece in pieces {
            measured.push(length_ms(&piece.temp_output, tools, cancel).await?);
        }
        add_subtitles(
            video,
            self.source,
            self.info,
            self.segments,
            &measured,
            tools,
            cancel.clone(),
        )
        .await
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// The subtitle streams that `video` can hold, with their index among the subtitle streams.
fn kept<'a>(video: &Path, info: &'a MediaInfo) -> Vec<(usize, &'a SubtitleStream)> {
    let ext = extension(video);
    info.subtitles
        .iter()
        .enumerate()
        .filter(|(_, stream)| stream.is_kept_in(&ext))
        .collect()
}

fn beside(video: &Path, suffix: &str) -> PathBuf {
    let mut name = video.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Runs a tool to its end and returns what it printed.
async fn output_of(
    program: &Path,
    args: Vec<OsString>,
    cancel: &CancellationToken,
) -> Result<String, ExecError> {
    check_cancel(cancel)?;
    let mut stdout = String::new();
    let status = run(
        ProcessSpec {
            program: program.to_path_buf(),
            args,
            cwd: None,
        },
        |stream, line| {
            if stream == Stream::Stdout && stdout.len() < 4_096 {
                stdout.push_str(line);
            }
        },
        cancel.clone(),
    )
    .await?;
    if status.code != Some(0) {
        return Err(ExecError::StepFailed {
            code: status.code,
            stderr_tail: status.stderr_tail,
        });
    }
    Ok(stdout)
}

async fn length_ms(
    path: &Path,
    tools: &FfmpegPaths,
    cancel: &CancellationToken,
) -> Result<u64, ExecError> {
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=nk=1:nw=1",
    ]
    .map(OsString::from)
    .to_vec();
    args.push(path.into());
    let text = output_of(&tools.ffprobe, args, cancel).await?;
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| (seconds * 1_000.0).round() as u64)
        .ok_or(ExecError::InvalidPlan)
}

fn base_args() -> Vec<OsString> {
    ["-v", "error", "-nostdin", "-y"]
        .map(OsString::from)
        .to_vec()
}

/// Replaces `video`, a cut of `source` without subtitles, with one that also holds the
/// cues of `segments`, the text in the container's format and PGS as it is. `measured`
/// is the real length in milliseconds of each joined segment; empty for a single one.
pub async fn add_subtitles(
    video: &Path,
    source: &Path,
    info: &MediaInfo,
    segments: &[Segment],
    measured: &[u64],
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<(), SubtitleError> {
    let ext = extension(video);
    let mkv = ext == "mkv";
    let mut created = Created::default();
    let mut clipped = Vec::new();
    for (index, stream) in kept(video, info) {
        let (kind, codec) = match stream.codec.as_str() {
            _ if stream.is_pgs() => ("sup", "copy"),
            "ass" | "ssa" if mkv => ("ass", "copy"),
            "subrip" => ("srt", "copy"),
            _ => ("srt", "srt"),
        };
        let file = beside(video, &format!(".subs-{index}.{kind}"));
        created.reserve(&file)?;
        let mut args = base_args();
        // By default FFmpeg drops a cue it cannot decode and still reports success.
        args.extend(["-max_error_rate", "0"].map(OsString::from));
        args.extend(["-i".into(), source.into(), "-map".into()]);
        args.push(format!("0:s:{index}").into());
        args.extend(["-c:s".into(), codec.into(), file.clone().into()]);
        output_of(&tools.ffmpeg, args, &cancel)
            .await
            .map_err(|error| match error {
                ExecError::StepFailed { stderr_tail, .. }
                    if stderr_tail.contains("Invalid UTF-8") =>
                {
                    ExecError::Subtitles(CueError::NotUtf8)
                }
                other => other,
            })?;

        let data = fs::read(&file).map_err(|e| file_error(&file, e))?;
        let data = if stream.is_pgs() {
            clip_pgs_measured(&data, segments, measured).map_err(ExecError::Subtitles)?
        } else {
            // A copied stream holds the source's bytes, whatever their charset.
            let text =
                String::from_utf8(data).map_err(|_| ExecError::Subtitles(CueError::NotUtf8))?;
            let format = if kind == "ass" {
                CueFormat::Ass
            } else {
                CueFormat::Srt
            };
            clip_cues_measured(&text, format, segments, measured)
                .map_err(ExecError::Subtitles)?
                .into_bytes()
        };
        // FFmpeg cannot read an empty file: a stream with nothing left is not added.
        if !data.is_empty() {
            fs::write(&file, data).map_err(|e| file_error(&file, e))?;
            clipped.push((file, stream));
        }
    }
    if clipped.is_empty() {
        return Ok(());
    }

    let muxed = beside(video, &format!(".subs.{ext}"));
    created.reserve(&muxed)?;
    let mut args = base_args();
    args.extend(["-i".into(), video.into()]);
    for (file, _) in &clipped {
        args.extend(["-i".into(), file.into()]);
    }
    if mkv {
        args.extend(["-i".into(), source.into()]);
    }
    args.extend(["-map", "0:v?", "-map", "0:a?"].map(OsString::from));
    for input in 1..=clipped.len() {
        args.extend(["-map".into(), format!("{input}:s").into()]);
    }
    if mkv {
        // Attached fonts are lost when pieces are joined, so they come from the source.
        args.extend(["-map".into(), format!("{}:t?", clipped.len() + 1).into()]);
    }
    args.extend(["-map_chapters", "0", "-c", "copy"].map(OsString::from));
    // mp4 and mov read the audio titles as `name` and would drop them here.
    args.extend(audio_tags(info));
    if !mkv {
        args.extend(["-c:s", "mov_text", "-movflags", "+faststart"].map(OsString::from));
    }
    for (n, (_, stream)) in clipped.iter().enumerate() {
        for (key, value) in [("language", &stream.language), ("title", &stream.title)] {
            if let Some(value) = value {
                args.push(format!("-metadata:s:s:{n}").into());
                args.push(format!("{key}={value}").into());
            }
        }
        args.push(format!("-disposition:s:{n}").into());
        let flags = stream.disposition.join("+");
        args.push(if flags.is_empty() {
            "0".into()
        } else {
            flags.into()
        });
    }
    args.push(muxed.clone().into());
    output_of(&tools.ffmpeg, args, &cancel).await?;
    fs::rename(&muxed, video).map_err(|e| file_error(video, e))
}
