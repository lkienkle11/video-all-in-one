//! Re-exports a stored failed job with one requested change.
use std::path::PathBuf;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, OutputFormat},
        job::{JobId, JobKind},
    },
    ports::JobStore,
    services::job_scheduler::{JobScheduler, NewJob},
};
use vaio_media::export_runner::ExportJobPayload;

use super::export::{ensure_output_dir, submit_checked, ExportCommandError, Submitted};

/// A change to apply to a failed export before submitting it as a new job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reexport {
    Precise,
    Folder(PathBuf),
}

pub fn reexport_payload(old: &ExportJobPayload, change: Reexport) -> ExportJobPayload {
    let mut payload = old.clone();
    match change {
        Reexport::Precise => {
            payload.cut = CutMode::Precise;
            payload.format = Some(OutputFormat::Mp4);
        }
        Reexport::Folder(folder) => payload.out_dir = folder,
    }
    payload
}

/// Reads `id` from `store`, applies `change`, and checks existing exports before queueing a job.
/// Call from a blocking worker, never from a UI handler.
pub fn submit_reexport(
    scheduler: &JobScheduler,
    store: &dyn JobStore,
    id: JobId,
    change: Reexport,
    again: bool,
) -> Result<Submitted, ExportCommandError> {
    let stored = store
        .get(id)
        .map_err(|error| ExportCommandError::Submit(error.to_string()))?;
    let old = ExportJobPayload::from_json(&stored.payload)
        .map_err(|error| ExportCommandError::Payload(error.to_string()))?;
    let exact_folder = matches!(change, Reexport::Folder(_));
    let payload = reexport_payload(&old, change);
    let json = payload
        .to_json()
        .map_err(|error| ExportCommandError::Payload(error.to_string()))?;
    let kind = match payload.export {
        ExportMode::Merged => JobKind::Merge,
        ExportMode::Separate => JobKind::Cut,
    };
    submit_checked(
        scheduler,
        Some(store),
        &payload,
        again,
        exact_folder,
        || {
            ensure_output_dir(&payload.out_dir)?;
            Ok(NewJob {
                kind,
                payload: json,
            })
        },
    )
}
