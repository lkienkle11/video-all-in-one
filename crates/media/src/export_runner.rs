//! Connects durable export jobs to the FFmpeg pipeline.
use crate::{
    ffmpeg::{self, list_h264_encoders, ExecError, FfmpegPaths},
    ffprobe::{ffprobe_args, parse_ffprobe_json},
    folder_check::{check_output_folder, FolderCheck},
    process_runner::{run, ProcessSpec, Stream},
    verification::VerifyFailure,
};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{pick_h264_encoder, CutMode, ExportMode, ExportPlan, H264Encoder},
        job::{DurationEvidence, FailureKind, FailureStage, Job, JobId},
        media::MediaInfo,
        segment::{normalize, Segment},
        time::TimeMs,
    },
    ports::{
        export_runner::{ExportRunner, RunFailure, RunFuture},
        JobStore,
    },
    services::media_planner::{plan_export, ExportRequest},
};

#[derive(Serialize, Deserialize)]
#[serde(remote = "CutMode")]
enum CutModeJson {
    Fast,
    Precise,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "ExportMode")]
enum ExportModeJson {
    Separate,
    Merged,
}

/// Serializable inputs retained by the job store across restarts.
#[derive(Debug, Serialize, Deserialize)]
pub struct ExportJobPayload {
    /// Absolute source path.
    pub source: PathBuf,
    /// Requested intervals in milliseconds, normalized before planning.
    pub segments: Vec<(u64, u64)>,
    /// Stream copy or precise re-encoding.
    #[serde(with = "CutModeJson")]
    pub cut: CutMode,
    /// Separate outputs or a concatenated output.
    #[serde(with = "ExportModeJson")]
    pub export: ExportMode,
    /// Absolute output directory.
    pub out_dir: PathBuf,
    /// User-selected output name without an extension.
    pub stem: String,
}
impl ExportJobPayload {
    /// Encodes the payload for durable storage.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
    /// Decodes stored inputs without panicking on malformed JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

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
            // A fast cut copies streams, so it needs no encoder and does not probe.
            let encoder = if payload.cut == CutMode::Precise {
                self.encoder_for(&tools.ffmpeg, cancel.clone())
                    .await?
                    .ok_or_else(|| {
                        failure(
                            FailureStage::Planning,
                            FailureKind::Unknown,
                            "this FFmpeg has no H.264 encoder",
                        )
                    })?
            } else {
                H264Encoder::OpenH264
            };
            let plan = tokio::task::spawn_blocking(move || plan(&payload, &info, false, encoder))
                .await
                .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))??;
            #[cfg(debug_assertions)]
            if let Some(failure) =
                injected_failure(std::env::var("VAIO_INJECT_FAILURE").ok().as_deref())
            {
                return Err(failure);
            }
            ffmpeg::execute(&plan, &tools, progress, cancel)
                .await
                .map_err(execution_failure)
        })
    }
    fn cleanup_temp(&self, job: &Job) -> Result<(), RunFailure> {
        let payload = Self::payload(self.store.as_ref(), job.id())?;
        // The port is synchronous; the scheduler invokes cleanup on a blocking worker.
        let tools = self.tools.get();
        let mut command = Command::new(&tools.ffprobe);
        command.args(ffprobe_args(&payload.source).map_err(probe_error)?);
        crate::process_runner::hide_console(&mut command);
        let output = command.output().map_err(|error| {
            let kind = classify_io_error(&error);
            if kind == FailureKind::Unknown {
                probe_error(error)
            } else {
                failure(FailureStage::SourceProbe, kind, error)
            }
        })?;
        if !output.status.success() || !output.stderr.is_empty() {
            return Err(probe_failure(
                &payload.source,
                "FFprobe could not analyze the export source for cleanup",
            ));
        }
        let json = std::str::from_utf8(&output.stdout).map_err(probe_error)?;
        let info = parse_ffprobe_json(json).map_err(probe_error)?;
        // The encoder only changes arguments, never the temp file names cleanup needs.
        let plan = plan(&payload, &info, true, H264Encoder::OpenH264)?;
        for path in plan
            .steps
            .iter()
            .map(|step| &step.temp_output)
            .chain(plan.support_files.iter().map(|file| &file.path))
        {
            if path == &payload.source || plan.outputs.contains(path) {
                continue;
            }
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(failure(
                        FailureStage::Finalization,
                        classify_io_error(&error),
                        format!(
                            "could not remove export temporary file {}: {error}",
                            path.display()
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn failure(stage: FailureStage, kind: FailureKind, error: impl std::fmt::Display) -> RunFailure {
    RunFailure {
        stage,
        kind,
        message: error.to_string(),
        duration: None,
    }
}

fn probe_error(error: impl std::fmt::Display) -> RunFailure {
    failure(FailureStage::SourceProbe, FailureKind::ProbeFailed, error)
}

/// Classifies an I/O error when the operation has no path-specific context.
pub fn classify_io_error(error: &io::Error) -> FailureKind {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            FailureKind::NoPermission
        }
        io::ErrorKind::StorageFull => FailureKind::DiskFull,
        _ => FailureKind::Unknown,
    }
}

/// Classifies the end of FFmpeg's error output by the operating system's wording.
pub fn classify_ffmpeg_stderr(stderr_tail: &str) -> FailureKind {
    let text = stderr_tail.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["no space left on device", "not enough space on the disk"]) {
        FailureKind::DiskFull
    } else if has(&[
        "permission denied",
        "access is denied",
        "read-only file system",
        "operation not permitted",
    ]) {
        FailureKind::NoPermission
    } else {
        FailureKind::Unknown
    }
}

/// `Ok` when the folder is ready or was just created again, otherwise the failure to report.
fn folder_failure(check: FolderCheck, dir: &Path) -> Result<(), RunFailure> {
    let (kind, reason) = match check {
        FolderCheck::Ready | FolderCheck::Created => return Ok(()),
        FolderCheck::NotWritable => (FailureKind::NoPermission, "cannot be written".to_owned()),
        FolderCheck::NotAbsolute => (FailureKind::FolderMissing, "is not an absolute path".into()),
        FolderCheck::IsAFile => (FailureKind::FolderMissing, "is a file".into()),
        FolderCheck::CannotCreate(error) => (FailureKind::FolderMissing, error),
    };
    Err(failure(
        FailureStage::OutputPreparation,
        kind,
        format!("the export folder {} {reason}", dir.display()),
    ))
}

fn probe_failure(source: &Path, detail: &str) -> RunFailure {
    match source.metadata() {
        Err(error) => {
            let kind = match error.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                    FailureKind::SourceMissing
                }
                _ => match classify_io_error(&error) {
                    FailureKind::Unknown => FailureKind::ProbeFailed,
                    kind => kind,
                },
            };
            failure(
                FailureStage::SourceProbe,
                kind,
                format!("{detail}: {error}"),
            )
        }
        Ok(_) => probe_error(detail),
    }
}

