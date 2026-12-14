//! Validates an export request and hands it to the durable job scheduler.
use std::{
    fmt,
    fs::File,
    path::{Path, PathBuf},
};
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, H264Encoder, PlanError},
        job::{JobId, JobKind},
        media::MediaInfo,
        segment::{normalize, Segment, SegmentError},
        source_check::{check_extension, source_error_text, SourceError},
    },
    i18n::Text,
    ports::JobStore,
    services::{
        job_scheduler::{JobScheduler, NewJob},
        media_planner::{plan_export, ExportRequest},
    },
};
use vaio_media::{
    export_runner::ExportJobPayload,
    folder_check::{check_output_folder, FolderCheck},
};

pub use crate::commands::repeat::{folder_key, repeat_action, RepeatAction};
use crate::commands::repeat::{stored_exports, submission_lock};

/// How and where the user wants the export written.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    cut: CutMode,
    mode: ExportMode,
    out_dir: PathBuf,
    stem: String,
}
impl ExportOptions {
    /// The folder the export is written to.
    pub fn out_dir(&self) -> &Path {
        &self.out_dir
    }
    pub fn new(cut: CutMode, mode: ExportMode, out_dir: PathBuf, stem: String) -> Self {
        Self {
            cut,
            mode,
            out_dir,
            stem,
        }
    }
}

/// Why an export could not be queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportCommandError {
    /// No video is selected.
    NoSource,
    /// The selected source is missing, unreadable, a folder, or not a video.
    SourceInvalid(SourceError),
    /// The application has no job scheduler.
    SchedulerUnavailable,
    /// The segments are empty, reversed or outside the source.
    Segments(SegmentError),
    /// The planner rejected the name, folder or segments.
    Plan(PlanError),
    /// The output folder path names an existing file.
    OutputNotDirectory(PathBuf),
    /// The output folder could not be created.
    OutputCreate(String),
    /// The output folder exists, or can be made, but this user cannot write in it.
    OutputNotWritable(PathBuf),
    /// The job inputs could not be encoded.
    Payload(String),
    /// The scheduler or its store refused the job.
    Submit(String),
}
impl fmt::Display for ExportCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSource => f.write_str("no video is selected"),
            Self::SourceInvalid(error) => write!(f, "source is invalid: {error:?}"),
            Self::SchedulerUnavailable => f.write_str("the job scheduler is unavailable"),
            Self::Segments(error) => write!(f, "{error}"),
            Self::Plan(error) => write!(f, "{error}"),
            Self::OutputNotDirectory(path) => {
                write!(f, "output folder is a file: {}", path.display())
            }
            Self::OutputCreate(error) => write!(f, "could not create the output folder: {error}"),
            Self::OutputNotWritable(path) => {
                write!(f, "output folder is not writable: {}", path.display())
            }
            Self::Payload(error) => write!(f, "could not encode the export job: {error}"),
            Self::Submit(error) => write!(f, "could not queue the export job: {error}"),
        }
    }
}
impl std::error::Error for ExportCommandError {}

/// An export that passed validation and planning but has not been written or queued yet.
pub struct PlannedExport {
    job: NewJob,
    payload: ExportJobPayload,
}
impl PlannedExport {
    pub fn into_job(self) -> NewJob {
        self.job
    }
    /// Creates the output folder if it is missing and proves it can be written; call it only
    /// once the whole request is known to be valid.
    pub fn create_out_dir(&self) -> Result<(), ExportCommandError> {
        let out_dir = &self.payload.out_dir;
        match check_output_folder(out_dir) {
            FolderCheck::Ready | FolderCheck::Created => Ok(()),
            FolderCheck::NotAbsolute => Err(ExportCommandError::Plan(PlanError::NotAbsolute(
                out_dir.clone(),
            ))),
            FolderCheck::IsAFile => Err(ExportCommandError::OutputNotDirectory(out_dir.clone())),
            FolderCheck::NotWritable => Err(ExportCommandError::OutputNotWritable(out_dir.clone())),
            FolderCheck::CannotCreate(error) => Err(ExportCommandError::OutputCreate(error)),
        }
    }
    /// What this export would store, for comparing it with the existing jobs.
    pub(crate) fn payload(&self) -> &ExportJobPayload {
        &self.payload
    }
}

/// The inputs an export of `segments` (already normalized) would store.
pub(crate) fn request_payload(
    source: &Path,
    segments: &[Segment],
    options: &ExportOptions,
) -> ExportJobPayload {
    ExportJobPayload {
        source: source.to_path_buf(),
        segments: segments
            .iter()
            .map(|segment| (segment.start().0, segment.end().0))
            .collect(),
        cut: options.cut,
        export: options.mode,
        out_dir: options.out_dir.clone(),
        stem: options.stem.clone(),
    }
}

