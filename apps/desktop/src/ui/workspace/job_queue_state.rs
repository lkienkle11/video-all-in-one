use super::AppState;
use crate::commands::repeat::effective_state;
use gpui_kit::Context;
use vaio_core::{
    domain::job::{FailureKind, JobId, JobState},
    ports::{
        events::{FailureReport, JobEvent},
        storage::StoredJob,
    },
};
use vaio_media::export_runner::ExportJobPayload;

pub struct JobRow {
    id: JobId,
    video_name: Option<String>,
    state: Option<JobState>,
    progress: f32,
    error: Option<String>,
    failure_kind: Option<FailureKind>,
    failure: Option<FailureReport>,
    export: Option<ExportJobPayload>,
}
impl JobRow {
    pub fn id(&self) -> JobId {
        self.id
    }
    pub fn video_name(&self) -> Option<&str> {
        self.video_name.as_deref()
    }
    pub fn state(&self) -> Option<JobState> {
        self.state
    }
    pub fn progress(&self) -> f32 {
        self.progress
    }
    pub fn error(&self) -> Option<&str> {
        self.error
            .as_deref()
            .or_else(|| self.failure().map(|report| report.message.as_str()))
    }
    pub fn failure_kind(&self) -> Option<FailureKind> {
        let reported = self.failure().map(|report| report.kind);
        reported
            .filter(|kind| *kind != FailureKind::Unknown)
            .or(self.failure_kind)
            .or(reported)
    }
    pub fn failure(&self) -> Option<&FailureReport> {
        self.failure.as_ref()
    }
}

impl AppState {
    fn ensure_job_row(&mut self, id: JobId) -> &mut JobRow {
        if !self.jobs.iter().any(|row| row.id == id) {
            self.jobs.push(JobRow {
                id,
                video_name: None,
                state: None,
                progress: 0.,
                error: None,
                failure_kind: None,
                failure: None,
                export: None,
            });
            self.jobs.sort_by_key(|row| row.id.0);
        }
        self.jobs
            .iter_mut()
            .find(|row| row.id == id)
            .expect("job row inserted above")
    }

    /// The export jobs on screen, as the repeat check reads them.
    pub(crate) fn export_jobs(&self) -> Vec<(JobId, JobState, ExportJobPayload)> {
        let retrying = self.scheduler().map(|scheduler| scheduler.retrying());
        let retrying = retrying.unwrap_or_default();
        self.jobs
            .iter()
            .filter_map(|row| {
                let state = effective_state(row.id, row.state?, &retrying);
                Some((row.id, state, row.export.clone()?))
            })
            .collect()
    }

    /// Populates a queue row from a persisted job and its export payload.
    pub fn apply_stored_job(&mut self, stored: &StoredJob) {
        let export = ExportJobPayload::from_json(&stored.payload).ok();
        let video_name = export.as_ref().and_then(|payload| {
            payload
                .source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        });
        let job = &stored.job;
        let state = job.state();
        let row = self.ensure_job_row(job.id());
        if video_name.is_some() {
            row.video_name = video_name;
        }
        if export.is_some() {
            row.export = export;
        }
        row.state = Some(state);
        match state {
            JobState::Queued => row.progress = 0.,
            JobState::Succeeded => row.progress = 1.,
            JobState::Running | JobState::Failed | JobState::Cancelled => {}
        }
        if state == JobState::Failed {
            row.error = job.error().map(str::to_owned);
            row.failure_kind = job.failure_kind();
        } else {
            row.error = None;
            row.failure_kind = None;
            row.failure = None;
        }
    }

    /// Applies only the event's facts; a diagnostic alone cannot invent a state transition.
    pub fn apply_event(&mut self, event: JobEvent) {
        let id = match &event {
            JobEvent::StateChanged(id, _) | JobEvent::Progress(id, _) | JobEvent::Failed(id, _) => {
                *id
            }
        };
        let lookup = match &event {
            JobEvent::StateChanged(_, JobState::Failed) | JobEvent::Failed(_, _) => true,
            JobEvent::StateChanged(_, _) => self
                .jobs
                .iter()
                .find(|row| row.id == id)
                .is_none_or(|row| row.video_name.is_none()),
            JobEvent::Progress(_, _) => false,
        };
        let row = self.ensure_job_row(id);
        let report = match event {
            JobEvent::StateChanged(_, state) => {
                row.state = Some(state);
                if state != JobState::Failed {
                    row.error = None;
                    row.failure_kind = None;
                    row.failure = None;
                }
                if state == JobState::Queued {
                    row.progress = 0.;
                }
                if state == JobState::Succeeded {
                    row.progress = 1.;
                }
                None
            }
            JobEvent::Progress(_, value) => {
                if value.is_finite() {
                    row.progress = value.clamp(0., 1.);
                }
                None
            }
            JobEvent::Failed(_, report) => Some(report),
        };
        if lookup {
            if let Some(stored) = self.job_store.as_ref().and_then(|store| store.get(id).ok()) {
                self.apply_stored_job(&stored);
            }
        }
        if let Some(report) = report {
            self.ensure_job_row(id).failure = Some(report);
        }
    }

    pub(crate) fn observe_jobs(&mut self, cx: &mut Context<Self>) {
        let Some(mut receiver) = self.receiver.take() else {
            return;
        };
        self.event_task = Some(cx.spawn(async move |state, cx| {
            while let Some(event) = receiver.recv().await {
                if state
                    .update(cx, |state, cx| {
                        state.apply_event(event);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}