#[cfg(debug_assertions)]
fn injected_failure(reason: Option<&str>) -> Option<RunFailure> {
    let kind = FailureKind::from_code(reason?)?;
    let stage = match kind {
        FailureKind::DurationMismatch => {
            return Some(execution_failure(ExecError::Verification(
                VerifyFailure::Duration {
                    expected: Duration::from_millis(15_000),
                    actual: Duration::from_millis(16_074),
                    tolerance: Duration::from_micros(133_333),
                },
            )));
        }
        FailureKind::NoPermission | FailureKind::FolderMissing => FailureStage::OutputPreparation,
        FailureKind::SourceMissing => FailureStage::SourceProbe,
        FailureKind::DiskFull => FailureStage::Execution,
        FailureKind::KeyframeUnavailable
        | FailureKind::ProbeFailed
        | FailureKind::DecodeFailed
        | FailureKind::ContainerMismatch
        | FailureKind::StreamMismatch => FailureStage::Verification,
        FailureKind::Unknown => FailureStage::Unknown,
    };
    Some(failure(
        stage,
        kind,
        format!("injected export failure: {}", kind.code()),
    ))
}

pub fn execution_failure(error: ExecError) -> RunFailure {
    let (stage, kind) = match &error {
        ExecError::Io { source, .. } => {
            let kind = match source.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                    FailureKind::FolderMissing
                }
                _ => classify_io_error(source),
            };
            (FailureStage::Execution, kind)
        }
        ExecError::StepFailed { stderr_tail, .. } => {
            (FailureStage::Execution, classify_ffmpeg_stderr(stderr_tail))
        }
        ExecError::Verification(reason) => {
            let kind = match reason {
                VerifyFailure::Duration { .. } => FailureKind::DurationMismatch,
                VerifyFailure::KeyframeUnavailable => FailureKind::KeyframeUnavailable,
                VerifyFailure::ProbeFailed | VerifyFailure::Metadata(_) => FailureKind::ProbeFailed,
                VerifyFailure::DecodeFailed => FailureKind::DecodeFailed,
                VerifyFailure::Process(_) => FailureKind::Unknown,
            };
            (FailureStage::Verification, kind)
        }
        ExecError::OutputExists(_) => (FailureStage::Finalization, FailureKind::Unknown),
        ExecError::InvalidPlan => (FailureStage::Planning, FailureKind::Unknown),
        ExecError::Cancelled | ExecError::Process(_) => {
            (FailureStage::Execution, FailureKind::Unknown)
        }
    };
    let duration = match &error {
        ExecError::Verification(VerifyFailure::Duration {
            expected,
            actual,
            tolerance,
        }) => {
            let ms = |value: Duration| u64::try_from(value.as_millis()).unwrap_or(u64::MAX);
            Some(DurationEvidence {
                expected_ms: ms(*expected),
                measured_ms: ms(*actual),
                lower_ms: ms(expected.saturating_sub(*tolerance)),
                upper_ms: ms(expected.saturating_add(*tolerance)),
            })
        }
        _ => None,
    };
    RunFailure {
        stage,
        kind,
        message: error.to_string(),
        duration,
    }
}

