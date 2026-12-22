use crate::{
    ffmpeg::FfmpegPaths,
    process_runner::{run, ProcessSpec, Stream},
    verification::{probe, Probe, VerifyFailure},
};
use std::{ffi::OsString, path::Path, time::Duration};
use tokio_util::sync::CancellationToken;

pub(crate) fn check_wav_probe(media: &Probe) -> Result<u32, VerifyFailure> {
    let is_wav = media
        .format_name
        .split(',')
        .any(|name| name.trim().eq_ignore_ascii_case("wav"));
    if !is_wav {
        return Err(VerifyFailure::ContainerMismatch);
    }
    if media.has_video || media.audio.len() != 1 {
        return Err(VerifyFailure::StreamMismatch);
    }
    let audio = &media.audio[0];
    if !audio.codec.starts_with("pcm_") || audio.channels == 0 {
        return Err(VerifyFailure::StreamMismatch);
    }
    audio
        .sample_rate
        .filter(|&rate| rate > 0)
        .ok_or(VerifyFailure::StreamMismatch)
}

pub async fn verify_wav(
    output: &Path,
    expected: Duration,
    tolerance: Duration,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<(), VerifyFailure> {
    verify_wav_step(output, expected, Some(tolerance), tools, cancel).await
}

pub(super) async fn verify_wav_step(
    output: &Path,
    expected: Duration,
    tolerance: Option<Duration>,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<(), VerifyFailure> {
    let media = probe(output, tools, cancel.clone(), true).await?;
    let sample_rate = check_wav_probe(&media)?;

    let mut decode_args = ["-v", "error", "-nostdin", "-i"]
        .map(OsString::from)
        .to_vec();
    decode_args.push(output.as_os_str().to_owned());
    decode_args.extend(["-f", "null", "-"].map(OsString::from));
    let mut decode_diagnostics = false;
    let decode = run(
        ProcessSpec {
            program: tools.ffmpeg.clone(),
            args: decode_args,
            cwd: None,
        },
        |stream, _| {
            if stream == Stream::Stderr {
                decode_diagnostics = true;
            }
        },
        cancel.clone(),
    )
    .await
    .map_err(VerifyFailure::Process)?;
    if decode.code != Some(0) || decode_diagnostics {
        return Err(VerifyFailure::DecodeFailed);
    }

    let mut frame_args = [
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_frames",
        "-show_entries",
        "frame=nb_samples",
        "-of",
        "csv=p=0",
    ]
    .map(OsString::from)
    .to_vec();
    frame_args.push(output.as_os_str().to_owned());
    let mut sample_frames: u64 = 0;
    let mut frame_diagnostics = false;
    let mut invalid_line = false;
    let frames = run(
        ProcessSpec {
            program: tools.ffprobe.clone(),
            args: frame_args,
            cwd: None,
        },
        |stream, line| match stream {
            Stream::Stderr => frame_diagnostics = true,
            Stream::Stdout => {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    match trimmed.parse::<u64>() {
                        Ok(n) => sample_frames = sample_frames.saturating_add(n),
                        Err(_) => invalid_line = true,
                    }
                }
            }
        },
        cancel,
    )
    .await
    .map_err(VerifyFailure::Process)?;
    if frames.code != Some(0) || frame_diagnostics || invalid_line {
        return Err(VerifyFailure::DecodeFailed);
    }
    let actual = Duration::from_secs_f64(sample_frames as f64 / f64::from(sample_rate));
    if sample_frames == 0 || tolerance.is_some_and(|limit| actual.abs_diff(expected) > limit) {
        return Err(VerifyFailure::Duration {
            expected,
            actual,
            tolerance: tolerance.unwrap_or_default(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "vaio-wav-verify-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn wav_merge_checks_the_summed_duration_and_rejects_empty_pieces() {
        use crate::ffmpeg::{execute_with_failed_step, ExecError};
        use vaio_core::{
            domain::{
                export::{CutMode, ExportMode, H264Encoder, OutputFormat},
                segment::Segment,
                time::TimeMs,
            },
            services::media_planner::{plan_export, ExportRequest},
        };

        let dir = Dir::new();
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let source = dir.0.join("source.mkv");
        let status = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=32x32:d=4"])
            .args(["-f", "lavfi", "-i", "sine=sample_rate=48000:duration=2.85"])
            .args(["-c:v", "mpeg4", "-c:a", "pcm_s16le"])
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
        for (mode, start, end, failing_step) in [
            (ExportMode::Merged, 2_000, 3_000, None),
            (ExportMode::Separate, 2_000, 3_000, Some(1)),
            (ExportMode::Merged, 2_000, 3_100, Some(2)),
            (ExportMode::Merged, 3_000, 3_050, Some(1)),
        ] {
            let plan = plan_export(
                &ExportRequest {
                    info: &info,
                    source: &source,
                    segments: &[
                        Segment::new(TimeMs(0), TimeMs(1_000)),
                        Segment::new(TimeMs(start), TimeMs(end)),
                    ],
                    cut: CutMode::Fast,
                    export: mode,
                    format: OutputFormat::Wav,
                    out_dir: &dir.0,
                    stem: "cut",
                    precise_encoder: H264Encoder::X264,
                    reencode: &[],
                    job_id: None,
                },
                &Path::exists,
            )
            .unwrap();
            let result =
                execute_with_failed_step(&plan, None, &tools, |_| {}, CancellationToken::new())
                    .await;
            if let Some(index) = failing_step {
                assert!(
                    matches!(result, Err((ExecError::Verification(VerifyFailure::Duration { .. }), Some(step))) if step == index),
                    "{result:?}"
                );
            } else {
                assert_eq!(result.unwrap(), plan.outputs);
            }
        }
    }

    #[tokio::test]
    async fn wav_cut_after_audio_ends_reports_duration_mismatch() {
        let dir = Dir::new();
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let source = dir.0.join("short.wav");
        let empty = dir.0.join("empty.wav");
        let source_status = Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=sample_rate=48000:duration=0.5",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(source_status.success());
        let cut_status = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-ss", "1", "-to", "2", "-i"])
            .arg(&source)
            .args(["-map", "0:a:0", "-vn", "-c:a", "pcm_s16le"])
            .arg(&empty)
            .status()
            .unwrap();
        assert!(cut_status.success());

        for expected in [Duration::from_secs(1), Duration::from_millis(50)] {
            let result = verify_wav(
                &empty,
                expected,
                Duration::from_millis(100),
                &tools,
                CancellationToken::new(),
            )
            .await;
            assert!(
                matches!(
                    result,
                    Err(VerifyFailure::Duration {
                        actual: Duration::ZERO,
                        ..
                    })
                ),
                "{result:?}"
            );
        }
    }

    #[tokio::test]
    async fn wav_verifier_accepts_audio_only_and_rejects_mismatch_and_short() {
        let dir = Dir::new();
        let tools = FfmpegPaths {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let valid_wav = dir.0.join("valid.wav");
        let status = Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "1.5",
                "-map",
                "0:a:0",
                "-vn",
                "-c:a",
                "pcm_s16le",
                "-y",
            ])
            .arg(&valid_wav)
            .status()
            .unwrap();
        assert!(status.success());
        verify_wav(
            &valid_wav,
            Duration::from_millis(1_500),
            Duration::from_millis(100),
            &tools,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        let mp4_as_wav = dir.0.join("fake.wav");
        let status = Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10",
                "-t",
                "1",
                "-c:v",
                "libx264",
                "-f",
                "mp4",
                "-y",
            ])
            .arg(&mp4_as_wav)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(matches!(
            verify_wav(
                &mp4_as_wav,
                Duration::from_secs(1),
                Duration::from_millis(100),
                &tools,
                CancellationToken::new(),
            )
            .await,
            Err(VerifyFailure::ContainerMismatch)
        ));

        assert!(matches!(
            verify_wav(
                &valid_wav,
                Duration::from_millis(2_000),
                Duration::from_millis(100),
                &tools,
                CancellationToken::new(),
            )
            .await,
            Err(VerifyFailure::Duration { .. })
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let fake_probe = dir.0.join("ffprobe-video-in-wav");
            fs::write(
                &fake_probe,
                "#!/bin/sh\nprintf '{\"format\":{\"format_name\":\"wav\",\"duration\":\"1.5\"},\"streams\":[{\"codec_type\":\"video\",\"codec_name\":\"rawvideo\",\"width\":160,\"height\":120},{\"codec_type\":\"audio\",\"codec_name\":\"pcm_s16le\",\"channels\":2,\"sample_rate\":\"48000\"}]}'\n",
            )
            .unwrap();
            fs::set_permissions(&fake_probe, fs::Permissions::from_mode(0o755)).unwrap();
            let fake_tools = FfmpegPaths {
                ffmpeg: "ffmpeg".into(),
                ffprobe: fake_probe,
            };
            assert!(matches!(
                verify_wav(
                    &valid_wav,
                    Duration::from_millis(1_500),
                    Duration::from_millis(100),
                    &fake_tools,
                    CancellationToken::new(),
                )
                .await,
                Err(VerifyFailure::StreamMismatch)
            ));
        }
    }
}
