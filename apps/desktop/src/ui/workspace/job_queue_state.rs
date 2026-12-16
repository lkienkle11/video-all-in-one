use super::AppState;
use crate::commands::repeat::effective_state;
use crate::diagnostics::LatestFailure;
use gpui_kit::Context;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
};
use vaio_core::{
    domain::{
        export::{CutMode, OutputFormat},
        job::{FailureKind, JobId, JobState},
    },
    i18n::{failure_text, tr, tr_fmt, Language, Text},
    ports::{
        events::{FailureReport, JobEvent},
        storage::StoredJob,
    },
};
use vaio_media::export_runner::ExportJobPayload;

/// Replaces the folder picker in tests; returning `None` simulates cancelling the dialog.
#[derive(Clone)]
pub struct PickReexportFolder(pub Rc<dyn Fn() -> Option<PathBuf>>);
impl gpui_kit::Global for PickReexportFolder {}

pub struct JobRow {
    id: JobId,
    video_name: Option<String>,
    state: Option<JobState>,
    progress: f32,
    error: Option<String>,
    failure_kind: Option<FailureKind>,
    failure: Option<FailureReport>,
    failure_seq: u64,
    awaiting_failure_report: bool,
    seen_retry_failures: u64,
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
    pub fn source(&self) -> Option<&Path> {
        self.export.as_ref().map(|payload| payload.source.as_path())
    }
    pub fn cut(&self) -> Option<CutMode> {
        self.export.as_ref().map(|payload| payload.cut)
    }
    pub fn format(&self) -> Option<OutputFormat> {
        self.export.as_ref().map(ExportJobPayload::output_format)
    }
}

/// Distinct source paths among `now` whose job ids are not in `previous`.
pub fn newly_failed_sources(previous: &HashSet<JobId>, now: &[(JobId, PathBuf)]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, source) in now {
        if !previous.contains(id) && seen.insert(source.clone()) {
            out.push(source.clone());
        }
    }
    out
}

/// The suggested recovery button on a single-video failure toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureAction {
    RetryPrecise,
    ChooseFolder,
    Retry,
}

/// Picks the failure toast's secondary action button from the failure kind, cut mode and output format.
pub fn failure_action(kind: FailureKind, cut: CutMode, format: OutputFormat) -> FailureAction {
    if matches!(
        kind,
        FailureKind::DiskFull | FailureKind::NoPermission | FailureKind::FolderMissing
    ) {
        return FailureAction::ChooseFolder;
    }
    if format == OutputFormat::Wav {
        return FailureAction::Retry;
    }
    match kind {
        FailureKind::DurationMismatch
        | FailureKind::KeyframeUnavailable
        | FailureKind::ContainerMismatch
        | FailureKind::StreamMismatch
            if cut == CutMode::Fast =>
        {
            FailureAction::RetryPrecise
        }
        _ => FailureAction::Retry,
    }
}

pub(crate) enum FailureNotice {
    None,
    Single {
        id: JobId,
        title: String,
        body: &'static str,
        action: FailureAction,
    },
    Multiple {
        title: String,
        body: &'static str,
    },
}