/// Validates and plans one export and builds its job. It writes nothing and queues nothing.
pub fn plan_export_job(
    source: &Path,
    info: &MediaInfo,
    rows: &[Segment],
    options: &ExportOptions,
) -> Result<PlannedExport, ExportCommandError> {
    let segments = normalize(rows, info.duration).map_err(ExportCommandError::Segments)?;
    let exists = |path: &Path| path.exists();
    let plan_with = |reencode: &[bool]| {
        plan_export(
            &ExportRequest {
                info,
                source,
                segments: &segments,
                cut: options.cut,
                export: options.mode,
                out_dir: &options.out_dir,
                stem: &options.stem,
                // This request only validates the options; the runner picks the real encoder.
                precise_encoder: H264Encoder::OpenH264,
                reencode,
                job_id: None,
            },
            &exists,
        )
    };
    match plan_with(&[]) {
        Ok(_) => {}
        Err(PlanError::OutputEqualsSource)
            if options.cut == CutMode::Fast && info.video.is_some() =>
        {
            let reencoded = vec![true; segments.len()];
            plan_with(&reencoded).map_err(ExportCommandError::Plan)?;
        }
        Err(error) => return Err(ExportCommandError::Plan(error)),
    }
    if options.out_dir.exists() && !options.out_dir.is_dir() {
        return Err(ExportCommandError::OutputNotDirectory(
            options.out_dir.clone(),
        ));
    }
    let payload = request_payload(source, &segments, options);
    let json = payload
        .to_json()
        .map_err(|error| ExportCommandError::Payload(error.to_string()))?;
    let kind = match options.mode {
        ExportMode::Merged => JobKind::Merge,
        ExportMode::Separate => JobKind::Cut,
    };
    Ok(PlannedExport {
        job: NewJob {
            kind,
            payload: json,
        },
        payload,
    })
}

/// Re-checks that `path` is an existing, readable video file without probing.
pub(crate) fn check_source_file(path: &Path) -> Result<(), SourceError> {
    let metadata = std::fs::metadata(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => SourceError::NotFound,
        _ => SourceError::Unreadable,
    })?;
    if !metadata.is_file() {
        return Err(SourceError::NotAFile);
    }
    File::open(path)
        .map(|_| ())
        .map_err(|_| SourceError::Unreadable)?;
    check_extension(path)
}

/// What one press did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submitted {
    /// A new job was queued, or the identical failed one is being retried.
    Queued(JobId),
    /// The identical job is already queued or running.
    Busy,
    /// The identical job already succeeded into `folder`; nothing was queued.
    Exported { folder: PathBuf },
}

/// Queues one export job unless an identical one already covers it; `again` queues another copy
/// of a finished export. This does file-system and database work: call it from a blocking
/// worker, never from a UI handler.
pub fn submit_export(
    scheduler: &JobScheduler,
    store: Option<&dyn JobStore>,
    source: &Path,
    info: &MediaInfo,
    rows: &[Segment],
    options: &ExportOptions,
    again: bool,
) -> Result<Submitted, ExportCommandError> {
    check_source_file(source).map_err(ExportCommandError::SourceInvalid)?;
    let planned = plan_export_job(source, info, rows, options)?;
    let refused = |error: String| ExportCommandError::Submit(error);
    let _guard = submission_lock();
    let jobs = stored_exports(scheduler, store).map_err(|error| refused(error.to_string()))?;
    match repeat_action(planned.payload(), &jobs) {
        RepeatAction::Busy => return Ok(Submitted::Busy),
        RepeatAction::Retry(id) => {
            scheduler.retry(id);
            return Ok(Submitted::Queued(id));
        }
        RepeatAction::AskAgain(id) if !again => {
            let folder = jobs
                .into_iter()
                .find(|(job, _, _)| *job == id)
                .map(|(_, _, payload)| payload.out_dir)
                .unwrap_or_else(|| options.out_dir.clone());
            return Ok(Submitted::Exported { folder });
        }
        RepeatAction::AskAgain(_) | RepeatAction::NewJob => {}
    }
    planned.create_out_dir()?;
    scheduler
        .submit(planned.into_job())
        .map(Submitted::Queued)
        .map_err(|error| refused(error.to_string()))
}

