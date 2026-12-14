use super::{
    failure::{classify_io_error, failure},
    planning::{copy_extension, same_path},
    ExportJobPayload,
};
use std::io;
use vaio_core::{
    domain::job::{FailureStage, JobId},
    ports::export_runner::RunFailure,
    services::media_planner::job_temp_tag,
};

pub(super) fn remove_job_temps(payload: &ExportJobPayload, id: JobId) -> Result<(), RunFailure> {
    let tag = job_temp_tag(id);
    let copy_ext = copy_extension(&payload.source);
    let entries = match std::fs::read_dir(&payload.out_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(failure(
                FailureStage::Finalization,
                classify_io_error(&error),
                format!(
                    "could not read export output folder {}: {error}",
                    payload.out_dir.display()
                ),
            ));
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| {
            failure(
                FailureStage::Finalization,
                classify_io_error(&error),
                format!(
                    "could not read export output folder {}: {error}",
                    payload.out_dir.display()
                ),
            )
        })?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_job_temp(name, &tag, &copy_ext) || same_path(&path, &payload.source) {
            continue;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(failure(
                    FailureStage::Finalization,
                    classify_io_error(&error),
                    format!(
                        "could not remove export temporary file {}: {error}",
                        path.display()
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn is_job_temp(name: &str, tag: &str, copy_ext: &str) -> bool {
    let Some((stem, suffix)) = name.rsplit_once(tag) else {
        return false;
    };
    if stem.is_empty() {
        return false;
    }
    if suffix == "concat.txt" {
        return true;
    }
    if let Some(ext) = suffix.strip_prefix("partial.") {
        return ext == "mp4" || ext == copy_ext;
    }
    let Some((piece, ext)) = suffix
        .strip_prefix("piece-")
        .and_then(|suffix| suffix.split_once(".partial."))
    else {
        return false;
    };
    (ext == "mp4" || ext == copy_ext)
        && piece
            .parse::<usize>()
            .is_ok_and(|index| index > 0 && piece == format!("{index:02}"))
}
