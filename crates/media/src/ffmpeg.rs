//! Executes planned exports through the media process runner.
use crate::{
    process_runner::{run, ProcessSpec, RunError, Stream},
    progress_parser::parse_progress_line,
    verification::{self, VerifyFailure},
};
use std::{
    fmt, io,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::export::{ExportPlan, PlanStep};
use vaio_core::domain::tool::Tool;

mod durations;
mod encoders;
mod files;
pub(crate) mod wav_verify;

pub use encoders::{list_h264_encoders, parse_h264_encoders};

/// Caller-resolved executables; media does not depend on platform resolution.
pub struct FfmpegPaths {
    /// FFmpeg executable.
    pub ffmpeg: PathBuf,
    /// FFprobe executable.
    pub ffprobe: PathBuf,
}

/// An export failure.
#[derive(Debug)]
pub enum ExecError {
    /// The caller cancelled execution.
    Cancelled,
    /// A final name was taken before publication.
    OutputExists(PathBuf),
    /// A filesystem operation failed in the named output folder.
    Io { folder: PathBuf, source: io::Error },
    /// FFmpeg could not start or finish.
    Process(RunError),
    /// FFmpeg exited unsuccessfully; `stderr_tail` is the redacted end of its error output.
    StepFailed {
        code: Option<i32>,
        stderr_tail: String,
    },
    /// Output metadata or decoding failed validation.
    Verification(VerifyFailure),
    /// The plan is not a supported FFmpeg cut or concat plan.
    InvalidPlan,
}
impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("export cancelled"),
            Self::OutputExists(path) => {
                write!(f, "export name is already taken: {}", path.display())
            }
            Self::Io { folder, source } if source.kind() == io::ErrorKind::PermissionDenied => {
                write!(f, "the folder is not writable: {}", folder.display())
            }
            Self::Io { folder, source } => write!(
                f,
                "export file operation failed in {}: {source}",
                folder.display()
            ),
            Self::Process(e) => write!(f, "export process failed: {e}"),
            Self::StepFailed { code, stderr_tail } if stderr_tail.trim().is_empty() => {
                write!(f, "FFmpeg export failed (exit code {code:?})")
            }
            Self::StepFailed { code, stderr_tail } => write!(
                f,
                "FFmpeg export failed (exit code {code:?}): {}",
                stderr_tail.trim()
            ),
            Self::Verification(e) => write!(f, "export verification failed: {e}"),
            Self::InvalidPlan => f.write_str("invalid FFmpeg export plan"),
        }
    }
}
impl std::error::Error for ExecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Process(e) => Some(e),
            Self::Verification(e) => Some(e),
            _ => None,
        }
    }
}
impl From<RunError> for ExecError {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Cancelled => Self::Cancelled,
            other => Self::Process(other),
        }
    }
}
impl From<VerifyFailure> for ExecError {
    fn from(error: VerifyFailure) -> Self {
        match error {
            VerifyFailure::Process(RunError::Cancelled) => Self::Cancelled,
            other => Self::Verification(other),
        }
    }
}

fn file_error(path: &Path, error: io::Error) -> ExecError {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return ExecError::OutputExists(path.to_owned());
    }
    ExecError::Io {
        folder: path.parent().unwrap_or(path).to_owned(),
        source: error,
    }
}

fn check_cancel(cancel: &CancellationToken) -> Result<(), ExecError> {
    if cancel.is_cancelled() {
        Err(ExecError::Cancelled)
    } else {
        Ok(())
    }
}

/// Executes and verifies each step, then publishes the planned outputs.
pub async fn execute(
    plan: &ExportPlan,
    tools: &FfmpegPaths,
    on_progress: impl FnMut(f32),
    cancel: CancellationToken,
) -> Result<Vec<PathBuf>, ExecError> {
    execute_with_failed_step(plan, tools, on_progress, cancel)
        .await
        .map_err(|(error, _)| error)
}