fn plan(
    payload: &ExportJobPayload,
    info: &MediaInfo,
    recovering: bool,
    precise_encoder: H264Encoder,
) -> Result<ExportPlan, RunFailure> {
    let segments: Vec<_> = payload
        .segments
        .iter()
        .map(|&(a, b)| Segment::new(TimeMs(a), TimeMs(b)))
        .collect();
    let segments = normalize(&segments, info.duration)
        .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))?;
    let exists = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Temp files from the interrupted plan must not cause a numbered replan.
        let temporary = name.contains(".partial.") || name.ends_with(".concat.txt");
        (!recovering || !temporary) && path.exists()
    };
    plan_export(
        &ExportRequest {
            info,
            source: &payload.source,
            segments: &segments,
            cut: payload.cut,
            export: payload.export,
            out_dir: &payload.out_dir,
            stem: &payload.stem,
            precise_encoder,
        },
        &exists,
    )
    .map_err(|error| failure(FailureStage::Planning, FailureKind::Unknown, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_failure_preserves_duration_evidence() {
        let failure = execution_failure(ffmpeg::ExecError::Verification(VerifyFailure::Duration {
            expected: Duration::from_millis(15_000),
            actual: Duration::from_millis(16_074),
            tolerance: Duration::from_micros(133_333),
        }));
        assert_eq!(failure.kind, FailureKind::DurationMismatch);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(
            failure.duration,
            Some(DurationEvidence {
                expected_ms: 15_000,
                measured_ms: 16_074,
                lower_ms: 14_866,
                upper_ms: 15_133,
            })
        );
    }

    #[test]
    fn execution_failure_classifies_decode_errors() {
        let failure =
            execution_failure(ffmpeg::ExecError::Verification(VerifyFailure::DecodeFailed));
        assert_eq!(failure.kind, FailureKind::DecodeFailed);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(failure.duration, None);
    }

    #[test]
    fn execution_failure_classifies_probe_errors() {
        let failure =
            execution_failure(ffmpeg::ExecError::Verification(VerifyFailure::ProbeFailed));
        assert_eq!(failure.kind, FailureKind::ProbeFailed);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(failure.duration, None);
    }

    #[test]
    fn execution_failure_classifies_missing_keyframes() {
        let failure = execution_failure(ffmpeg::ExecError::Verification(
            VerifyFailure::KeyframeUnavailable,
        ));
        assert_eq!(failure.kind, FailureKind::KeyframeUnavailable);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(failure.duration, None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn execution_failure_injection_accepts_only_known_reasons() {
        assert_eq!(
            injected_failure(Some("disk_full")).map(|failure| failure.kind),
            Some(FailureKind::DiskFull)
        );
        assert!(injected_failure(None).is_none());
        assert!(injected_failure(Some("unrecognized")).is_none());
    }
}
