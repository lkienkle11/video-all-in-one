//! Connects durable export jobs to the FFmpeg pipeline.
use crate::{
    ffmpeg::{self, ExecError, FfmpegPaths},
    ffprobe::{ffprobe_args, parse_ffprobe_json},
    folder_check::check_output_folder,
    process_runner::{run, ProcessSpec, RunError, Stream},
    verification::{source_keyframes, starts_on_keyframe, VerifyFailure},
};
#[cfg(debug_assertions)]
use failure::injected_failure;
use failure::{failure, folder_failure, probe_error, probe_failure};
use planning::{needs_keyframe_probe, normalize_segments, PlanInput};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{ExportMode, H264Encoder, OutputFormat, PlanStep},
        job::{FailureKind, FailureStage, Job, JobId},
    },
    ports::{
        export_runner::{ExportRunner, RunFailure, RunFuture},
        JobStore,
    },
    services::media_planner::reencode_flags,
};

#[path = "ffmpeg/runner_cleanup.rs"]
mod cleanup;
#[path = "ffmpeg/runner_failure.rs"]
mod failure;
#[path = "ffmpeg/runner_payload.rs"]
mod payload;
#[path = "ffmpeg/runner_planning.rs"]
mod planning;

pub use failure::{classify_ffmpeg_stderr, classify_io_error, execution_failure};
pub use payload::ExportJobPayload;

/// Executable paths that the host can replace while the runner is alive.
/// Clones share one value, so a change made through any clone reaches every reader.
#[derive(Clone)]
pub struct ToolPathsCell(Arc<RwLock<Arc<FfmpegPaths>>>);
impl ToolPathsCell {
    pub fn new(paths: FfmpegPaths) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(paths))))
    }
    /// The paths in force now; later changes do not affect the returned value.
    pub fn get(&self) -> Arc<FfmpegPaths> {
        // A poisoned lock still holds a complete value: the guarded data is one Arc.
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Replaces the paths for every reader of this cell.
    pub fn set(&self, paths: FfmpegPaths) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(paths);
    }
}

/// Media adapter backed by stored job inputs and host-resolved executables.
pub struct FfmpegExportRunner {
    store: Arc<dyn JobStore>,
    tools: ToolPathsCell,
    /// The encoder picked for the FFmpeg at the stored path; a new path is probed again.
    encoder: Mutex<Option<(PathBuf, Option<H264Encoder>)>>,
}
impl FfmpegExportRunner {
    /// Uses the same store as the scheduler; executable resolution belongs to the host.
    pub fn new(store: Arc<dyn JobStore>, tools: FfmpegPaths) -> Self {
        Self::with_shared_tools(store, ToolPathsCell::new(tools))
    }
    /// Reads the paths from `tools` on every run, so the host can change them later.
    pub fn with_shared_tools(store: Arc<dyn JobStore>, tools: ToolPathsCell) -> Self {
        Self {
            store,
            tools,
            encoder: Mutex::new(None),
        }
    }

