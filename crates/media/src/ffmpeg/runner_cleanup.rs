use super::{
    failure::{classify_io_error, failure},
    planning::{copy_extension, same_path},
    ExportJobPayload,
};
use std::io;
use vaio_core::{
    domain::{
        export::OutputFormat,
        job::{FailureStage, JobId},
    },
    ports::export_runner::RunFailure,
    services::media_planner::job_temp_tag,
};

pub(super) fn remove_job_temps(payload: &ExportJobPayload, id: JobId) -> Result<(), RunFailure> {
    let tag = job_temp_tag(id);
    let copy_ext = copy_extension(&payload.source);
    let wav = payload.output_format() == OutputFormat::Wav;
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
        if !is_job_temp(name, &tag, &copy_ext, wav) || same_path(&path, &payload.source) {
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

fn is_job_temp(name: &str, tag: &str, copy_ext: &str, wav: bool) -> bool {
    let Some((stem, suffix)) = name.rsplit_once(tag) else {
        return false;
    };
    if stem.is_empty() {
        return false;
    }
    if suffix == "concat.txt" {
        return true;
    }
    // Subtitle work files are named after the output they belong to.
    let suffix = suffix
        .split_once(".subs")
        .map_or(suffix, |(video, _)| video);
    let matches_extension = |ext: &str| match ext {
        "wav" => wav,
        "mp4" => true,
        _ => ext == copy_ext,
    };
    if let Some(ext) = suffix.strip_prefix("partial.") {
        return matches_extension(ext);
    }
    let Some((piece, ext)) = suffix
        .strip_prefix("piece-")
        .and_then(|suffix| suffix.split_once(".partial."))
    else {
        return false;
    };
    matches_extension(ext)
        && piece
            .parse::<usize>()
            .is_ok_and(|index| index > 0 && piece == format!("{index:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    use vaio_core::domain::export::{CutMode, ExportMode};

    #[test]
    fn cleanup_only_removes_wav_temps_for_wav_jobs() {
        struct TestDir(PathBuf);
        impl Drop for TestDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let path = std::env::temp_dir().join(format!("vaio-wav-cleanup-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = TestDir(path);
        let id = JobId(17);
        for (format, source_name, should_remove) in [
            (None, "source.wav", false),
            (Some(OutputFormat::Mp4), "source.mp4", false),
            (Some(OutputFormat::Wav), "source.mp4", true),
        ] {
            let payload = ExportJobPayload {
                source: dir.0.join(source_name),
                segments: vec![(0, 2_000)],
                cut: CutMode::Fast,
                export: ExportMode::Merged,
                format,
                out_dir: dir.0.clone(),
                stem: "clip".into(),
                force_reencode: false,
            };
            let temp_paths = [
                dir.0.join("clip.vaio-job17.partial.wav"),
                dir.0.join("clip.vaio-job17.piece-01.partial.wav"),
            ];
            for path in &temp_paths {
                fs::write(path, b"wav data").unwrap();
            }
            remove_job_temps(&payload, id).unwrap();
            for path in temp_paths {
                if should_remove {
                    assert!(!path.exists(), "WAV temp survived: {path:?}");
                } else {
                    assert_eq!(
                        fs::read(&path).ok().as_deref(),
                        Some(b"wav data".as_slice()),
                        "{format:?} removed {path:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn subtitle_work_files_are_job_temps() {
        let tag = job_temp_tag(JobId(17));
        for suffix in ["partial.mkv.subs-0.sup", "partial.mkv.subs.mkv"] {
            let name = format!("clip{tag}{suffix}");
            assert!(is_job_temp(&name, &tag, "mkv", false), "{name}");
        }
        assert!(!is_job_temp(
            &format!("clip{tag}notes.subs"),
            &tag,
            "mkv",
            false
        ));
    }
}