/// Like [`execute`], also returning the index of the failing step when a step fails.
pub(crate) async fn execute_with_failed_step(
    plan: &ExportPlan,
    tools: &FfmpegPaths,
    mut on_progress: impl FnMut(f32),
    cancel: CancellationToken,
) -> Result<Vec<PathBuf>, (ExecError, Option<usize>)> {
    check_cancel(&cancel).map_err(|e| (e, None))?;
    let mut created = files::Created::default();
    // Ownership is recorded only after exclusive file creation or publication.
    // Dropping the future also rolls back every file owned by this execution.
    let result = execute_steps(plan, tools, &mut on_progress, &cancel, &mut created).await;
    match result {
        Ok(()) => {
            created.cleanup(&plan.outputs).map_err(|e| (e, None))?;
            check_cancel(&cancel).map_err(|e| (e, None))?;
            created.disarm();
            on_progress(1.0);
            Ok(plan.outputs.clone())
        }
        Err((error, step_index)) => {
            created.cleanup(&[]).map_err(|e| (e, None))?;
            Err((error, step_index))
        }
    }
}

/// Tracks cumulative progress across sequential FFmpeg steps.
pub(crate) struct StepProgress {
    completed: f64,
    total: f64,
    last: f32,
}
impl StepProgress {
    pub(crate) fn new(total: f64) -> Self {
        Self {
            completed: 0.0,
            total,
            last: 0.0,
        }
    }
    pub(crate) fn advance(&mut self, step_secs: f64, on_progress: &mut impl FnMut(f32)) {
        self.completed += step_secs;
        self.last = self
            .last
            .max(((self.completed / self.total) as f32).min(1.0 - f32::EPSILON));
        on_progress(self.last);
    }
}

/// Owns staged temporary files across per-cut retries and rolls all back on failure or cancel.
#[derive(Default)]
pub(crate) struct StagedFiles(files::Created);
impl StagedFiles {
    pub(crate) async fn run_step(
        &mut self,
        step: &PlanStep,
        expectation: (std::time::Duration, std::time::Duration),
        tools: &FfmpegPaths,
        cancel: &CancellationToken,
        on_progress: &mut impl FnMut(f32),
        progress_state: &mut StepProgress,
    ) -> Result<(), ExecError> {
        run_and_verify_step(
            step,
            expectation,
            tools,
            cancel,
            &mut self.0,
            on_progress,
            progress_state,
        )
        .await
    }
    pub(crate) fn discard(&mut self, path: &Path) -> Result<(), ExecError> {
        self.0.discard(path)
    }
    pub(crate) fn rollback(&mut self) -> Result<(), ExecError> {
        self.0.cleanup(&[])
    }
    pub(crate) fn publish_all(
        &mut self,
        steps: &[PlanStep],
        cancel: &CancellationToken,
        mut on_progress: impl FnMut(f32),
    ) -> Result<Vec<PathBuf>, ExecError> {
        check_cancel(cancel)?;
        let mut outputs = Vec::with_capacity(steps.len());
        for step in steps {
            check_cancel(cancel)?;
            if step.temp_output != step.final_output {
                self.0.publish(&step.temp_output, &step.final_output)?;
            }
            outputs.push(step.final_output.clone());
        }
        self.0.cleanup(&outputs)?;
        check_cancel(cancel)?;
        self.0.disarm();
        on_progress(1.0);
        Ok(outputs)
    }
}

pub(crate) async fn step_expectations(
    plan: &ExportPlan,
    tools: &FfmpegPaths,
    cancel: &CancellationToken,
) -> Result<Vec<(std::time::Duration, std::time::Duration)>, ExecError> {
    durations::expectations(plan, tools, cancel).await
}

