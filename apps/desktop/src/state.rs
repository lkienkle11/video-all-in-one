//! Workspace data observed by the desktop views.
use crate::commands::batch::BatchInput;
pub use crate::drafts::SourceDraft;
use gpui_kit::{Context, Task};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{runtime::Handle, sync::mpsc::UnboundedReceiver};
use vaio_core::{
    domain::{
        job::{FailureKind, JobId, JobState},
        media::MediaInfo,
        time::TimeUnit,
    },
    draft::times::SourceTimes,
    ports::{
        events::{FailureReport, JobEvent},
        storage::StoredJob,
        JobStore,
    },
    services::job_scheduler::JobScheduler,
};
use vaio_media::{
    export_runner::{ExportJobPayload, ToolPathsCell},
    ffmpeg::FfmpegPaths,
};

/// Where the app looks for FFmpeg and FFprobe after the folder the user chose.
#[derive(Debug, Clone)]
pub struct ToolSearch {
    path_var: Option<OsString>,
}
impl ToolSearch {
    /// Searches the `PATH` of this process.
    pub fn from_env() -> Self {
        Self::with_path(std::env::var_os("PATH"))
    }
    /// Searches an explicit `PATH` value, so tests never depend on the real environment.
    pub fn with_path(path_var: Option<OsString>) -> Self {
        Self { path_var }
    }
    pub fn path_var(&self) -> Option<&std::ffi::OsStr> {
        self.path_var.as_deref()
    }
}

pub struct Source {
    path: PathBuf,
    info: MediaInfo,
}
impl Source {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn info(&self) -> &MediaInfo {
        &self.info
    }
}