pub(crate) fn plan_failure_notice(
    state: &AppState,
    failed: &HashSet<JobId>,
    seen_failed: &HashSet<JobId>,
    language: Language,
) -> FailureNotice {
    let now: Vec<(JobId, PathBuf)> = state
        .jobs()
        .iter()
        .filter(|row| failed.contains(&row.id()))
        .map(|row| {
            let key = row
                .source()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(format!("#{}", row.id().0)));
            (row.id(), key)
        })
        .collect();
    let newly_failed = newly_failed_sources(seen_failed, &now);
    if let [only_source] = newly_failed.as_slice() {
        if let Some(id) = now
            .iter()
            .rev()
            .find(|(id, source)| !seen_failed.contains(id) && source == only_source)
            .map(|(id, _)| *id)
        {
            let row = state.jobs().iter().find(|row| row.id() == id);
            let title = row
                .and_then(|row| row.video_name())
                .map(|name| tr_fmt(language, Text::ToastNamedJobFailedTitle, &[name]))
                .unwrap_or_else(|| tr(language, Text::ToastJobFailedTitle).to_owned());
            let body = tr(
                language,
                failure_text(row.and_then(|row| row.failure_kind())),
            );
            let cut = row.and_then(|row| row.cut()).unwrap_or(CutMode::Fast);
            let format = row.and_then(|row| row.format()).unwrap_or(match cut {
                CutMode::Fast => OutputFormat::Source,
                CutMode::Precise => OutputFormat::Mp4,
            });
            let action = failure_action(
                row.and_then(|row| row.failure_kind())
                    .unwrap_or(FailureKind::Unknown),
                cut,
                format,
            );
            return FailureNotice::Single {
                id,
                title,
                body,
                action,
            };
        }
    } else if newly_failed.len() > 1 {
        return FailureNotice::Multiple {
            title: tr_fmt(
                language,
                Text::ToastJobsFailedTitle,
                &[&newly_failed.len().to_string()],
            ),
            body: tr(language, Text::ToastSeeQueue),
        };
    }
    FailureNotice::None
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
                failure_seq: 0,
                awaiting_failure_report: false,
                seen_retry_failures: 0,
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

    /// A retry of `id` failed and its failure event has not been applied yet: the job is not
    /// announced until it is, so the same failure is never announced twice.
    pub fn retry_report_pending(&self, id: JobId) -> bool {
        let seen = self
            .jobs
            .iter()
            .find(|row| row.id == id)
            .map_or(0, |row| row.seen_retry_failures);
        self.scheduler()
            .is_some_and(|scheduler| scheduler.retry_failure_count(id) > seen)
    }

    /// Current failure-epoch sequence numbers for `ids`.
    pub(crate) fn failed_seqs(&self, ids: &HashSet<JobId>) -> HashMap<JobId, u64> {
        self.jobs
            .iter()
            .filter(|row| ids.contains(&row.id))
            .map(|row| (row.id, row.failure_seq))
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
        let was_failed = row.state == Some(JobState::Failed);
        if video_name.is_some() {
            row.video_name = video_name;
        }
        if export.is_some() {
            row.export = export;
        }
        row.state = Some(state);
        if state == JobState::Failed && !was_failed {
            row.failure_seq = row.failure_seq.saturating_add(1);
        }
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
            row.awaiting_failure_report = false;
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
        let retry_count = self
            .scheduler
            .as_ref()
            .map_or(0, |scheduler| scheduler.retry_failure_count(id));
        let row = self.ensure_job_row(id);
        let failed_report = match event {
            JobEvent::StateChanged(_, state) => {
                let was_failed = row.state == Some(JobState::Failed);
                row.state = Some(state);
                if state == JobState::Failed && !was_failed {
                    row.failure_seq = row.failure_seq.saturating_add(1);
                    row.awaiting_failure_report = true;
                    row.seen_retry_failures = retry_count;
                }
                if state != JobState::Failed {
                    row.error = None;
                    row.failure_kind = None;
                    row.failure = None;
                    row.awaiting_failure_report = false;
                    row.seen_retry_failures = retry_count;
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
            JobEvent::Failed(_, report) => {
                let was_failed = row.state == Some(JobState::Failed);
                let report_for_existing_failed = was_failed
                    && (!row.awaiting_failure_report || retry_count > row.seen_retry_failures);
                row.awaiting_failure_report = false;
                row.seen_retry_failures = retry_count;
                Some((report, report_for_existing_failed))
            }
        };
        if lookup {
            if let Some(stored) = self.job_store.as_ref().and_then(|store| store.get(id).ok()) {
                self.apply_stored_job(&stored);
            }
        }
        if let Some((report, report_for_existing_failed)) = failed_report {
            if !report.rejected_command {
                self.latest_failure = Some(LatestFailure {
                    kind: report.kind,
                    stage: report.stage,
                    duration: report.duration,
                });
                let row = self.ensure_job_row(id);
                if report_for_existing_failed {
                    row.failure_seq = row.failure_seq.saturating_add(1);
                    row.error = None;
                    row.failure_kind = None;
                }
                row.failure = Some(report);
            }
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
                        while let Ok(next) = receiver.try_recv() {
                            state.apply_event(next);
                        }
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
