use super::{
    failure::{execution_failure, failure},
    ExportJobPayload, FfmpegExportRunner,
};
use crate::{
    ffmpeg::{list_h264_encoders, ExecError},
    verification::VerifyFailure,
};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{
            pick_h264_encoder, CutMode, ExportMode, ExportPlan, H264Encoder, OutputFormat,
            PlanError,
        },
        job::{FailureKind, FailureStage, JobId},
        media::MediaInfo,
        segment::{normalize, Segment},
        time::TimeMs,
    },
    ports::export_runner::RunFailure,
    services::media_planner::{
        merged_output_matches_source, plan_export, reencode_flags, ExportRequest,
    },
};

pub(super) struct PlanInput<'a> {
    pub(super) job_id: JobId,
    pub(super) payload: &'a ExportJobPayload,
    pub(super) info: &'a MediaInfo,
    pub(super) segments: &'a [Segment],
}

impl FfmpegExportRunner {
    /// The H.264 encoder of the FFmpeg in use, probed once per FFmpeg path.
    async fn encoder_for(
        &self,
        ffmpeg: &Path,
        cancel: CancellationToken,
    ) -> Result<Option<H264Encoder>, RunFailure> {
        {
            let cached = self.encoder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((path, encoder)) = cached.as_ref() {
                if path == ffmpeg {
                    return Ok(*encoder);
                }
            }
        }
        let available = list_h264_encoders(ffmpeg, cancel)
            .await
            .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))?;
        let picked = pick_h264_encoder(&available, std::env::consts::OS);
        *self.encoder.lock().unwrap_or_else(|e| e.into_inner()) = Some((ffmpeg.to_owned(), picked));
        Ok(picked)
    }

    /// Resolves and caches the H.264 encoder, or fails planning if FFmpeg has none.
    pub(super) async fn require_encoder(
        &self,
        encoder: &mut Option<H264Encoder>,
        ffmpeg: &Path,
        cancel: CancellationToken,
    ) -> Result<H264Encoder, RunFailure> {
        if let Some(enc) = *encoder {
            return Ok(enc);
        }
        let picked = self.encoder_for(ffmpeg, cancel).await?.ok_or_else(|| {
            failure(
                FailureStage::Planning,
                FailureKind::Unknown,
                "this FFmpeg has no H.264 encoder",
            )
        })?;
        *encoder = Some(picked);
        Ok(picked)
    }

    pub(super) async fn plan_with_fallback(
        &self,
        input: PlanInput<'_>,
        state: &mut (&mut Option<H264Encoder>, &mut Vec<bool>),
        taken: &[PathBuf],
        cancel: CancellationToken,
    ) -> Result<ExportPlan, RunFailure> {
        let tools = self.tools.get();
        loop {
            let planned = {
                let payload = input.payload.clone();
                let info = input.info.clone();
                let segments = input.segments.to_vec();
                let reencode_snapshot = state.1.clone();
                let taken = taken.to_vec();
                let job_id = input.job_id;
                let enc = state.0.unwrap_or(H264Encoder::OpenH264);
                tokio::task::spawn_blocking(move || {
                    plan(
                        &payload,
                        &info,
                        &segments,
                        enc,
                        &reencode_snapshot,
                        job_id,
                        &taken,
                    )
                })
                .await
                .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))?
            };
            match planned {
                Ok(plan) => return Ok(plan),
                Err(PlanError::OutputEqualsSource)
                    if input.payload.output_format() == OutputFormat::Source
                        && input.info.video.is_some() =>
                {
                    if !flip_conflicting_copy_to_reencode(input.payload, input.segments, state.1) {
                        return Err(failure(
                            FailureStage::Planning,
                            FailureKind::Unknown,
                            PlanError::OutputEqualsSource,
                        ));
                    }
                    self.require_encoder(state.0, &tools.ffmpeg, cancel.clone())
                        .await?;
                }
                Err(error) => {
                    return Err(failure(FailureStage::Planning, FailureKind::Unknown, error));
                }
            }
        }
    }

    /// Resolves an H.264 encoder during a Fast duration-mismatch fallback, returning the
    /// original duration mismatch error if FFmpeg has no H.264 encoder.
    pub(super) async fn resolve_fallback_encoder(
        &self,
        encoder: &mut Option<H264Encoder>,
        has_video: bool,
        duration_err: VerifyFailure,
        ffmpeg: &Path,
        cancel: CancellationToken,
    ) -> Result<(), RunFailure> {
        if encoder.is_some() || !has_video {
            return Ok(());
        }
        match self.encoder_for(ffmpeg, cancel.clone()).await {
            Ok(Some(found)) => {
                *encoder = Some(found);
                Ok(())
            }
            Ok(None) => Err(execution_failure(ExecError::Verification(duration_err))),
            Err(err) => {
                if cancel.is_cancelled() {
                    Err(execution_failure(ExecError::Cancelled))
                } else {
                    Err(err)
                }
            }
        }
    }
}

