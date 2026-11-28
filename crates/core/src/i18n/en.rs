use super::Text;

/// English strings, one arm per text key.
pub fn text(text: Text) -> &'static str {
    match text {
        Text::AppTitle => "Video All-in-One",
        Text::ChooseLanguageTitle => "Choose your language",
        Text::ChooseLanguageBody => {
            "Select the language for the app. You can change it later in Settings."
        }
        Text::LanguageEnglish => "English",
        Text::LanguageVietnamese => "Tiếng Việt",
        Text::SettingsTitle => "Settings",
        Text::SettingsLanguage => "Language",
        Text::SettingsVersion => "Version {0}",
        Text::UpdateChecking => "Checking for updates…",
        Text::UpdateUpToDate => "You have the latest version",
        Text::UpdateAvailable => "Version {0} is available ({1} MB)",
        Text::UpdateDownload => "Download",
        Text::UpdateInstall => "Install",
        Text::UpdateDownloading => "Downloading {0} of {1} MB",
        Text::UpdateRetry => "Try again",
        Text::UpdateConfirmTitle => "Update now?",
        Text::UpdateConfirmBody => {
            "The app will restart to finish the update. Download size: {0} MB."
        }
        Text::UpdateLater => "Later",
        Text::UpdateNow => "Update now",
        Text::UpdateJobsRunning => "{0} exports are still running. Updating now stops them.",
        Text::UpdateAfterJobs => "Update after they finish",
        Text::UpdateNowStop => "Update now and stop them",
        Text::UpdateWaitingForJobs => "Waiting for the exports to finish…",
        Text::SourceErrorNotFound => "The file was not found. It may have been moved or deleted.",
        Text::SourceErrorNotAFile => "The path is a folder, not a file.",
        Text::SourceErrorUnreadable => "The file cannot be read. Check its permissions.",
        Text::SourceErrorNotVideo => "This file type is not a supported video format.",
        Text::SourceErrorNoVideoStream => "This file has no video track. Choose a video file.",
        Text::SourceErrorProbeFailed => "The file could not be analyzed. It may be damaged.",
        Text::ErrorGeneric => "Something went wrong. Please try again.",
        Text::SettingsUpdates => "Updates",
        Text::UpdateCheck => "Check for updates",
        Text::UpdateReady => "Ready to install",
        Text::UpdateInstalled => "Update installed",
        Text::UpdateFailed => "Couldn’t update. Try again.",
        Text::UpdateInstallFailed => "Couldn’t install the update. Try again.",
        Text::UpdateDownloaded => "Downloaded {0} MB",
        Text::SettingsSaveFailed => "Couldn’t save your language. Try again.",
        Text::Close => "Close",
        Text::UpdateDownloadingUnknown => "Downloading {0} MB",
        Text::WorkspaceAddFile => "Add file…",
        Text::WorkspaceSettings => "Settings…",
        Text::SourcesTitle => "Sources",
        Text::SourcesEmpty => "No files yet",
        Text::PreviewTitle => "Preview",
        Text::PreviewEmpty => "Add a file to preview",
        Text::InspectorTitle => "Inspector",
        Text::InspectorEmpty => "Select a file to inspect",
        Text::TimelineTitle => "Timeline",
        Text::TimelineEmpty => "No segments yet",
        Text::QueueTitle => "Job queue",
        Text::QueueEmpty => "No jobs yet",
        Text::QueueCollapse => "Collapse queue",
        Text::QueueExpand => "Expand queue",
        Text::SourceErrorTitle => "Couldn’t open file",
        Text::SourceErrorBody => "Choose a readable video or audio file.",
        Text::PreviewPlay => "Play",
        Text::PreviewPause => "Pause",
        Text::PreviewSeek => "Seek",
        Text::PreviewLoading => "Loading preview…",
        Text::PreviewFailed => "Couldn’t play this file.",
        Text::JobQueued => "Queued",
        Text::JobRunning => "Running",
        Text::JobSucceeded => "Completed",
        Text::JobFailed => "Failed",
        Text::JobCancelled => "Cancelled",
        Text::JobUnknown => "Waiting for status",
        Text::InspectorContainer => "Container: {0}",
        Text::InspectorVideo => "Video: {0} · {1} × {2}",
        Text::InspectorAudio => "Audio: {0} · {1} channels",
        Text::SegmentsTitle => "Segments",
        Text::SegmentStart => "Start",
        Text::SegmentEnd => "End",
        Text::SegmentAdd => "Add segment",
        Text::SegmentRemove => "Remove",
        Text::SegmentsEmptyHint => "Add at least one segment to export.",
        Text::SegmentErrorInvalid => "Enter a time like 90, 01:30 or 00:01:30.500.",
        Text::SegmentErrorReversed => "The end must be after the start.",
        Text::SegmentErrorBeyond => "The end is after the end of the video ({0}).",
        Text::ExportTitle => "Export",
        Text::ExportCutFast => "Fast",
        Text::ExportCutPrecise => "Precise",
        Text::ExportCutFastHint => {
            "Fast copies the video without re-encoding, so cuts snap to the nearest keyframe."
        }
        Text::ExportCutPreciseHint => {
            "Precise re-encodes the video to cut exactly at the times you set. It takes longer."
        }
        Text::ExportModeSeparate => "Separate files",
        Text::ExportModeMerged => "One merged file",
        Text::ExportOutputFolder => "Output folder",
        Text::ExportNameStem => "File name",
        Text::ExportButton => "Export",
        Text::ExportQueued => "Export queued as job #{0}.",
        Text::ExportSubmitting => "Adding to the queue…",
        Text::ExportErrorNoSource => "Add and select a video first.",
        Text::ExportErrorUnavailable => "The export queue is not available.",
        Text::ExportErrorSegments => "Fix the segments before exporting.",
        Text::ExportErrorStem => {
            "The file name is empty, too long or has a character that is not allowed."
        }
        Text::ExportErrorFolder => "Enter the output folder as an absolute path.",
        Text::ExportErrorFolderIsFile => "The output folder is an existing file.",
        Text::ExportErrorFolderCreate => "Couldn’t create the output folder.",
        Text::ExportErrorOverwrite => "The output would overwrite the source video.",
        Text::ExportErrorUnsafePath => {
            "The video path or output folder contains a control character, such as a line break."
        }
        Text::ExportErrorSubmit => "Couldn’t add the export to the queue. Try again.",
        Text::ProcessAllButton => "Process all",
        Text::ProcessAllQueued => "{0} exports queued.",
        Text::ProcessAllSkipped => "{0} without segments skipped.",
        Text::ProcessAllFailed => "Nothing was queued. “{0}” can’t be exported: {1}",
        Text::MissingToolTitle => "{0} is missing",
        Text::MissingToolBody => {
            "{0} was not found. Install it with: {1}, or choose the folder that contains it."
        }
        Text::MissingToolFolder => "Folder with FFmpeg and FFprobe",
        Text::MissingToolCheck => "Check",
        Text::MissingToolInvalid => "FFmpeg and FFprobe were not both found in that folder.",
        Text::MissingToolDamaged => "The installation is incomplete. Reinstall Video All-in-One.",
        Text::UpdateNotSetUp => "Updates are not set up in this build.",
        Text::UpdateErrorFileTitle => "The last update did not finish",
        Text::StartupErrorTitle => "Video All-in-One cannot open your data",
        Text::StartupNewerData => "Your data was created by a newer version of Video All-in-One. Install the newest version to open it.",
        Text::StartupUnknownDatabase => "The data file in the data folder is not from Video All-in-One. Nothing was changed.",
        Text::StartupOther => "Video All-in-One could not open its data. Your videos and files were not changed.",
        Text::StartupDataFolder => "Data folder: {0}",
        Text::ExportFailureNoPermission => {
            "You don’t have permission to access a file or folder needed for this export."
        }
        Text::ExportFailureDiskFull => "There isn’t enough free disk space to export.",
        Text::ExportFailureSourceMissing => "The source video could not be found.",
        Text::ExportFailureFolderMissing => "The output folder could not be found.",
        Text::ToastExportFailedTitle => "Cannot export “{0}”",
        Text::ToastBatchFailedTitle => "Cannot queue the exports",
        Text::ToastJobFailedTitle => "An export failed",
        Text::ToastJobsFailedTitle => "{0} videos could not be exported",
        Text::ToastSeeQueue => "Open the job queue for details.",
        Text::ToastExportDoneTitle => "Export finished",
        Text::ToastExportsDoneTitle => "{0} exports finished",
        Text::ToastExportDoneBody => "The files are in the output folder.",
        Text::ToastSourceFailedTitle => "Cannot open “{0}”",
        Text::QueueCopyDetails => "Copy details",
        Text::ExportErrorFolderNotWritable => "You can’t save to this folder. Choose another folder.",
        Text::ToastFolderRecreatedTitle => "Output folder created again",
        Text::ToastFolderRecreatedBody => "“{0}” was missing, so it was created again.",
    }
}