async fn run_and_verify_step(
    step: &PlanStep,
    (duration, tolerance): (std::time::Duration, std::time::Duration),
    tools: &FfmpegPaths,
    cancel: &CancellationToken,
    created: &mut files::Created,
    on_progress: &mut impl FnMut(f32),
    progress_state: &mut StepProgress,
) -> Result<(), ExecError> {
    check_cancel(cancel)?;
    if step.program != Tool::Ffmpeg {
        return Err(ExecError::InvalidPlan);
    }
    created.reserve(&step.temp_output)?;
    // FFmpeg may overwrite only the empty file we exclusively reserved.
    // The planner's -n would reject that reservation. Final publication is
    // separately exclusive, including a name taken while FFmpeg is running.
    let mut args = step.args.clone();
    for arg in &mut args {
        if arg == "-n" {
            *arg = "-y".into();
        }
    }
    args.insert(0, "-y".into());
    if !args.iter().any(|a| a == "-progress") {
        args.splice(0..0, ["-progress".into(), "pipe:1".into()]);
    }
    let step_secs = duration.as_secs_f64();
    let status = run(
        ProcessSpec {
            program: tools.ffmpeg.clone(),
            args,
            cwd: None,
        },
        |stream, line| {
            if stream == Stream::Stdout {
                if let Some(update) = parse_progress_line(line) {
                    let time = if update.done {
                        step_secs
                    } else {
                        (update.out_time.0 as f64 / 1_000.0).min(step_secs)
                    };
                    // Reserve 1.0 for the point after verification and cleanup.
                    let fraction =
                        ((progress_state.completed + time) / progress_state.total) as f32;
                    progress_state.last = progress_state.last.max(fraction.min(1.0 - f32::EPSILON));
                    on_progress(progress_state.last);
                }
            }
        },
        cancel.clone(),
    )
    .await?;
    check_cancel(cancel)?;
    if status.code != Some(0) {
        return Err(ExecError::StepFailed {
            code: status.code,
            stderr_tail: status.stderr_tail,
        });
    }
    if step
        .temp_output
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        // Merge pieces are written directly. Only the final output has a duration bound.
        wav_verify::verify_wav_step(
            &step.temp_output,
            duration,
            (step.temp_output != step.final_output).then_some(tolerance),
            tools,
            cancel.clone(),
        )
        .await?;
    } else {
        verification::verify(
            &step.temp_output,
            duration,
            tolerance,
            tools,
            cancel.clone(),
        )
        .await?;
    }
    check_cancel(cancel)?;
    Ok(())
}

async fn execute_steps(
    plan: &ExportPlan,
    tools: &FfmpegPaths,
    on_progress: &mut impl FnMut(f32),
    cancel: &CancellationToken,
    created: &mut files::Created,
) -> Result<(), (ExecError, Option<usize>)> {
    let durations = durations::expectations(plan, tools, cancel)
        .await
        .map_err(|e| (e, None))?;
    let total: f64 = durations
        .iter()
        .map(|(duration, _)| duration.as_secs_f64())
        .sum();
    if total <= 0.0 {
        return Err((ExecError::InvalidPlan, None));
    }
    for file in &plan.support_files {
        check_cancel(cancel).map_err(|e| (e, None))?;
        created
            .write_support(&file.path, &file.contents)
            .map_err(|e| (e, None))?;
    }
    on_progress(0.0);
    let mut progress_state = StepProgress::new(total);
    for (step_index, (step, &(duration, tolerance))) in
        plan.steps.iter().zip(&durations).enumerate()
    {
        run_and_verify_step(
            step,
            (duration, tolerance),
            tools,
            cancel,
            created,
            on_progress,
            &mut progress_state,
        )
        .await
        .map_err(|e| (e, Some(step_index)))?;
        if step.temp_output != step.final_output {
            created
                .publish(&step.temp_output, &step.final_output)
                .map_err(|e| (e, Some(step_index)))?;
        }
        progress_state.advance(duration.as_secs_f64(), on_progress);
    }
    check_cancel(cancel).map_err(|e| (e, None))
}

#[cfg(test)]
#[path = "ffmpeg_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ffmpeg_more_tests.rs"]
mod more_tests;
