//! Job identity, kinds, lifecycle states and the transition rules between them.

use std::error::Error;
use std::fmt;

/// Identifier of a job in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JobId(pub i64);

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Cuts a section out of a source file.
    Cut,
    /// Joins several files into one.
    Merge,
    /// Fetches a segment of an online source.
    Download,
}

/// Where a job is in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobState {
    /// Waiting to start.
    Queued,
    /// Currently executing.
    Running,
    /// Finished without error.
    Succeeded,
    /// Stopped with an error; may be retried.
    Failed,
    /// Stopped by the user before it finished.
    Cancelled,
}

/// A plain-language category for a job failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    NoPermission,
    DiskFull,
    SourceMissing,
    FolderMissing,
    DurationMismatch,
    KeyframeUnavailable,
    ProbeFailed,
    DecodeFailed,
    ContainerMismatch,
    StreamMismatch,
    Unknown,
}

impl FailureKind {
    /// The stable code written to the job store.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoPermission => "no_permission",
            Self::DiskFull => "disk_full",
            Self::SourceMissing => "source_missing",
            Self::FolderMissing => "folder_missing",
            Self::DurationMismatch => "duration_mismatch",
            Self::KeyframeUnavailable => "keyframe_unavailable",
            Self::ProbeFailed => "probe_failed",
            Self::DecodeFailed => "decode_failed",
            Self::ContainerMismatch => "container_mismatch",
            Self::StreamMismatch => "stream_mismatch",
            Self::Unknown => "unknown",
        }
    }

    /// Recognizes a failure code, including the explicit `unknown` code.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "no_permission" => Self::NoPermission,
            "disk_full" => Self::DiskFull,
            "source_missing" => Self::SourceMissing,
            "folder_missing" => Self::FolderMissing,
            "duration_mismatch" => Self::DurationMismatch,
            "keyframe_unavailable" => Self::KeyframeUnavailable,
            "probe_failed" => Self::ProbeFailed,
            "decode_failed" => Self::DecodeFailed,
            "container_mismatch" => Self::ContainerMismatch,
            "stream_mismatch" => Self::StreamMismatch,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }
}

/// The operation that failed while preparing or running an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureStage {
    OutputPreparation,
    SourceProbe,
    Planning,
    Execution,
    Verification,
    Finalization,
    Unknown,
}

/// The verifier's expected duration, measurement, and acceptance bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurationEvidence {
    pub expected_ms: u64,
    pub measured_ms: u64,
    pub lower_ms: u64,
    pub upper_ms: u64,
}

/// Whether a job may move from `from` to `to`.
///
/// Allowed: Queued to Running or Cancelled, Running to Succeeded, Failed or
/// Cancelled, and Failed back to Queued for a retry. Nothing else is allowed.
pub fn can_transition(from: JobState, to: JobState) -> bool {
    matches!(
        (from, to),
        (JobState::Queued, JobState::Running)
            | (JobState::Queued, JobState::Cancelled)
            | (JobState::Running, JobState::Succeeded)
            | (JobState::Running, JobState::Failed)
            | (JobState::Running, JobState::Cancelled)
            | (JobState::Failed, JobState::Queued)
    )
}

/// A rejected transition, carrying the state the job was in and the one requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTransition {
    pub from: JobState,
    pub to: JobState,
}

impl fmt::Display for InvalidTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot move a job from {:?} to {:?}", self.from, self.to)
    }
}

impl Error for InvalidTransition {}

/// A job in the queue. Fields are private so every state change goes through `transition`.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    id: JobId,
    kind: JobKind,
    state: JobState,
    error: Option<String>,
    failure_kind: Option<FailureKind>,
}

impl Job {
    /// A new job, queued and without an error.
    pub fn new(id: JobId, kind: JobKind) -> Job {
        Job {
            id,
            kind,
            state: JobState::Queued,
            error: None,
            failure_kind: None,
        }
    }

    /// Restores a job read from storage. No validation: the caller vouches for the values.
    pub fn from_parts(
        id: JobId,
        kind: JobKind,
        state: JobState,
        error: Option<String>,
        failure_kind: Option<FailureKind>,
    ) -> Job {
        Job {
            id,
            kind,
            state,
            error,
            failure_kind: if state == JobState::Failed {
                failure_kind
            } else {
                None
            },
        }
    }

    /// The queue identifier of this job.
    pub fn id(&self) -> JobId {
        self.id
    }

    /// What this job does.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// The current lifecycle state.
    pub fn state(&self) -> JobState {
        self.state
    }

    /// The error text, set only while the job is `Failed`.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The category recorded for a failed job, if one is available.
    pub fn failure_kind(&self) -> Option<FailureKind> {
        self.failure_kind
    }

    /// Moves the job to `to` when `can_transition` allows it; otherwise leaves the job unchanged.
    ///
    /// A transition to `Failed` keeps `error`. Every other transition clears it, so a
    /// retry to `Queued` has no error.
    pub fn transition(
        &mut self,
        to: JobState,
        error: Option<String>,
    ) -> Result<(), InvalidTransition> {
        self.transition_with_failure_kind(to, error, None)
    }

