//! Checks exported media duration, streams and complete decoding.
use crate::ffmpeg::FfmpegPaths;
use crate::{
    ffprobe::{ffprobe_args, parse_ffprobe_json, AnalyzeError},
    process_runner::{run, ProcessSpec, RunError, Stream},
};
use std::{ffi::OsString, fmt, path::Path, time::Duration};
use tokio_util::sync::CancellationToken;

/// Keyframe timestamps and source timing information.
pub struct SourceKeys {
    pub keys: Vec<Duration>,
    pub start_time: Duration,
    pub frame: Duration,
}

/// Returns whether a cut starts on or within one frame after a keyframe.
pub fn starts_on_keyframe(start: Duration, source: &SourceKeys) -> bool {
    let time = start.saturating_add(source.start_time);
    source.keys.iter().any(|&key| {
        time.checked_sub(key)
            .is_some_and(|offset| offset <= source.frame)
    })
}

/// A failed media verification.
#[derive(Debug)]
pub enum VerifyFailure {
    /// Source keyframe evidence could not be obtained.
    KeyframeUnavailable,
    /// The process runner could not complete a verification command.
    Process(RunError),
    /// FFprobe failed or printed diagnostics.
    ProbeFailed,
    /// FFprobe metadata is invalid or has no media streams.
    Metadata(AnalyzeError),
    /// Duration differs from the requested duration by more than the tolerance.
    Duration {
        expected: Duration,
        actual: Duration,
        tolerance: Duration,
    },
    /// The decode check failed or printed anything on stderr.
    DecodeFailed,
}
impl fmt::Display for VerifyFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyframeUnavailable => f.write_str("FFprobe could not read source keyframes"),
            Self::Process(e) => write!(f, "verification process failed: {e}"),
            Self::ProbeFailed => f.write_str("FFprobe could not read the exported media"),
            Self::Metadata(e) => write!(f, "invalid exported media: {e}"),
            Self::Duration { expected, actual, tolerance } => write!(f, "export duration {actual:?} differs from expected {expected:?} (tolerance {tolerance:?})"),
            Self::DecodeFailed => f.write_str("exported media failed the full decode check"),
        }
    }
}
impl std::error::Error for VerifyFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Process(e) => Some(e),
            Self::Metadata(e) => Some(e),
            _ => None,
        }
    }
}

