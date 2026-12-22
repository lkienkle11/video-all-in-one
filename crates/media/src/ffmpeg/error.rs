//! Why an export failed.
use crate::{process_runner::RunError, verification::VerifyFailure};
use std::{fmt, io, path::PathBuf};
use vaio_core::services::subtitle_cues::CueError;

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
    /// A subtitle stream of the source cannot be clipped.
    Subtitles(CueError),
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
            Self::Subtitles(e) => write!(f, "export subtitles failed: {e}"),
        }
    }
}
impl std::error::Error for ExecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Process(e) => Some(e),
            Self::Verification(e) => Some(e),
            Self::Subtitles(e) => Some(e),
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
