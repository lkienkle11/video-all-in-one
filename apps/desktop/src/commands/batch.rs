//! Process All: one export job per configured source, queued all together or not at all.
use crate::{
    commands::export::{
        check_source_file, default_output_dir, default_stem, error_key, plan_export_job,
        ExportCommandError, ExportOptions,
    },
    commands::repeat::{repeat_action, stored_exports, submission_lock, RepeatAction},
    state::SourceDraft,
};
use std::path::PathBuf;
use vaio_core::{
    domain::{export::PlanError, job::JobId, media::MediaInfo},
    draft::list::{Edge, SegmentId},
    i18n::{tr, tr_fmt, Language, Text},
    ports::JobStore,
    services::job_scheduler::JobScheduler,
};

/// One source of the workspace with the draft the user made for it, if any.
#[derive(Debug, Clone)]
pub struct BatchInput {
    pub path: PathBuf,
    pub info: MediaInfo,
    pub draft: Option<SourceDraft>,
}

/// What Process All did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOutcome {
    /// The queued jobs, in source order.
    pub jobs: Vec<JobId>,
    /// How many sources had no segment and were left out.
    pub skipped: usize,
    /// Sources left out because their file is gone or cannot be read, in source order.
    pub unavailable: Vec<PathBuf>,
    /// Sources whose identical export is still queued or running.
    pub busy: usize,
    /// Sources whose identical export already succeeded.
    pub done: usize,
}

/// Why nothing was queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchError {
    /// The source whose export could not be planned; `None` when the queue refused the batch.
    pub source: Option<PathBuf>,
    pub error: ExportCommandError,
}

/// A time field that stops Process All.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidField {
    pub source: PathBuf,
    pub segment: SegmentId,
    pub edge: Edge,
}

/// The first time field in error, in source order. Process All must not start while there is one.
pub fn first_invalid(inputs: &[BatchInput]) -> Option<InvalidField> {
    inputs.iter().find_map(|input| {
        let times = &input.draft.as_ref()?.times;
        let (segment, edge, _) = times.first_error(input.info.duration)?;
        Some(InvalidField {
            source: input.path.clone(),
            segment,
            edge,
        })
    })
}

/// Plans every configured source first, then persists all jobs together.
/// Call [`first_invalid`] first: here a source with a field in error has nothing to export
/// and is only counted as skipped.
/// This does file-system and database work: call it from a blocking worker.
pub fn process_all(
    scheduler: &JobScheduler,
    store: Option<&dyn JobStore>,
    inputs: &[BatchInput],
) -> Result<BatchOutcome, BatchError> {
    let refused = |error: String| BatchError {
        source: None,
        error: ExportCommandError::Submit(error),
    };
    let _guard = submission_lock();
    let existing = stored_exports(scheduler, store).map_err(|error| refused(error.to_string()))?;
    let (mut retries, mut busy, mut done) = (Vec::new(), 0, 0);
    let mut planned = Vec::new();
    let mut skipped = 0;
    let mut unavailable = Vec::new();
    // Folders chosen by this batch, so two sources never share a default folder.
    let mut taken: Vec<PathBuf> = Vec::new();
    for input in inputs {
        let named = |error| BatchError {
            source: Some(input.path.clone()),
            error,
        };
        let segments = input
            .draft
            .as_ref()
            .and_then(|draft| draft.times.export_segments(input.info.duration));
        let (Some(draft), Some(rows)) = (&input.draft, segments) else {
            skipped += 1;
            continue;
        };
        if check_source_file(&input.path).is_err() {
            unavailable.push(input.path.clone());
            continue;
        }
        let out_dir = if draft.folder.trim().is_empty() {
            default_output_dir(&input.path, &|candidate| {
                candidate.exists() || taken.iter().any(|dir| dir == candidate)
            })
            .ok_or_else(|| {
                named(ExportCommandError::Plan(PlanError::NotAbsolute(
                    input.path.clone(),
                )))
            })?
        } else {
            PathBuf::from(draft.folder.trim())
        };
        taken.push(out_dir.clone());
        let stem = match draft.stem.trim() {
            "" => default_stem(&input.path),
            text => text.to_owned(),
        };
        let options = ExportOptions::new(draft.cut, draft.mode, draft.format, out_dir, stem);
        let export = plan_export_job(&input.path, &input.info, &rows, &options).map_err(named)?;
        match repeat_action(export.payload(), &existing) {
            RepeatAction::NewJob => planned.push((input.path.clone(), export)),
            RepeatAction::Busy => busy += 1,
            RepeatAction::Retry(id) => retries.push(id),
            RepeatAction::AskAgain(_) => done += 1,
        }
    }
    for (path, export) in &planned {
        export.create_out_dir().map_err(|error| BatchError {
            source: Some(path.clone()),
            error,
        })?;
    }
    let mut jobs = scheduler
        .submit_many(planned.into_iter().map(|(_, e)| e.into_job()).collect())
        .map_err(|error| refused(error.to_string()))?;
    for &id in &retries {
        scheduler.retry(id);
    }
    jobs.extend(retries);
    Ok(BatchOutcome {
        jobs,
        skipped,
        unavailable,
        busy,
        done,
    })
}

/// The localized sentence the UI shows after Process All finished.
pub fn outcome_message(language: Language, outcome: &BatchOutcome) -> String {
    let mut parts = Vec::new();
    if !outcome.jobs.is_empty() {
        let queued = outcome.jobs.len().to_string();
        parts.push(tr_fmt(language, Text::ProcessAllQueued, &[&queued]));
    }
    if outcome.skipped > 0 {
        let skipped = outcome.skipped.to_string();
        parts.push(tr_fmt(language, Text::ProcessAllSkipped, &[&skipped]));
    }
    if !outcome.unavailable.is_empty() {
        let names: Vec<String> = outcome
            .unavailable
            .iter()
            .map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned())
            })
            .collect();
        parts.push(tr_fmt(
            language,
            Text::ProcessAllUnavailable,
            &[&names.join(", ")],
        ));
    }
    if outcome.busy > 0 {
        let busy = outcome.busy.to_string();
        parts.push(tr_fmt(language, Text::ProcessAllBusy, &[&busy]));
    }
    if outcome.done > 0 {
        let done = outcome.done.to_string();
        parts.push(tr_fmt(language, Text::ProcessAllDone, &[&done]));
    }
    parts.join(" ")
}

/// The localized sentence that names the source whose export blocked the batch.
pub fn failure_message(language: Language, error: &BatchError) -> String {
    let reason = tr(language, error_key(&error.error));
    match &error.source {
        Some(path) => {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            tr_fmt(language, Text::ProcessAllFailed, &[&name, reason])
        }
        None => reason.to_owned(),
    }
}
