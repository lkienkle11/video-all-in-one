//! Tells a repeated press apart from a new export.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use vaio_core::{
    domain::{
        export::OutputFormat,
        job::{JobId, JobState},
    },
    ports::{storage::StoreError, JobStore},
    services::job_scheduler::JobScheduler,
};
use vaio_media::export_runner::ExportJobPayload;

/// What a press means, given the jobs that already exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatAction {
    NewJob,
    Busy,
    Retry(JobId),
    AskAgain(JobId),
}

/// The folder as compared between exports: a numbered default folder next to the source,
/// `<stem>-export (n)`, counts as `<stem>-export`.
pub fn folder_key(source: &Path, out_dir: &Path) -> PathBuf {
    let Some(stem) = source.file_stem() else {
        return out_dir.to_path_buf();
    };
    let base = format!("{}-export", stem.to_string_lossy());
    let numbered = out_dir
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(&base))
        .and_then(|rest| rest.strip_prefix(" ("))
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|number| number.parse::<u64>().is_ok());
    if numbered {
        out_dir.with_file_name(base)
    } else {
        out_dir.to_path_buf()
    }
}

fn identical(a: &ExportJobPayload, b: &ExportJobPayload) -> bool {
    let format_a = a.output_format();
    let format_b = b.output_format();
    a.source == b.source
        && a.segments == b.segments
        && format_a == format_b
        && (format_a == OutputFormat::Wav || a.cut == b.cut)
        && a.export == b.export
        && a.force_reencode == b.force_reencode
        && folder_key(&a.source, &a.out_dir) == folder_key(&b.source, &b.out_dir)
        && a.stem == b.stem
}

/// Judges `new` against the latest identical job.
pub fn repeat_action(
    new: &ExportJobPayload,
    jobs: &[(JobId, JobState, ExportJobPayload)],
) -> RepeatAction {
    let latest = jobs
        .iter()
        .filter(|(_, _, payload)| identical(new, payload))
        .max_by_key(|(id, _, _)| id.0);
    match latest {
        Some((_, JobState::Queued | JobState::Running, _)) => RepeatAction::Busy,
        Some((id, JobState::Failed, _)) => RepeatAction::Retry(*id),
        Some((id, JobState::Succeeded, _)) => RepeatAction::AskAgain(*id),
        Some((_, JobState::Cancelled, _)) | None => RepeatAction::NewJob,
    }
}

/// A job whose retry is pending still reads Failed, but it is as good as queued.
pub(crate) fn effective_state(id: JobId, state: JobState, retrying: &HashSet<JobId>) -> JobState {
    if state == JobState::Failed && retrying.contains(&id) {
        JobState::Queued
    } else {
        state
    }
}

/// The stored export jobs; rows that are not exports are left out.
pub(crate) fn stored_exports(
    scheduler: &JobScheduler,
    store: Option<&dyn JobStore>,
) -> Result<Vec<(JobId, JobState, ExportJobPayload)>, StoreError> {
    let Some(store) = store else {
        return Ok(Vec::new());
    };
    // Read before the store: a retry that finishes in between is then seen by the list.
    let retrying = scheduler.retrying();
    Ok(store
        .list()?
        .into_iter()
        .filter_map(|stored| {
            let payload = ExportJobPayload::from_json(&stored.payload).ok()?;
            let id = stored.job.id();
            let state = effective_state(id, stored.job.state(), &retrying);
            Some((id, state, payload))
        })
        .collect())
}

/// Held from the check until the job is queued, so two workers never both see "no such job".
pub(crate) fn submission_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    // The guard protects no data, so a poisoned lock is still usable.
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}
