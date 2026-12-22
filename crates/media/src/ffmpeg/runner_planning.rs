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
        export::{pick_h264_encoder, ExportPlan, H264Encoder, PlanError},
        job::{FailureKind, FailureStage, JobId},
        media::MediaInfo,
        segment::{normalize, Segment},
        time::TimeMs,
    },
    ports::export_runner::RunFailure,
    services::media_planner::{plan_export, reencode_flags, ExportRequest},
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
    ) -> Result<ExportPlan, RunFailure> {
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
        .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))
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

/// Whether a keyframe can change the decision between stream copy and re-encode.
pub(super) fn needs_keyframe_probe(payload: &ExportJobPayload) -> bool {
    reencode_flags(&payload.source, payload.export, &[false])
        != reencode_flags(&payload.source, payload.export, &[true])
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
