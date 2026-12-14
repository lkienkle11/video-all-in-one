//! Turns segments and a cut mode into the FFmpeg steps of an export.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::domain::export::{
    CutMode, ExportMode, ExportPlan, H264Encoder, OutputFormat, PlanError, PlanStep, SupportFile,
};
use crate::domain::job::JobId;
use crate::domain::media::MediaInfo;
use crate::domain::segment::Segment;
use crate::domain::time::TimeMs;
use crate::domain::tool::Tool;

/// Everything the planner needs for one export.
pub struct ExportRequest<'a> {
    /// What the analysis found in the source.
    pub info: &'a MediaInfo,
    /// The absolute path of the source video.
    pub source: &'a Path,
    /// The segments to export, already normalized by the caller.
    pub segments: &'a [Segment],
    /// Stream copy or re-encode.
    pub cut: CutMode,
    /// One file per segment or one merged file.
    pub export: ExportMode,
    /// Output format; overrides `cut` for WAV.
    pub format: OutputFormat,
    /// The absolute folder the outputs are written to.
    pub out_dir: &'a Path,
    /// The file name without extension.
    pub stem: &'a str,
    /// The H.264 encoder a precise cut uses; a fast cut ignores it unless a segment re-encodes.
    pub precise_encoder: H264Encoder,
    /// Per-segment re-encode flags for fast cuts; empty means no segment re-encodes.
    pub reencode: &'a [bool],
    /// Optional job identifier used to tag temporary and concat-list file names.
    pub job_id: Option<JobId>,
}

/// Returns the filename tag that identifies temporary files owned by `job_id`.
pub fn job_temp_tag(job_id: JobId) -> String {
    format!(".vaio-job{}.", job_id.0)
}

fn temp_tag(job_id: Option<JobId>) -> String {
    job_id.map_or_else(|| ".".to_string(), job_temp_tag)
}

fn is_edit_list_container(source: &Path) -> bool {
    source
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("mov"))
}

/// Decides which segments must re-encode in Fast mode given whether each starts on a keyframe.
pub fn reencode_flags(source: &Path, export: ExportMode, on_keyframe: &[bool]) -> Vec<bool> {
    match export {
        ExportMode::Separate if is_edit_list_container(source) => {
            vec![false; on_keyframe.len()]
        }
        ExportMode::Separate => on_keyframe.iter().map(|&on_key| !on_key).collect(),
        ExportMode::Merged => {
            let all_on_key = on_keyframe.iter().all(|&on_key| on_key);
            vec![!all_on_key; on_keyframe.len()]
        }
    }
}

/// The video bitrate for encoders without a quality setting: three bits per pixel
/// per second of frame area, kept between 1.5 and 20 Mbit/s.
pub fn video_bitrate_bps(width: u32, height: u32) -> u32 {
    let bits = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(3);
    bits.clamp(1_500_000, 20_000_000) as u32
}

/// Plans an export. `exists` tells whether a path is already taken.
pub fn plan_export(
    request: &ExportRequest<'_>,
    exists: &dyn Fn(&Path) -> bool,
) -> Result<ExportPlan, PlanError> {
    validate(request)?;
    let out_dir = request.out_dir;
    let tag = temp_tag(request.job_id);

    let mut steps = Vec::new();
    let mut support_files = Vec::new();
    let mut outputs = Vec::new();
    match request.export {
        ExportMode::Separate => {
            for (i, segment) in request.segments.iter().enumerate() {
                let reencode = request.format == OutputFormat::Source
                    && request.cut == CutMode::Fast
                    && request.reencode.get(i).copied().unwrap_or(false);
                let ext = request
                    .format
                    .extension(request.source, request.cut, reencode);
                let base = format!("{}-{:02}", request.stem, i + 1);
                let name = free_name(out_dir, &base, &ext, 0, &tag, request.source, exists)?;
                let final_output = out_dir.join(format!("{name}.{ext}"));
                let temp_output = out_dir.join(format!("{name}{tag}partial.{ext}"));
                steps.push(PlanStep {
                    program: Tool::Ffmpeg,
                    args: segment_args(request, segment, reencode, &temp_output),
                    temp_output,
                    final_output: final_output.clone(),
                });
                outputs.push(final_output);
            }
        }
        ExportMode::Merged => {
            let any_reencode = request.format == OutputFormat::Source
                && request.cut == CutMode::Fast
                && request.reencode.iter().any(|&flag| flag);
            let ext = request
                .format
                .extension(request.source, request.cut, any_reencode);
            let name = free_name(
                out_dir,
                request.stem,
                &ext,
                request.segments.len(),
                &tag,
                request.source,
                exists,
            )?;
            let mut pieces: Vec<PathBuf> = Vec::new();
            for (i, segment) in request.segments.iter().enumerate() {
                let piece = out_dir.join(format!("{name}{tag}piece-{:02}.partial.{ext}", i + 1));
                steps.push(PlanStep {
                    program: Tool::Ffmpeg,
                    args: segment_args(request, segment, any_reencode, &piece),
                    temp_output: piece.clone(),
                    final_output: piece.clone(),
                });
                pieces.push(piece);
            }

            let list_path = out_dir.join(format!("{name}{tag}concat.txt"));
            let final_output = out_dir.join(format!("{name}.{ext}"));
            let temp_output = out_dir.join(format!("{name}{tag}partial.{ext}"));
            let mut args = common_args();
            args.extend(["-f", "concat", "-safe", "0", "-i"].map(OsString::from));
            args.push(list_path.clone().into_os_string());
            args.extend(["-c", "copy"].map(OsString::from));
            if ext == "mp4" {
                args.extend(["-movflags", "+faststart"].map(OsString::from));
            } else if request.format == OutputFormat::Wav {
                args.extend(["-rf64", "auto"].map(OsString::from));
            }
            args.push(temp_output.clone().into_os_string());
            steps.push(PlanStep {
                program: Tool::Ffmpeg,
                args,
                temp_output,
                final_output: final_output.clone(),
            });

            support_files.push(SupportFile {
                path: list_path,
                contents: concat_list(&pieces),
            });
            outputs.push(final_output);
        }
    }

    Ok(ExportPlan {
        steps,
        support_files,
        outputs,
    })
}