/// Probes and decodes output using caller-resolved tools and cancellation.
pub async fn verify(
    output: &Path,
    expected: Duration,
    tolerance: Duration,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<(), VerifyFailure> {
    let media = probe(output, tools, cancel.clone()).await?;
    if media.duration.abs_diff(expected) > tolerance {
        return Err(VerifyFailure::Duration {
            expected,
            actual: media.duration,
            tolerance,
        });
    }
    let mut args = ["-v", "error", "-nostdin", "-i"]
        .map(OsString::from)
        .to_vec();
    args.push(output.as_os_str().to_owned());
    args.extend(["-f", "null", "-"].map(OsString::from));
    let mut diagnostics = false;
    let result = run(
        ProcessSpec {
            program: tools.ffmpeg.clone(),
            args,
            cwd: None,
        },
        |stream, _| {
            if stream == Stream::Stderr {
                diagnostics = true;
            }
        },
        cancel,
    )
    .await
    .map_err(VerifyFailure::Process)?;
    if result.code != Some(0) || diagnostics {
        return Err(VerifyFailure::DecodeFailed);
    }
    Ok(())
}

pub(crate) struct Probe {
    pub duration: Duration,
    pub frame: Duration,
    pub video: bool,
    pub start_time: Duration,
}

pub(crate) async fn probe(
    output: &Path,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<Probe, VerifyFailure> {
    let args = ffprobe_args(output).map_err(VerifyFailure::Metadata)?;
    let mut json = String::new();
    let mut diagnostics = false;
    let result = run(
        ProcessSpec {
            program: tools.ffprobe.clone(),
            args,
            cwd: None,
        },
        |stream, line| {
            if stream == Stream::Stderr {
                diagnostics = true;
            }
            // Bound metadata memory; unusually large probe output is rejected.
            if stream == Stream::Stdout && json.len() <= 1_048_576 {
                json.push_str(line);
                json.push('\n');
            }
        },
        cancel,
    )
    .await
    .map_err(VerifyFailure::Process)?;
    if result.code != Some(0) || diagnostics || json.len() > 1_048_576 {
        return Err(VerifyFailure::ProbeFailed);
    }
    let info = parse_ffprobe_json(&json).map_err(VerifyFailure::Metadata)?;
    let value: serde_json::Value =
        serde_json::from_str(&json).map_err(|_| VerifyFailure::Metadata(AnalyzeError::NotJson))?;
    let frame = value["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .filter_map(|s| s["avg_frame_rate"].as_str())
        .filter_map(|s| s.split_once('/'))
        .filter_map(|(n, d)| Some((n.parse::<f64>().ok()?, d.parse::<f64>().ok()?)))
        .filter_map(|(n, d)| Duration::try_from_secs_f64(d / n).ok())
        .find(|d| !d.is_zero())
        .unwrap_or(Duration::ZERO);
    Ok(Probe {
        duration: Duration::from_millis(info.duration.0),
        frame,
        video: info.video.is_some(),
        start_time: value["format"]["start_time"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .unwrap_or(Duration::ZERO),
    })
}

/// Probes source keyframes and the source timeline's start and frame duration.
pub async fn source_keyframes(
    source: &Path,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<SourceKeys, VerifyFailure> {
    let media = probe(source, tools, cancel.clone())
        .await
        .map_err(|error| match error {
            VerifyFailure::Process(RunError::Cancelled) => error,
            _ => VerifyFailure::KeyframeUnavailable,
        })?;
    let keys = keyframe_times(source, tools, cancel).await?;
    Ok(SourceKeys {
        keys,
        start_time: media.start_time,
        frame: media.frame,
    })
}

pub(crate) fn parse_keyframes(csv: &str) -> Vec<Duration> {
    let mut keys: Vec<_> = csv
        .lines()
        .filter_map(|line| {
            let (flag, time) = line.split_once(',')?;
            if flag != "1" {
                return None;
            }
            time.split(',')
                .next()?
                .parse::<f64>()
                .ok()
                .and_then(|s| Duration::try_from_secs_f64(s).ok())
        })
        .collect();
    keys.sort_unstable();
    keys
}

pub(crate) async fn keyframe_times(
    source: &Path,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<Vec<Duration>, VerifyFailure> {
    let mut args = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_frames",
        "-show_entries",
        "frame=key_frame,best_effort_timestamp_time",
        "-of",
        "compact=p=0",
    ]
    .map(OsString::from)
    .to_vec();
    args.push(source.as_os_str().to_owned());
    let mut keys = Vec::new();
    let mut diagnostics = false;
    let result = run(
        ProcessSpec {
            program: tools.ffprobe.clone(),
            args,
            cwd: None,
        },
        |stream, line| {
            if stream == Stream::Stderr {
                diagnostics = true;
            }
            if stream == Stream::Stdout {
                let mut key = "0";
                let mut time = None;
                for field in line.split('|') {
                    if let Some((name, value)) = field.split_once('=') {
                        if name == "key_frame" {
                            key = value;
                        }
                        if name == "best_effort_timestamp_time" {
                            time = Some(value);
                        }
                    }
                }
                if key == "1" {
                    if let Some(time) = time {
                        keys.extend(parse_keyframes(&format!("{key},{time}")));
                    }
                }
            }
        },
        cancel,
    )
    .await
    .map_err(|error| match error {
        RunError::Cancelled => VerifyFailure::Process(error),
        _ => VerifyFailure::KeyframeUnavailable,
    })?;
    if result.code != Some(0) || diagnostics || keys.is_empty() {
        return Err(VerifyFailure::KeyframeUnavailable);
    }
    keys.sort_unstable();
    Ok(keys)
}

/// Measures the largest keyframe gap, including the trailing partial GOP.
pub(crate) async fn keyframe_interval(
    source: &Path,
    media: &Probe,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<Duration, VerifyFailure> {
    if !media.video {
        return Ok(Duration::from_millis(100));
    }
    let mut args = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-skip_frame",
        "nokey",
        "-show_frames",
        "-show_entries",
        "frame=best_effort_timestamp_time",
        "-of",
        "csv=p=0",
    ]
    .map(OsString::from)
    .to_vec();
    args.push(source.as_os_str().to_owned());
    let mut previous = Duration::ZERO;
    let mut interval = media.frame;
    let mut diagnostics = false;
    let result = run(
        ProcessSpec {
            program: tools.ffprobe.clone(),
            args,
            cwd: None,
        },
        |stream, line| {
            if stream == Stream::Stderr {
                diagnostics = true;
            }
            if stream == Stream::Stdout {
                if let Some(time) = line
                    .split(',')
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                    .and_then(|s| Duration::try_from_secs_f64(s).ok())
                {
                    interval = interval.max(time.saturating_sub(previous));
                    previous = time;
                }
            }
        },
        cancel,
    )
    .await
    .map_err(VerifyFailure::Process)?;
    if result.code != Some(0) || diagnostics {
        return Err(VerifyFailure::ProbeFailed);
    }
    Ok(interval.max(media.duration.saturating_sub(previous)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn source_keyframes_preserves_cancellation() {
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(matches!(
            source_keyframes(&std::env::temp_dir().join("source.mkv"), &tools, cancel).await,
            Err(VerifyFailure::Process(RunError::Cancelled))
        ));
    }

    #[test]
    fn keyframes_use_the_key_flag() {
        assert_eq!(
            parse_keyframes("1,5.005\n0,0.033\n1,0.000\n"),
            vec![Duration::ZERO, Duration::from_millis(5005)]
        );
        assert!(parse_keyframes("0,0.0\n0,0.033\n").is_empty());
    }

    #[tokio::test]
    async fn source_keys_report_start_time() {
        struct TempSource(std::path::PathBuf);
        impl Drop for TempSource {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let source = TempSource(
            std::env::temp_dir().join(format!("vaio-keyframes-{}.mkv", std::process::id())),
        );
        let output = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=rate=30",
                "-t",
                "4",
                "-c:v",
                "libx264",
                "-g",
                "30",
                "-output_ts_offset",
                "1.4",
            ])
            .arg(&source.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let k = source_keyframes(&source.0, &tools, CancellationToken::new())
            .await
            .unwrap();
        assert!(k.start_time.abs_diff(Duration::from_millis(1400)) <= Duration::from_millis(50));
        assert!(k.frame.abs_diff(Duration::from_micros(33333)) <= Duration::from_millis(1));
        assert!(starts_on_keyframe(Duration::ZERO, &k));
        assert!(starts_on_keyframe(Duration::from_secs(1), &k));
        assert!(!starts_on_keyframe(Duration::from_millis(1500), &k));
    }

    #[test]
    fn only_at_or_just_after_a_keyframe() {
        let mut source = SourceKeys {
            keys: vec![Duration::from_millis(5005)],
            start_time: Duration::ZERO,
            frame: Duration::from_millis(33),
        };
        assert!(!starts_on_keyframe(Duration::from_millis(5000), &source));
        assert!(starts_on_keyframe(Duration::from_millis(5005), &source));
        assert!(starts_on_keyframe(Duration::from_millis(5030), &source));
        assert!(!starts_on_keyframe(Duration::from_millis(5050), &source));
        source.start_time = Duration::from_millis(1400);
        source.keys = vec![Duration::from_millis(6405)];
        assert!(starts_on_keyframe(Duration::from_millis(5005), &source));
    }
}