    fn payload(store: &dyn JobStore, id: JobId) -> Result<ExportJobPayload, RunFailure> {
        let stored = store
            .get(id)
            .map_err(|error| RunFailure::new(FailureKind::Unknown, error.to_string()))?;
        ExportJobPayload::from_json(&stored.payload).map_err(|error| {
            failure(
                FailureStage::Planning,
                FailureKind::Unknown,
                format!("invalid export job payload: {error}"),
            )
        })
    }
}
impl ExportRunner for FfmpegExportRunner {
    fn run<'a>(
        &'a self,
        job: &'a Job,
        progress: &'a mut (dyn FnMut(f32) + Send),
        cancel: CancellationToken,
    ) -> RunFuture<'a> {
        Box::pin(async move {
            let tools = self.tools.get();
            let store = self.store.clone();
            let id = job.id();
            // The folder can have been deleted or locked since the job was queued.
            let payload = tokio::task::spawn_blocking(move || {
                let payload = Self::payload(store.as_ref(), id)?;
                folder_failure(check_output_folder(&payload.out_dir), &payload.out_dir)?;
                Ok::<_, RunFailure>(payload)
            })
            .await
            .map_err(|error| {
                failure(FailureStage::OutputPreparation, FailureKind::Unknown, error)
            })??;
            let args = ffprobe_args(&payload.source).map_err(probe_error)?;
            let mut json = String::new();
            let mut diagnostics = false;
            let status = run(
                ProcessSpec {
                    program: tools.ffprobe.clone(),
                    args,
                    cwd: None,
                },
                |stream, line| {
                    if stream == Stream::Stderr {
                        diagnostics = true;
                    }
                    if stream == Stream::Stdout && json.len() <= 1_048_576 {
                        json.push_str(line);
                        json.push('\n');
                    }
                },
                cancel.clone(),
            )
            .await
            .map_err(probe_error)?;
            if status.code != Some(0) || diagnostics || json.len() > 1_048_576 {
                let error = tokio::task::spawn_blocking(move || {
                    probe_failure(
                        &payload.source,
                        "FFprobe could not analyze the export source",
                    )
                })
                .await
                .map_err(probe_error)?;
                return Err(error);
            }
            let info = parse_ffprobe_json(&json).map_err(probe_error)?;
            let segments = normalize_segments(&payload, &info)?;
            // An audio-only source has no frames to keep exact, so it stays a stream copy.
            let video_copy =
                payload.output_format() == OutputFormat::Source && info.video.is_some();
            let reencode = if video_copy && payload.force_reencode {
                vec![true; segments.len()]
            } else if video_copy && needs_keyframe_probe(&payload) {
                let keys = source_keyframes(&payload.source, &tools, cancel.clone())
                    .await
                    .map_err(|error| match error {
                        VerifyFailure::Process(RunError::Cancelled) => {
                            execution_failure(ExecError::Cancelled)
                        }
                        VerifyFailure::KeyframeUnavailable => failure(
                            FailureStage::SourceProbe,
                            FailureKind::KeyframeUnavailable,
                            error,
                        ),
                        other => execution_failure(ExecError::Verification(other)),
                    })?;
                let on_keyframe: Vec<bool> = segments
                    .iter()
                    .map(|segment| {
                        starts_on_keyframe(
                            &payload.source,
                            Duration::from_millis(segment.start().0),
                            Duration::from_millis(segment.end().0),
                            &keys,
                        )
                    })
                    .collect();
                reencode_flags(&payload.source, payload.export, &on_keyframe)
            } else if video_copy {
                reencode_flags(
                    &payload.source,
                    payload.export,
                    &vec![false; segments.len()],
                )
            } else {
                Vec::new()
            };
            let needs_encoder =
                payload.output_format() == OutputFormat::Mp4 || reencode.iter().any(|&flag| flag);
            let mut encoder = None;
            if needs_encoder {
                self.require_encoder(&mut encoder, &tools.ffmpeg, cancel.clone())
                    .await?;
            }
            #[cfg(debug_assertions)]
            if let Some(failure) =
                injected_failure(std::env::var("VAIO_INJECT_FAILURE").ok().as_deref())
            {
                return Err(failure);
            }
            let mut reencode = reencode;
            let mut max_progress: Option<f32> = None;
            let mut forward_progress = |value: f32| {
                if !value.is_finite() {
                    return;
                }
                let clamped = value.clamp(0.0, 1.0);
                if matches!(max_progress, Some(prev) if clamped < prev) {
                    return;
                }
                max_progress = Some(clamped);
                progress(clamped);
            };
            let subtitles = ffmpeg::SubtitleSource {
                source: &payload.source,
                info: &info,
                segments: &segments,
            };
            if payload.export == ExportMode::Separate {
                let mut current_plan = self
                    .plan_with_fallback(
                        PlanInput {
                            job_id: id,
                            payload: &payload,
                            info: &info,
                            segments: &segments,
                        },
                        &mut (&mut encoder, &mut reencode),
                        &[],
                    )
                    .await?;
                let expectations = ffmpeg::step_expectations(&current_plan, &tools, &cancel)
                    .await
                    .map_err(execution_failure)?;
                let total: f64 = expectations.iter().map(|(d, _)| d.as_secs_f64()).sum();
                if total <= 0.0 || expectations.len() != segments.len() {
                    return Err(execution_failure(ExecError::InvalidPlan));
                }
                forward_progress(0.0);
                let mut progress_state = ffmpeg::StepProgress::new(total);
                let mut staged = ffmpeg::StagedFiles::default();
                let mut staged_steps: Vec<Option<PlanStep>> = vec![None; segments.len()];
                for i in 0..segments.len() {
                    let mut step = current_plan.steps[i].clone();
                    let expectation = expectations[i];
                    loop {
                        match staged
                            .run_step(
                                &step,
                                expectation,
                                &tools,
                                &cancel,
                                &mut forward_progress,
                                &mut progress_state,
                            )
                            .await
                        {
                            Ok(()) => {
                                if let Err(error) =
                                    subtitles.add(&step.temp_output, i, &tools, &cancel).await
                                {
                                    let _ = staged.rollback();
                                    return Err(execution_failure(error));
                                }
                                progress_state
                                    .advance(expectation.0.as_secs_f64(), &mut forward_progress);
                                staged_steps[i] = Some(step);
                                break;
                            }
                            Err(ExecError::Verification(
                                duration_err @ VerifyFailure::Duration { .. },
                            )) if payload.output_format() == OutputFormat::Source
                                && !cancel.is_cancelled()
                                && !reencode.get(i).copied().unwrap_or(false) =>
                            {
                                if let Err(cleanup_err) = staged.discard(&step.temp_output) {
                                    let _ = staged.rollback();
                                    return Err(execution_failure(cleanup_err));
                                }
                                if reencode.len() < segments.len() {
                                    reencode.resize(segments.len(), false);
                                }
                                reencode[i] = true;
                                if let Err(err) = self
                                    .resolve_fallback_encoder(
                                        &mut encoder,
                                        info.video.is_some(),
                                        duration_err,
                                        &tools.ffmpeg,
                                        cancel.clone(),
                                    )
                                    .await
                                {
                                    let _ = staged.rollback();
                                    return Err(err);
                                }
                                let taken: Vec<PathBuf> = staged_steps
                                    .iter()
                                    .flatten()
                                    .flat_map(|s| [s.temp_output.clone(), s.final_output.clone()])
                                    .collect();
                                current_plan = match self
                                    .plan_with_fallback(
                                        PlanInput {
                                            job_id: id,
                                            payload: &payload,
                                            info: &info,
                                            segments: &segments,
                                        },
                                        &mut (&mut encoder, &mut reencode),
                                        &taken,
                                    )
                                    .await
                                {
                                    Ok(p) => p,
                                    Err(err) => {
                                        let _ = staged.rollback();
                                        return Err(err);
                                    }
                                };
                                step = current_plan.steps[i].clone();
                            }
                            Err(error) => {
                                let _ = staged.rollback();
                                return Err(execution_failure(error));
                            }
                        }
                    }
                }
                let final_steps: Vec<PlanStep> = staged_steps.into_iter().flatten().collect();
                return match staged.publish_all(&final_steps, &cancel, &mut forward_progress) {
                    Ok(outputs) => Ok(outputs),
                    Err(error) => {
                        let _ = staged.rollback();
                        Err(execution_failure(error))
                    }
                };
            }
            loop {
                let current_plan = self
                    .plan_with_fallback(
                        PlanInput {
                            job_id: id,
                            payload: &payload,
                            info: &info,
                            segments: &segments,
                        },
                        &mut (&mut encoder, &mut reencode),
                        &[],
                    )
                    .await?;
                match ffmpeg::execute_with_failed_step(
                    &current_plan,
                    Some(subtitles),
                    &tools,
                    &mut forward_progress,
                    cancel.clone(),
                )
                .await
                {
                    Ok(outputs) => return Ok(outputs),
                    Err((
                        ExecError::Verification(duration_err @ VerifyFailure::Duration { .. }),
                        _,
                    )) if payload.output_format() == OutputFormat::Source
                        && !cancel.is_cancelled() =>
                    {
                        let retry_needed =
                            (0..segments.len()).any(|i| !reencode.get(i).copied().unwrap_or(false));
                        if !retry_needed {
                            return Err(execution_failure(ExecError::Verification(duration_err)));
                        }
                        reencode = vec![true; segments.len()];
                        self.resolve_fallback_encoder(
                            &mut encoder,
                            info.video.is_some(),
                            duration_err,
                            &tools.ffmpeg,
                            cancel.clone(),
                        )
                        .await?;
                    }
                    Err((error, _)) => return Err(execution_failure(error)),
                }
            }
        })
    }
    fn cleanup_temp(&self, job: &Job) -> Result<(), RunFailure> {
        let payload = Self::payload(self.store.as_ref(), job.id())?;
        cleanup::remove_job_temps(&payload, job.id())
    }
}