/// The user-facing text that explains `error`.
pub fn error_key(error: &ExportCommandError) -> Text {
    match error {
        ExportCommandError::NoSource => Text::ExportErrorNoSource,
        ExportCommandError::SourceInvalid(error) => source_error_text(error),
        ExportCommandError::SchedulerUnavailable => Text::ExportErrorUnavailable,
        ExportCommandError::Segments(_) => Text::ExportErrorSegments,
        ExportCommandError::Plan(PlanError::InvalidStem) => Text::ExportErrorStem,
        ExportCommandError::Plan(PlanError::NotAbsolute(_)) => Text::ExportErrorFolder,
        ExportCommandError::Plan(PlanError::OutputEqualsSource) => Text::ExportErrorOverwrite,
        ExportCommandError::Plan(PlanError::UnsafePath) => Text::ExportErrorUnsafePath,
        ExportCommandError::Plan(_) => Text::ExportErrorSegments,
        ExportCommandError::OutputNotDirectory(_) => Text::ExportErrorFolderIsFile,
        ExportCommandError::OutputCreate(_) => Text::ExportErrorFolderCreate,
        ExportCommandError::OutputNotWritable(_) => Text::ExportErrorFolderNotWritable,
        ExportCommandError::Payload(_) | ExportCommandError::Submit(_) => Text::ExportErrorSubmit,
    }
}

/// A new folder next to the source, named `<stem>-export`, numbered when taken.
/// Never the source's own folder; `None` when the source path is not absolute.
pub fn default_output_dir(source: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if !source.is_absolute() {
        return None;
    }
    let parent = source.parent()?;
    let stem = source.file_stem()?.to_string_lossy();
    (1..)
        .map(|number| match number {
            1 => parent.join(format!("{stem}-export")),
            n => parent.join(format!("{stem}-export ({n})")),
        })
        .find(|candidate| !exists(candidate))
}

/// Like [`default_output_dir`], but when the source's own folder cannot be written (a read-only
/// drive, say) the new folder goes below `videos` instead. Without a `videos` folder, or when the
/// source's folder is writable or unknown, it stays next to the source.
pub fn default_output_dir_or_videos(
    source: &Path,
    exists: &dyn Fn(&Path) -> bool,
    videos: Option<&Path>,
) -> Option<PathBuf> {
    let next_to_source = default_output_dir(source, exists)?;
    let (Some(videos), Some(parent)) = (videos, source.parent()) else {
        return Some(next_to_source);
    };
    // A parent that does not exist is not probed: probing would create it.
    if !parent.is_dir() || check_output_folder(parent) == FolderCheck::Ready {
        return Some(next_to_source);
    }
    default_output_dir(&videos.join(source.file_name()?), exists).or(Some(next_to_source))
}

/// The check the panel runs while the user types or comes back to the window. A folder that
/// does not exist is left alone, so a half-typed path never creates folders; the exception is
/// `verified`, a folder known to have existed, which is created again. This does file-system
/// work: call it from a blocking worker.
pub fn recheck_output_folder(path: &Path, verified: Option<&Path>) -> Option<FolderCheck> {
    (path.exists() || verified == Some(path)).then(|| check_output_folder(path))
}

/// The user's own videos folder (`Movies` on macOS), when the system names it and it exists.
pub fn user_videos_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    let folder = if cfg!(target_os = "macos") {
        "Movies"
    } else {
        "Videos"
    };
    let path = PathBuf::from(home).join(folder);
    path.is_dir().then_some(path)
}

/// The default output name: the source file name without its extension.
pub fn default_stem(source: &Path) -> String {
    source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaio_core::domain::{
        media::{MediaInfo, VideoStream},
        time::TimeMs,
    };

    fn sample_info() -> MediaInfo {
        MediaInfo {
            duration: TimeMs(30_000),
            container: "matroska,webm".into(),
            file_size: None,
            bit_rate: None,
            video: Some(VideoStream {
                codec: "h264".into(),
                width: 320,
                height: 240,
                frame_rate: None,
            }),
            audio: vec![],
        }
    }

    #[test]
    fn fast_merge_mkv_into_own_folder_with_same_stem_is_allowed() {
        let dir = std::env::temp_dir().join("vaio-export-cmd-test");
        let mkv = dir.join("clip.mkv");
        let rows = [Segment::new(TimeMs(6_000), TimeMs(10_000))];
        let options = ExportOptions::new(
            CutMode::Fast,
            ExportMode::Merged,
            dir.clone(),
            "clip".into(),
        );
        assert!(plan_export_job(&mkv, &sample_info(), &rows, &options).is_ok());

        let mp4 = dir.join("clip.mp4");
        let err = plan_export_job(&mp4, &sample_info(), &rows, &options)
            .err()
            .expect("same-name mp4 into own folder must still be refused");
        assert_eq!(err, ExportCommandError::Plan(PlanError::OutputEqualsSource));
    }
}
