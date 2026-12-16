//! Retrying a failed job.

use super::{report_from_failure, JobScheduler, Queue};
use crate::{
    domain::job::{InvalidTransition, JobId, JobState},
    ports::{
        events::{FailureReport, JobEvent},
        StoreError,
    },
};
use std::{
    collections::HashSet,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::Arc,
};

/// Keeps a job listed as retrying until dropped, also when the retry panics.
struct Pending(Arc<Queue>, JobId);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.retrying().remove(&self.1);
    }
}

impl JobScheduler {
    /// Cleans only runner-owned temporary files, then requeues the same failed logical work.
    /// Cleanup errors leave the original Failed state and payload untouched.
    /// A repeated call is ignored while the first is still pending; see [`Self::retrying`].
    pub fn retry(&self, id: JobId) {
        if !self.inner.retrying().insert(id) {
            return;
        }
        // Dropped on every early return after the failure is counted and before it is reported,
        // so a listener sees a settled job and knows its report is on the way.
        let pending = Pending(self.inner.clone(), id);
        self.inner.command(id, move |queue| {
            let mut pending = Some(pending);
            let result = (|| -> Result<(), FailureReport> {
                let unknown = |error: StoreError| FailureReport::unknown(error.to_string());
                let rejected =
                    |error: StoreError| FailureReport::rejected_command(error.to_string());
                let mut active = queue.lock().map_err(unknown)?;
                let mut job = queue.store.get(id).map_err(unknown)?.job;
                if job.state() != JobState::Failed {
                    return Err(rejected(StoreError::InvalidTransition(InvalidTransition {
                        from: job.state(),
                        to: JobState::Queued,
                    })));
                }
                // A panic here would poison the state lock and no job could be retried again.
                catch_unwind(AssertUnwindSafe(|| queue.runner.cleanup_temp(&job)))
                    .map_err(|_| FailureReport::unknown("temporary file cleanup panicked".into()))?
                    .map_err(report_from_failure)?;
                queue
                    .store
                    .transition(id, JobState::Queued, None)
                    .map_err(unknown)?;
                job.transition(JobState::Queued, None)
                    .map_err(|error| rejected(StoreError::InvalidTransition(error)))?;
                // Stored as Queued: unlist before the job can run or report anything.
                drop(pending.take());
                queue
                    .events
                    .send(JobEvent::StateChanged(id, JobState::Queued));
                queue.schedule(job, &mut active);
                Ok(())
            })();
            if result.is_err() {
                let mut counts = queue.retry_failures();
                let entry = counts.entry(id).or_insert(0);
                *entry = entry.saturating_add(1);
            }
            drop(pending);
            result
        });
    }

    /// Jobs whose retry is pending: they may still read Failed but must not be retried or
    /// submitted again. Does not wait for storage.
    pub fn retrying(&self) -> HashSet<JobId> {
        self.inner.retrying().clone()
    }

    /// How many times `retry` for `id` failed before moving the job back to `Queued`.
    pub fn retry_failure_count(&self, id: JobId) -> u64 {
        self.inner.retry_failures().get(&id).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        domain::job::{JobId, JobKind, JobState},
        ports::JobStore,
        services::job_scheduler_fixtures::*,
    };
    use std::{sync::atomic::Ordering, time::Duration};

    async fn failed_job(h: &mut Harness) -> JobId {
        let id = h.scheduler.submit(work(JobKind::Cut)).unwrap();
        h.started().await.finish.send(Outcome::Error).ok().unwrap();
        h.state(id, JobState::Failed).await;
        h.failed(id).await;
        id
    }

    async fn retries_to_success(h: &mut Harness, id: JobId) {
        h.scheduler.retry(id);
        let run = h.started().await;
        assert_eq!(run.job.id(), id);
        run.finish.send(Outcome::Success).ok().unwrap();
        h.state(id, JobState::Succeeded).await;
    }