/// Checks paths (absolute, no control characters), stem, segments and their bounds, in that order.
fn validate(request: &ExportRequest<'_>) -> Result<(), PlanError> {
    if !request.source.is_absolute() {
        return Err(PlanError::NotAbsolute(request.source.to_path_buf()));
    }
    if !request.out_dir.is_absolute() {
        return Err(PlanError::NotAbsolute(request.out_dir.to_path_buf()));
    }
    if [request.source, request.out_dir]
        .iter()
        .any(|path| path.to_string_lossy().chars().any(char::is_control))
    {
        return Err(PlanError::UnsafePath);
    }
    if !valid_stem(request.stem) {
        return Err(PlanError::InvalidStem);
    }
    if request.segments.is_empty() {
        return Err(PlanError::NoSegments);
    }
    for segment in request.segments {
        if segment.start() >= segment.end() {
            return Err(PlanError::SegmentNotIncreasing);
        }
        if segment.end() > request.info.duration {
            return Err(PlanError::SegmentBeyondDuration);
        }
    }
    Ok(())
}

fn valid_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem.chars().count() <= 100
        && !stem.starts_with('.')
        && !stem
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

/// Whether the default merged output for this cut mode would overwrite the source.
pub fn merged_output_matches_source(
    source: &Path,
    out_dir: &Path,
    stem: &str,
    cut: CutMode,
) -> bool {
    let format = if cut == CutMode::Precise {
        OutputFormat::Mp4
    } else {
        OutputFormat::Source
    };
    let ext = format.extension(source, cut, false);
    same_path(&out_dir.join(format!("{stem}.{ext}")), source)
}

