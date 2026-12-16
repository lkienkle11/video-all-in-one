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