    // The guard is held across awaits on purpose: it stalls the retry where it unlists the job.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn retried_job_is_unlisted_before_it_can_run() {
        let mut h = Harness::new();
        let id = failed_job(&mut h).await;
        h.scheduler.retry(id);
        // Taken before the first await, so the retry's task has not been polled yet.
        let retrying = h.scheduler.inner.retrying();
        let early = tokio::time::timeout(Duration::from_millis(300), h.starts.recv()).await;
        assert!(early.is_err(), "the job ran while still marked retrying");
        drop(retrying);
        let run = h.started().await;
        assert!(h.scheduler.retrying().is_empty());
        run.finish.send(Outcome::Success).ok().unwrap();
        h.state(id, JobState::Succeeded).await;
    }

    // A listener must never see the job settled while its failure is still uncounted.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn failed_retry_is_counted_before_it_is_unlisted() {
        let mut h = Harness::new();
        let id = failed_job(&mut h).await;
        *h.runner.cleanup_error.lock().unwrap() = true;
        let counts = h.scheduler.inner.retry_failures();
        h.scheduler.retry(id);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            h.scheduler.retrying().contains(&id),
            "unlisted before the failure was counted"
        );
        drop(counts);
        h.failed(id).await;
        assert!(h.scheduler.retrying().is_empty());
        assert_eq!(h.scheduler.retry_failure_count(id), 1);
    }

    #[tokio::test]
    async fn panicking_retry_leaves_the_job_retryable() {
        let mut h = Harness::new();
        let id = failed_job(&mut h).await;
        h.runner.cleanup_panic.store(true, Ordering::SeqCst);
        h.scheduler.retry(id);
        assert!(h.failed(id).await.contains("panicked"));
        assert!(h.scheduler.retrying().is_empty());
        assert_eq!(h.store.get(id).unwrap().job.state(), JobState::Failed);
        h.runner.cleanup_panic.store(false, Ordering::SeqCst);
        retries_to_success(&mut h, id).await;
    }

    #[tokio::test]
    async fn rejected_or_failed_retry_leaves_the_job_retryable() {
        let mut h = Harness::new();
        let id = h.scheduler.submit(work(JobKind::Cut)).unwrap();
        let run = h.started().await;
        h.scheduler.retry(id);
        assert!(h.failed(id).await.contains("Running"));
        assert!(h.scheduler.retrying().is_empty());
        run.finish.send(Outcome::Error).ok().unwrap();
        h.state(id, JobState::Failed).await;
        h.failed(id).await;
        *h.runner.cleanup_error.lock().unwrap() = true;
        h.scheduler.retry(id);
        assert!(h.failed(id).await.contains("temp file is locked"));
        assert!(h.scheduler.retrying().is_empty());
        *h.runner.cleanup_error.lock().unwrap() = false;
        retries_to_success(&mut h, id).await;
    }

    #[tokio::test]
    async fn cleanup_failure_preserves_failure_kind_and_stage() {
        use crate::{
            domain::job::{FailureKind, FailureStage},
            ports::events::JobEvent,
            ports::export_runner::RunFailure,
        };

        let mut h = Harness::new();
        let id = failed_job(&mut h).await;
        *h.runner.cleanup_failure.lock().unwrap() = Some(RunFailure {
            kind: FailureKind::NoPermission,
            stage: FailureStage::Finalization,
            message: "could not read export output folder".into(),
            duration: None,
        });
        h.scheduler.retry(id);
        loop {
            if let JobEvent::Failed(event_id, report) = bounded(h.events.recv()).await.unwrap() {
                if event_id == id {
                    assert_eq!(report.kind, FailureKind::NoPermission);
                    assert_eq!(report.stage, FailureStage::Finalization);
                    assert_eq!(report.message, "could not read export output folder");
                    assert!(!report.rejected_command);
                    break;
                }
            }
        }
        assert!(h.scheduler.retrying().is_empty());
        assert_eq!(h.store.get(id).unwrap().job.state(), JobState::Failed);
    }

    #[tokio::test]
    async fn rejected_commands_mark_failure_report_as_rejected() {
        use crate::ports::events::JobEvent;

        let mut h = Harness::new();
        let queued_id = h.scheduler.submit(work(JobKind::Cut)).unwrap();
        let run = h.started().await;
        h.scheduler.retry(queued_id);
        let report = loop {
            if let JobEvent::Failed(eid, report) = bounded(h.events.recv()).await.unwrap() {
                if eid == queued_id {
                    break report;
                }
            }
        };
        assert!(report.rejected_command);

        run.finish.send(Outcome::Error).ok().unwrap();
        h.state(queued_id, JobState::Failed).await;
        h.failed(queued_id).await;
        h.scheduler.cancel(queued_id);
        let report = loop {
            if let JobEvent::Failed(eid, report) = bounded(h.events.recv()).await.unwrap() {
                if eid == queued_id {
                    break report;
                }
            }
        };
        assert!(report.rejected_command);
    }
}