/// Returns `base` or `base (n)` for the first candidate whose derived paths are all free.
fn free_name(
    out_dir: &Path,
    base: &str,
    ext: &str,
    piece_count: usize,
    tag: &str,
    source: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Result<String, PlanError> {
    if same_path(&out_dir.join(format!("{base}.{ext}")), source) {
        return Err(PlanError::OutputEqualsSource);
    }
    let mut number = 1;
    loop {
        let name = if number == 1 {
            base.to_string()
        } else {
            format!("{base} ({number})")
        };
        let free = derived_paths(out_dir, &name, ext, piece_count, tag)
            .iter()
            .all(|path| !same_path(path, source) && !exists(path));
        if free {
            return Ok(name);
        }
        number += 1;
    }
}

/// Every path a candidate name creates: the output, its temp file and, for a merge, each piece and the concat list.
fn derived_paths(
    out_dir: &Path,
    name: &str,
    ext: &str,
    piece_count: usize,
    tag: &str,
) -> Vec<PathBuf> {
    let mut paths = vec![
        out_dir.join(format!("{name}.{ext}")),
        out_dir.join(format!("{name}{tag}partial.{ext}")),
    ];
    if piece_count > 0 {
        paths.extend(
            (1..=piece_count)
                .map(|i| out_dir.join(format!("{name}{tag}piece-{i:02}.partial.{ext}"))),
        );
        paths.push(out_dir.join(format!("{name}{tag}concat.txt")));
    }
    paths
}

/// Whether two paths name the same file, ignoring case (macOS and Windows are case-insensitive by default).
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// The arguments every FFmpeg step starts with.
fn common_args() -> Vec<OsString> {
    [
        "-hide_banner",
        "-nostdin",
        "-n",
        "-loglevel",
        "error",
        "-nostats",
        "-progress",
        "pipe:1",
    ]
    .map(OsString::from)
    .to_vec()
}

/// Writes a time in seconds with exactly three fraction digits.
fn seconds(time: TimeMs) -> OsString {
    OsString::from(format!("{}.{:03}", time.0 / 1_000, time.0 % 1_000))
}

/// The FFmpeg arguments that cut one segment into `output`.
fn segment_args(
    request: &ExportRequest<'_>,
    segment: &Segment,
    reencode: bool,
    output: &Path,
) -> Vec<OsString> {
    let info = request.info;
    let audio = info.audio.first();
    let mut args = common_args();
    let input = ["-i".into(), request.source.as_os_str().to_owned()];
    if request.format == OutputFormat::Wav {
        if audio.is_some() {
            // Leave a second of audio to decode before trimming at the requested start.
            let coarse_start = segment.start().0.saturating_sub(1_000);
            if coarse_start > 0 {
                args.extend(["-ss".into(), seconds(TimeMs(coarse_start))]);
            }
            args.extend(input);
            let offset = TimeMs(segment.start().0 - coarse_start);
            args.extend(["-ss".into(), seconds(offset)]);
        } else {
            args.extend(["-filter_complex", "anullsrc=r=48000:cl=stereo[a]"].map(OsString::from));
        }
        args.extend(["-t".into(), seconds(TimeMs(segment.len_ms()))]);
    } else {
        args.extend(["-ss".into(), seconds(segment.start())]);
        args.extend(["-to".into(), seconds(segment.end())]);
        args.extend(input);
    }
    if request.format == OutputFormat::Wav {
        let rate = audio
            .and_then(|stream| stream.sample_rate.filter(|&rate| rate > 0))
            .unwrap_or(48_000);
        let channels = audio.map(|a| a.channels).filter(|&n| n > 0).unwrap_or(2);
        let audio_map = if audio.is_some() { "0:a:0" } else { "[a]" };
        args.extend(["-map", audio_map, "-vn", "-c:a", "pcm_s16le", "-ar"].map(OsString::from));
        args.push(rate.to_string().into());
        args.extend(["-ac".into(), channels.to_string().into()]);
        args.extend(["-rf64", "auto"].map(OsString::from));
    } else if request.format == OutputFormat::Mp4 || request.cut == CutMode::Precise || reencode {
        if let Some(video) = &info.video {
            args.extend(["-map", "0:v:0", "-map", "0:a?"].map(OsString::from));
            args.extend(["-c:v"].map(OsString::from));
            args.push(request.precise_encoder.ffmpeg_name().into());
            match request.precise_encoder {
                H264Encoder::X264 => {
                    args.extend(["-preset", "veryfast", "-crf", "18"].map(OsString::from));
                }
                H264Encoder::OpenH264
                | H264Encoder::MediaFoundation
                | H264Encoder::VideoToolbox => {
                    let bitrate = video_bitrate_bps(video.width, video.height);
                    args.extend(["-b:v".into(), bitrate.to_string().into()]);
                }
            }
            args.extend(["-pix_fmt", "yuv420p"].map(OsString::from));
        } else {
            args.extend(["-map", "0:a"].map(OsString::from));
        }
        if !info.audio.is_empty() {
            args.extend(["-c:a", "aac", "-b:a", "192k"].map(OsString::from));
        }
        args.extend(["-movflags", "+faststart"].map(OsString::from));
    } else {
        args.extend(["-map", "0", "-c", "copy"].map(OsString::from));
        if !(request.export == ExportMode::Separate && is_edit_list_container(request.source)) {
            args.extend(["-avoid_negative_ts", "make_zero"].map(OsString::from));
        }
    }
    args.push(output.as_os_str().to_os_string());
    args
}

/// The concat demuxer list: one `file '<path>'` line per piece, quotes escaped.
fn concat_list(pieces: &[PathBuf]) -> String {
    pieces
        .iter()
        .map(|p| {
            let escaped = p.to_string_lossy().replace('\'', r"'\''");
            format!("file '{escaped}'\n")
        })
        .collect()
}

// Uses the Unix-path fixtures, like `media_planner_tests`, so it does not build on Windows. The
// picker takes the OS as a parameter, so these tests still check its Windows rules on Unix.
#[cfg(all(test, unix))]
#[path = "media_planner_encoder_tests.rs"]
mod encoder_tests;
