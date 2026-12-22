//! Workspace data observed by the desktop views.
#[path = "ui/workspace/job_queue_state.rs"]
mod jobs;
#[path = "ui/workspace/sources/remove.rs"]
mod remove;
pub use crate::drafts::SourceDraft;
use crate::{
    commands::{
        batch::BatchInput,
        export::{error_key, submit_reexport, Reexport, Submitted},
    },
    diagnostics::{LatestFailure, SourceSummary},
    ui::{
        toast::{notify_titled, ToastLevel},
        workspace::ask_export_again,
    },
};
use gpui_kit::{Context, Entity, Task, Window};
pub use jobs::{failure_action, newly_failed_sources, FailureAction, JobRow, PickReexportFolder};
pub(crate) use jobs::{plan_failure_notice, FailureNotice};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{runtime::Handle, sync::mpsc::UnboundedReceiver};
use vaio_core::i18n::{tr, Language, Text};
use vaio_core::{
    domain::{
        export::OutputFormat,
        job::{JobId, JobState},
        media::MediaInfo,
        time::TimeUnit,
    },
    draft::times::SourceTimes,
    ports::{events::JobEvent, JobStore},
    services::job_scheduler::JobScheduler,
};
use vaio_media::{export_runner::ToolPathsCell, ffmpeg::FfmpegPaths};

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
    import_revision: u64,
}
impl Source {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn info(&self) -> &MediaInfo {
        &self.info
    }
    pub fn import_revision(&self) -> u64 {
        self.import_revision
    }
}

/// Owns source selection, queue projections and the receiver task's lifetime.
pub struct AppState {
    runtime: Handle,
    pub(crate) tools: ToolPathsCell,
    search: Option<ToolSearch>,
    sources: Vec<Source>,
    selected: Option<PathBuf>,
    jobs: Vec<JobRow>,
    receiver: Option<UnboundedReceiver<JobEvent>>,
    event_task: Option<Task<()>>,
    scheduler: Option<Arc<JobScheduler>>,
    job_store: Option<Arc<dyn JobStore>>,
    drafts: HashMap<PathBuf, SourceDraft>,
    import_revision: u64,
    latest_failure: Option<LatestFailure>,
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
            import_revision: 0,
            latest_failure: None,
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
    pub fn latest_failure(&self) -> Option<LatestFailure> {
        self.latest_failure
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
    pub(crate) fn support_source(&self) -> Option<SourceSummary> {
        let source = self.selected()?;
        let info = source.info();
        let default = SourceDraft::default();
        let draft = self.draft(source.path()).unwrap_or(&default);
        // FFprobe reports container aliases. Prefer the extension only if it matches an alias.
        let extension = source.path().extension().and_then(|value| value.to_str());
        let container = info
            .container
            .split(',')
            .find(|alias| extension.is_some_and(|value| alias.eq_ignore_ascii_case(value)))
            .unwrap_or_else(|| info.container.split(',').next().unwrap_or_default());
        let video = info.video.as_ref();
        Some(SourceSummary {
            container: container.to_owned(),
            duration_ms: info.duration.0,
            video_codec: video.map(|video| video.codec.clone()),
            width: video.map(|video| video.width),
            height: video.map(|video| video.height),
            frame_rate: video.and_then(|video| video.frame_rate),
            audio_codec: info.audio.first().map(|audio| audio.codec.clone()),
            format: draft.format,
            cut: (draft.format != OutputFormat::Wav).then_some(draft.cut),
            export: draft.mode,
        })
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
        self.videos_with_cuts() > 0
    }
    /// Sources with at least one segment row, valid or in error.
    pub fn videos_with_cuts(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| {
                self.drafts
                    .get(&source.path)
                    .is_some_and(|draft| !draft.times.list().segments().is_empty())
            })
            .count()
    }
    pub(crate) fn job_store(&self) -> Option<&Arc<dyn JobStore>> {
        self.job_store.as_ref()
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
        self.import_revision += 1;
        let revision = self.import_revision;
        if let Some(source) = self.sources.iter_mut().find(|source| source.path == path) {
            source.info = info;
            source.import_revision = revision;
        } else {
            self.sources.push(Source {
                path: path.clone(),
                info,
                import_revision: revision,
            });
        }
        self.select(path, cx);
    }
}

pub(crate) fn spawn_reexport(
    state: &Entity<AppState>,
    id: JobId,
    change: Reexport,
    again: bool,
    language: Language,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let (scheduler, store, runtime) = {
        let state = state.read(cx);
        let (Some(scheduler), Some(store)) =
            (state.scheduler().cloned(), state.job_store().cloned())
        else {
            return;
        };
        (scheduler, store, state.runtime().clone())
    };
    let state = state.clone();
    let requested = change.clone();
    let task = runtime
        .spawn_blocking(move || submit_reexport(&scheduler, store.as_ref(), id, requested, again));
    window
        .spawn(cx, async move |cx| {
            let Ok(result) = task.await else {
                return;
            };
            let _ = cx.update(|window, cx| match result {
                Ok(Submitted::Exported { folder }) => {
                    ask_export_again(
                        folder,
                        language,
                        move |window, cx| {
                            spawn_reexport(&state, id, change.clone(), true, language, window, cx);
                        },
                        window,
                        cx,
                    );
                }
                Ok(Submitted::Queued(_) | Submitted::Busy) => {}
                Err(error) => notify_titled(
                    window,
                    cx,
                    ToastLevel::Error,
                    tr(language, Text::ToastJobFailedTitle),
                    tr(language, error_key(&error)),
                ),
            });
        })
        .detach();
}

#[cfg(test)]
#[tokio::test]
async fn scheduler_failure_reaches_diagnostics() {
    use crate::diagnostics::{diagnostics_text, Diagnostics};
    use vaio_core::{
        domain::job::{DurationEvidence, FailureKind, FailureStage},
        ports::events::FailureReport,
    };

    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut state = AppState::new(tokio::runtime::Handle::current(), None, rx);
    state.apply_event(JobEvent::Failed(
        JobId(1),
        FailureReport {
            kind: FailureKind::KeyframeUnavailable,
            stage: FailureStage::Planning,
            ..FailureReport::unknown("first failure".into())
        },
    ));
    assert_eq!(
        state.latest_failure().unwrap().kind,
        FailureKind::KeyframeUnavailable
    );
    state.apply_event(JobEvent::Failed(
        JobId(2),
        FailureReport {
            kind: FailureKind::DurationMismatch,
            stage: FailureStage::Verification,
            duration: Some(DurationEvidence {
                expected_ms: 2000,
                measured_ms: 3400,
                lower_ms: 1860,
                upper_ms: 2140,
            }),
            ..FailureReport::unknown("ffmpeg -i /Users/x/secret.mp4: raw tool error".into())
        },
    ));
    let text = diagnostics_text(&Diagnostics {
        version: "0.5.1",
        os: "macos",
        os_version: None,
        arch: "aarch64",
        source: None,
        audio: None,
        failure: state.latest_failure(),
    });
    assert_eq!(text, concat!(
        "Video All-in-One 0.5.1\nSystem: macos\nArchitecture: aarch64\nSound: no video loaded\n",
        "stage: verification\nreason: duration_mismatch\nexpected_ms: 2000\nmeasured_ms: 3400\nlower_ms: 1860\nupper_ms: 2140\n",
    ));
}