pub struct JobRow {
    id: JobId,
    video_name: Option<String>,
    state: Option<JobState>,
    progress: f32,
    error: Option<String>,
    failure_kind: Option<FailureKind>,
    failure: Option<FailureReport>,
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

/// Owns source selection, queue projections and the receiver task's lifetime.
pub struct AppState {
    runtime: Handle,
    tools: ToolPathsCell,
    search: Option<ToolSearch>,
    sources: Vec<Source>,
    selected: Option<PathBuf>,
    jobs: Vec<JobRow>,
    receiver: Option<UnboundedReceiver<JobEvent>>,
    event_task: Option<Task<()>>,
    scheduler: Option<Arc<JobScheduler>>,
    job_store: Option<Arc<dyn JobStore>>,
    drafts: HashMap<PathBuf, SourceDraft>,
}
impl AppState {
    pub fn new(
        runtime: Handle,
        tools: Option<FfmpegPaths>,
        receiver: UnboundedReceiver<JobEvent>,
    ) -> Self {
        Self {
            runtime,
            // An empty executable is unusable on purpose: a missing tool must not block the shell.
            tools: ToolPathsCell::new(tools.unwrap_or(FfmpegPaths {
                ffmpeg: PathBuf::new(),
                ffprobe: PathBuf::new(),
            })),
            search: None,
            sources: vec![],
            selected: None,
            jobs: vec![],
            receiver: Some(receiver),
            event_task: None,
            scheduler: None,
            job_store: None,
            drafts: HashMap::new(),
        }
    }
    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }
    /// The paths in force, or `None` while FFprobe is unresolved.
    pub fn tools(&self) -> Option<Arc<FfmpegPaths>> {
        let paths = self.tools.get();
        (!paths.ffprobe.as_os_str().is_empty()).then_some(paths)
    }
    /// Replaces the tool paths for every reader, including a runner built from the same cell.
    pub fn set_tools(&self, paths: FfmpegPaths) {
        self.tools.set(paths);
    }
    /// Shares `cell` with the export runner and turns on the missing-tool checks.
    pub fn with_tool_search(mut self, cell: ToolPathsCell, search: ToolSearch) -> Self {
        self.tools = cell;
        self.search = Some(search);
        self
    }
    /// `None` when the missing-tool checks are off.
    pub fn tool_search(&self) -> Option<&ToolSearch> {
        self.search.as_ref()
    }
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }
    pub fn jobs(&self) -> &[JobRow] {
        &self.jobs
    }
    /// Exports that are queued or currently running.
    pub fn running_job_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|job| matches!(job.state(), Some(JobState::Queued | JobState::Running)))
            .count()
    }
    /// The exports that are running right now (not the queued ones).
    pub fn running_job_ids(&self) -> Vec<JobId> {
        self.jobs
            .iter()
            .filter(|job| job.state() == Some(JobState::Running))
            .map(|job| job.id())
            .collect()
    }
    /// Asks every running export to stop. The app calls this when it quits, because ending the
    /// process does not run the code that would stop FFmpeg.
    pub fn cancel_running_jobs(&self) {
        if let Some(scheduler) = &self.scheduler {
            for id in self.running_job_ids() {
                scheduler.cancel(id);
            }
        }
    }
    pub fn selected(&self) -> Option<&Source> {
        self.sources
            .iter()
            .find(|source| Some(&source.path) == self.selected.as_ref())
    }
    pub fn with_scheduler(mut self, scheduler: Arc<JobScheduler>) -> Self {
        self.scheduler = Some(scheduler);
        self
    }
    pub fn with_job_store(mut self, store: Arc<dyn JobStore>) -> Self {
        self.job_store = Some(store);
        self
    }
    pub fn draft(&self, path: &Path) -> Option<&SourceDraft> {
        self.drafts.get(path)
    }
    /// Changes the draft of `path`, creating a default one first, and notifies observers.
    pub fn edit_draft<R>(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut SourceDraft) -> R,
    ) -> R {
        let result = edit(self.drafts.entry(path.to_owned()).or_default());
        cx.notify();
        result
    }
    /// The segment draft of the selected source, if one exists.
    pub fn selected_times(&self) -> Option<&SourceTimes> {
        self.selected()
            .and_then(|source| self.drafts.get(source.path()))
            .map(|draft| &draft.times)
    }
    pub(crate) fn revalidate_draft_times(&mut self, unit: TimeUnit, cx: &mut Context<Self>) {
        for source in &self.sources {
            if let Some(draft) = self.drafts.get_mut(source.path()) {
                draft.revalidate_times(source.info().duration, unit);
            }
        }
        cx.notify();
    }
    /// Every source in list order with its draft, as the batch command takes them.
    pub fn batch_inputs(&self) -> Vec<BatchInput> {
        self.sources
            .iter()
            .map(|source| BatchInput {
                path: source.path.clone(),
                info: source.info.clone(),
                draft: self.drafts.get(&source.path).cloned(),
            })
            .collect()
    }
    /// Whether Process All has anything to act on: a source with a segment to queue, or with a
    /// field in error to show. Errors only exist on segments.
    pub fn batch_ready(&self) -> bool {
        self.sources.iter().any(|source| {
            self.drafts
                .get(&source.path)
                .is_some_and(|draft| !draft.times.list().segments().is_empty())
        })
    }
    pub fn scheduler(&self) -> Option<&Arc<JobScheduler>> {
        self.scheduler.as_ref()
    }

    pub(crate) fn select(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.sources.iter().any(|source| source.path == path) {
            self.selected = Some(path);
            cx.notify();
        }
    }
    pub(crate) fn add_source(&mut self, path: PathBuf, info: MediaInfo, cx: &mut Context<Self>) {
        if let Some(source) = self.sources.iter_mut().find(|source| source.path == path) {
            source.info = info;
        } else {
            self.sources.push(Source {
                path: path.clone(),
                info,
            });
        }
        self.select(path, cx);
    }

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
            });
            self.jobs.sort_by_key(|row| row.id.0);
        }
        self.jobs
            .iter_mut()
            .find(|row| row.id == id)
            .expect("job row inserted above")
    }

    /// Populates a queue row from a persisted job and its export payload.
    pub fn apply_stored_job(&mut self, stored: &StoredJob) {
        let video_name = ExportJobPayload::from_json(&stored.payload)
            .ok()
            .and_then(|payload| {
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