pub(super) fn needs_keyframe_probe(payload: &ExportJobPayload, info: &MediaInfo) -> bool {
    if payload.output_format() != OutputFormat::Source || info.video.is_none() {
        return false;
    }
    match payload.export {
        ExportMode::Separate => {
            reencode_flags(&payload.source, ExportMode::Separate, &[false])
                != reencode_flags(&payload.source, ExportMode::Separate, &[true])
        }
        ExportMode::Merged => !merged_output_matches_source(
            &payload.source,
            &payload.out_dir,
            &payload.stem,
            CutMode::Fast,
        ),
    }
}

pub(super) fn normalize_segments(
    payload: &ExportJobPayload,
    info: &MediaInfo,
) -> Result<Vec<Segment>, RunFailure> {
    let segments: Vec<_> = payload
        .segments
        .iter()
        .map(|&(a, b)| Segment::new(TimeMs(a), TimeMs(b)))
        .collect();
    normalize(&segments, info.duration)
        .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))
}

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

pub(super) fn copy_extension(source: &Path) -> String {
    source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "mkv".to_string())
}

/// Switches copy segments that would overwrite `payload.source` to MP4 re-encode.
/// Returns `true` if at least one segment was switched.
fn flip_conflicting_copy_to_reencode(
    payload: &ExportJobPayload,
    segments: &[Segment],
    reencode: &mut Vec<bool>,
) -> bool {
    if reencode.len() < segments.len() {
        reencode.resize(segments.len(), false);
    }
    match payload.export {
        ExportMode::Merged => {
            if reencode.iter().all(|&flag| flag) {
                false
            } else {
                reencode.fill(true);
                true
            }
        }
        ExportMode::Separate => {
            let ext = copy_extension(&payload.source);
            let mut changed = false;
            for (i, flag) in reencode.iter_mut().enumerate().take(segments.len()) {
                if !*flag {
                    let candidate =
                        payload
                            .out_dir
                            .join(format!("{}-{:02}.{ext}", payload.stem, i + 1));
                    if same_path(&candidate, &payload.source) {
                        *flag = true;
                        changed = true;
                    }
                }
            }
            changed
        }
    }
}

fn plan(
    payload: &ExportJobPayload,
    info: &MediaInfo,
    segments: &[Segment],
    precise_encoder: H264Encoder,
    reencode: &[bool],
    job_id: JobId,
    taken: &[PathBuf],
) -> Result<ExportPlan, PlanError> {
    let exists = |path: &Path| path.exists() || taken.iter().any(|p| same_path(p, path));
    plan_export(
        &ExportRequest {
            info,
            source: &payload.source,
            segments,
            cut: payload.cut,
            export: payload.export,
            format: payload.output_format(),
            out_dir: &payload.out_dir,
            stem: &payload.stem,
            precise_encoder,
            reencode,
            job_id: Some(job_id),
        },
        &exists,
    )
}