    /// Moves the job and keeps both the error detail and kind only for `Failed`.
    pub fn transition_with_failure_kind(
        &mut self,
        to: JobState,
        error: Option<String>,
        failure_kind: Option<FailureKind>,
    ) -> Result<(), InvalidTransition> {
        if !can_transition(self.state, to) {
            return Err(InvalidTransition {
                from: self.state,
                to,
            });
        }
        self.state = to;
        self.error = if to == JobState::Failed { error } else { None };
        self.failure_kind = if to == JobState::Failed {
            failure_kind
        } else {
            None
        };
        Ok(())
    }
}

/// After a restart, a job still `Running` was interrupted: mark it `Failed` with the reason
/// `"interrupted"`. Jobs in any other state are left unchanged.
pub fn reconcile_after_restart(jobs: &mut [Job]) {
    for job in jobs.iter_mut().filter(|job| job.state == JobState::Running) {
        // can_transition(Running, Failed) holds, so this is the same change `transition` would make.
        job.state = JobState::Failed;
        job.error = Some("interrupted".to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::JobState::*;
    use super::*;
    use proptest::prelude::*;

    const ALL_STATES: [JobState; 5] = [Queued, Running, Succeeded, Failed, Cancelled];

    const ALLOWED: [(JobState, JobState); 6] = [
        (Queued, Running),
        (Queued, Cancelled),
        (Running, Succeeded),
        (Running, Failed),
        (Running, Cancelled),
        (Failed, Queued),
    ];

    /// A job brought to `state` through legal transitions only.
    fn job_in(state: JobState) -> Job {
        let steps: &[JobState] = match state {
            Queued => &[],
            Running => &[Running],
            Succeeded => &[Running, Succeeded],
            Failed => &[Running, Failed],
            Cancelled => &[Cancelled],
        };
        let mut job = Job::new(JobId(1), JobKind::Cut);
        for step in steps {
            job.transition(*step, None).unwrap();
        }
        assert_eq!(job.state(), state);
        job
    }

    #[test]
    fn new_job_is_queued_without_error() {
        let job = Job::new(JobId(7), JobKind::Merge);
        assert_eq!(job.id(), JobId(7));
        assert_eq!(job.kind(), JobKind::Merge);
        assert_eq!(job.state(), Queued);
        assert_eq!(job.error(), None);
    }

    #[test]
    fn succeeded_is_terminal() {
        for to in ALL_STATES {
            assert!(!can_transition(Succeeded, to), "Succeeded -> {to:?}");
        }
        let mut job = job_in(Succeeded);
        let before = job.clone();
        assert_eq!(
            job.transition(Queued, None),
            Err(InvalidTransition {
                from: Succeeded,
                to: Queued
            })
        );
        assert_eq!(job, before);
    }

    #[test]
    fn cancelled_is_terminal() {
        for to in ALL_STATES {
            assert!(!can_transition(Cancelled, to), "Cancelled -> {to:?}");
        }
        let mut job = job_in(Cancelled);
        let before = job.clone();
        assert_eq!(
            job.transition(Running, None),
            Err(InvalidTransition {
                from: Cancelled,
                to: Running
            })
        );
        assert_eq!(job, before);
    }

    #[test]
    fn failed_transition_stores_the_error_text() {
        let mut job = job_in(Running);
        job.transition(Failed, Some("disk full".to_string()))
            .unwrap();
        assert_eq!(job.state(), Failed);
        assert_eq!(job.error(), Some("disk full"));
    }

    #[test]
    fn retry_clears_the_error() {
        let mut job = job_in(Running);
        job.transition(Failed, Some("disk full".to_string()))
            .unwrap();
        job.transition(Queued, None).unwrap();
        assert_eq!(job.state(), Queued);
        assert_eq!(job.error(), None);
    }

    #[test]
    fn other_transitions_keep_error_none() {
        let mut job = Job::new(JobId(1), JobKind::Download);
        job.transition(Running, Some("ignored".to_string()))
            .unwrap();
        assert_eq!(job.error(), None);
        job.transition(Succeeded, Some("ignored".to_string()))
            .unwrap();
        assert_eq!(job.error(), None);
    }

    #[test]
    fn invalid_transition_leaves_job_unchanged() {
        let mut job = Job::new(JobId(1), JobKind::Cut);
        let before = job.clone();
        assert_eq!(
            job.transition(Succeeded, None),
            Err(InvalidTransition {
                from: Queued,
                to: Succeeded
            })
        );
        assert_eq!(job, before);
    }

    #[test]
    fn reconcile_marks_running_jobs_failed_and_leaves_others() {
        let mut jobs = vec![
            job_in(Running),
            job_in(Queued),
            job_in(Succeeded),
            job_in(Cancelled),
            job_in(Failed),
        ];
        let before = jobs.clone();
        reconcile_after_restart(&mut jobs);
        assert_eq!(jobs[0].state(), Failed);
        assert_eq!(jobs[0].error(), Some("interrupted"));
        assert_eq!(jobs[1..], before[1..]);
    }

    proptest! {
        #[test]
        fn only_listed_transitions_are_allowed(
            from in prop::sample::select(ALL_STATES.to_vec()),
            to in prop::sample::select(ALL_STATES.to_vec()),
        ) {
            prop_assert_eq!(can_transition(from, to), ALLOWED.contains(&(from, to)));
        }
    }
}
