//! Recovers expected durations from the existing planner's literal arguments.
use super::{ExecError, FfmpegPaths};
use crate::verification::probe;
use std::{collections::BTreeMap, ffi::OsString, path::Path, time::Duration};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::export::ExportPlan;

fn value<'a>(args: &'a [OsString], key: &str) -> Option<&'a str> {
    args.windows(2).find(|a| a[0] == key)?.get(1)?.to_str()
}
fn time(args: &[OsString], key: &str) -> Result<Duration, ExecError> {
    value(args, key)
        .and_then(|s| s.parse::<f64>().ok())
        .and_then(|n| Duration::try_from_secs_f64(n).ok())
        .ok_or(ExecError::InvalidPlan)
}

pub(super) async fn expectations(
    plan: &ExportPlan,
    tools: &FfmpegPaths,
    cancel: &CancellationToken,
) -> Result<Vec<(Duration, Duration)>, ExecError> {
    let mut durations = Vec::new();
    let mut pieces = BTreeMap::new();
    for step in &plan.steps {
        let wav = step
            .temp_output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
        let (duration, tolerance) = if value(&step.args, "-f") == Some("concat") {
            let list = value(&step.args, "-i").ok_or(ExecError::InvalidPlan)?;
            let support = plan
                .support_files
                .iter()
                .find(|s| s.path == Path::new(list))
                .ok_or(ExecError::InvalidPlan)?;
            let mut duration = Duration::ZERO;
            let mut tolerance = Duration::ZERO;
            for line in support.contents.lines() {
                let name = line
                    .strip_prefix("file '")
                    .and_then(|s| s.strip_suffix('\''))
                    .ok_or(ExecError::InvalidPlan)?
                    .replace("'\\''", "'");
                let &(d, t) = pieces.get(Path::new(&name)).ok_or(ExecError::InvalidPlan)?;
                duration += d;
                // A merged video is held to the bound of one piece; WAV keeps the sum.
                tolerance = if wav { tolerance + t } else { tolerance.max(t) };
            }
            (duration, tolerance)
        } else if wav && value(&step.args, "-t").is_some() {
            let duration = time(&step.args, "-t")
                .ok()
                .filter(|d| !d.is_zero())
                .ok_or(ExecError::InvalidPlan)?;
            (duration, Duration::from_millis(100))
        } else if wav {
            let duration = time(&step.args, "-to")?
                .checked_sub(time(&step.args, "-ss")?)
                .filter(|d| !d.is_zero())
                .ok_or(ExecError::InvalidPlan)?;
            (duration, Duration::from_millis(100))
        } else {
            // A piece of a merge states its share of the total; its input range reads further.
            let duration = match value(&step.args, "-t") {
                Some(_) => time(&step.args, "-t")?,
                None => time(&step.args, "-to")?
                    .checked_sub(time(&step.args, "-ss")?)
                    .ok_or(ExecError::InvalidPlan)?,
            };
            if duration.is_zero() {
                return Err(ExecError::InvalidPlan);
            }
            let source = Path::new(value(&step.args, "-i").ok_or(ExecError::InvalidPlan)?);
            let media = probe(source, tools, cancel.clone(), false).await?;
            let copy = step.args.windows(2).any(|a| a[0] == "-c" && a[1] == "copy");
            let limit = Duration::from_millis(100);
            // A copy that is off by more than one frame is re-encoded. A re-encode gets 0.1 s
            // for audio padding, or one frame when a frame is longer than that.
            let tolerance = match (copy, media.frame.is_zero()) {
                (_, true) => limit,
                (true, false) => media.frame.min(limit),
                (false, false) => media.frame.max(limit),
            };
            (duration, tolerance)
        };
        pieces.insert(step.final_output.clone(), (duration, tolerance));
        durations.push((duration, tolerance));
    }
    Ok(durations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::{execute, tests::Fixture, wav_verify::verify_wav};
    use std::process::Command;
    use vaio_core::{
        domain::{
            export::{CutMode, ExportMode, H264Encoder, OutputFormat},
            segment::Segment,
            time::TimeMs,
        },
        services::media_planner::{plan_export, ExportRequest},
    };

    #[tokio::test]
    async fn wav_cuts_keep_full_duration_from_low_rate_aac() {
        let fixture = Fixture::new();
        let tools = &fixture.tools;
        let source = fixture.dir.join("low-rate-aac.mp4");
        let status = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=32x32:d=6"])
            .args(["-f", "lavfi", "-i", "sine=sample_rate=8000:duration=6"])
            .args(["-c:v", "mpeg4", "-c:a", "aac"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());
        let metadata = Command::new(&tools.ffprobe)
            .args(crate::ffprobe::ffprobe_args(&source).unwrap())
            .output()
            .unwrap();
        assert!(metadata.status.success());
        let info =
            crate::ffprobe::parse_ffprobe_json(std::str::from_utf8(&metadata.stdout).unwrap())
                .unwrap();
        let mut results = Vec::new();
        for (start, end) in [(0, 2_000), (3_000, 5_000)] {
            let plan = plan_export(
                &ExportRequest {
                    info: &info,
                    source: &source,
                    segments: &[Segment::new(TimeMs(start), TimeMs(end))],
                    cut: CutMode::Fast,
                    export: ExportMode::Separate,
                    format: OutputFormat::Wav,
                    out_dir: &fixture.dir,
                    stem: &format!("cut-{start}"),
                    precise_encoder: H264Encoder::X264,
                    reencode: &[],
                    job_id: None,
                },
                &Path::exists,
            )
            .unwrap();
            let result = match execute(&plan, tools, |_| {}, CancellationToken::new()).await {
                Ok(output) => verify_wav(
                    &output[0],
                    Duration::from_secs(2),
                    Duration::ZERO,
                    tools,
                    CancellationToken::new(),
                )
                .await
                .map_err(Into::into),
                Err(error) => Err(error),
            };
            results.push((start, result));
        }
        assert!(
            results.iter().all(|(_, result)| result.is_ok()),
            "{results:?}"
        );
    }
}
