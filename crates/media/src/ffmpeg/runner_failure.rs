use crate::{ffmpeg::ExecError, folder_check::FolderCheck, verification::VerifyFailure};
use std::{io, path::Path, time::Duration};
use vaio_core::{
    domain::job::{DurationEvidence, FailureKind, FailureStage},
    ports::export_runner::RunFailure,
};

pub(super) fn failure(
    stage: FailureStage,
    kind: FailureKind,
    error: impl std::fmt::Display,
) -> RunFailure {
    RunFailure {
        stage,
        kind,
        message: error.to_string(),
        duration: None,
    }
}

pub(super) fn probe_error(error: impl std::fmt::Display) -> RunFailure {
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
pub(super) fn folder_failure(check: FolderCheck, dir: &Path) -> Result<(), RunFailure> {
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

pub(super) fn probe_failure(source: &Path, detail: &str) -> RunFailure {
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
pub(super) fn injected_failure(reason: Option<&str>) -> Option<RunFailure> {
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
                VerifyFailure::ContainerMismatch => FailureKind::ContainerMismatch,
                VerifyFailure::StreamMismatch => FailureKind::StreamMismatch,
                VerifyFailure::Process(_) => FailureKind::Unknown,
            };
            (FailureStage::Verification, kind)
        }
        ExecError::OutputExists(_) => (FailureStage::Finalization, FailureKind::Unknown),
        ExecError::InvalidPlan => (FailureStage::Planning, FailureKind::Unknown),
        ExecError::Subtitles(_) => (FailureStage::Execution, FailureKind::Unknown),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_failure_preserves_duration_evidence() {
        let failure = execution_failure(ExecError::Verification(VerifyFailure::Duration {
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
        let failure = execution_failure(ExecError::Verification(VerifyFailure::DecodeFailed));
        assert_eq!(failure.kind, FailureKind::DecodeFailed);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(failure.duration, None);
    }

    #[test]
    fn execution_failure_classifies_probe_errors() {
        let failure = execution_failure(ExecError::Verification(VerifyFailure::ProbeFailed));
        assert_eq!(failure.kind, FailureKind::ProbeFailed);
        assert_eq!(failure.stage, FailureStage::Verification);
        assert_eq!(failure.duration, None);
    }

    #[test]
    fn execution_failure_classifies_missing_keyframes() {
        let failure =
            execution_failure(ExecError::Verification(VerifyFailure::KeyframeUnavailable));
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
