//! Bilingual UI strings: languages, text keys and the translation lookups.

use crate::domain::job::FailureKind;

mod all;
mod en;
mod vi;

/// A language the UI can be shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Vietnamese,
}

impl Language {
    /// The stable short code stored in settings.
    pub fn code(&self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Vietnamese => "vi",
        }
    }

    /// Parses a code produced by `code`. Matching is case-sensitive.
    pub fn from_code(code: &str) -> Option<Language> {
        match code {
            "en" => Some(Language::English),
            "vi" => Some(Language::Vietnamese),
            _ => None,
        }
    }
}

/// Every piece of UI text the app shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    AppTitle,
    ChooseLanguageTitle,
    ChooseLanguageBody,
    LanguageEnglish,
    LanguageVietnamese,
    SettingsTitle,
    SettingsLanguage,
    SettingsVersion,
    UpdateChecking,
    UpdateUpToDate,
    UpdateAvailable,
    UpdateDownload,
    UpdateInstall,
    UpdateDownloading,
    UpdateRetry,
    UpdateConfirmTitle,
    UpdateConfirmBody,
    UpdateLater,
    UpdateNow,
    ErrorGeneric,
    SettingsUpdates,
    UpdateCheck,
    UpdateReady,
    UpdateInstalled,
    UpdateFailed,
    UpdateInstallFailed,
    UpdateDownloaded,
    SettingsSaveFailed,
    Close,
    UpdateDownloadingUnknown,
    WorkspaceAddFile,
    WorkspaceSettings,
    SourcesTitle,
    SourcesEmpty,
    PreviewTitle,
    PreviewEmpty,
    InspectorTitle,
    InspectorEmpty,
    TimelineTitle,
    TimelineEmpty,
    QueueTitle,
    QueueEmpty,
    QueueCollapse,
    QueueExpand,
    SourceErrorTitle,
    SourceErrorBody,
    PreviewPlay,
    PreviewPause,
    PreviewSeek,
    PreviewLoading,
    PreviewFailed,
    JobQueued,
    JobRunning,
    JobSucceeded,
    JobFailed,
    JobCancelled,
    JobUnknown,
    SegmentsTitle,
    SegmentStart,
    SegmentEnd,
    SegmentAdd,
    SegmentRemove,
    SegmentsEmptyHint,
    SegmentErrorInvalid,
    SegmentErrorReversed,
    SegmentErrorBeyond,
    ExportTitle,
    ExportModeSeparate,
    ExportModeMerged,
    ExportOutputFolder,
    ExportNameStem,
    ExportButton,
    ExportQueued,
    ExportSubmitting,
    ExportErrorNoSource,
    ExportErrorUnavailable,
    ExportErrorSegments,
    ExportErrorStem,
    ExportErrorFolder,
    ExportErrorFolderIsFile,
    ExportErrorFolderCreate,
    ExportErrorOverwrite,
    ExportErrorUnsafePath,
    ExportErrorSubmit,
    ProcessAllButton,
    ProcessAllQueued,
    ProcessAllSkipped,
    ProcessAllFailed,
    MissingToolTitle,
    MissingToolBody,
    MissingToolFolder,
    MissingToolCheck,
    MissingToolInvalid,
    MissingToolDamaged,
    UpdateNotSetUp,
    UpdateErrorFileTitle,
    StartupErrorTitle,
    StartupNewerData,
    StartupUnknownDatabase,
    StartupOther,
    StartupDataFolder,
    UpdateJobsRunning,
    UpdateAfterJobs,
    UpdateNowStop,
    UpdateWaitingForJobs,
    SourceErrorNotFound,
    SourceErrorNotAFile,
    SourceErrorUnreadable,
    SourceErrorNotVideo,
    SourceErrorNoVideoStream,
    SourceErrorProbeFailed,
    ExportFailureNoPermission,
    ExportFailureDiskFull,
    ExportFailureDetails,
    ExportRetry,
    ExportFailureSourceMissing,
    ExportFailureFolderMissing,
    ToastExportFailedTitle,
    ToastBatchFailedTitle,
    ToastJobFailedTitle,
    ToastJobsFailedTitle,
    ToastSeeQueue,
    ToastExportDoneTitle,
    ToastExportsDoneTitle,
    ToastExportDoneBody,
    ToastSourceFailedTitle,
    QueueCopyDetails,
    ExportErrorFolderNotWritable,
    ToastFolderRecreatedTitle,
    ToastFolderRecreatedBody,
    SegmentSetStartFromPreview,
    SegmentSetEndFromPreview,
    ToastNamedJobFailedTitle,
    QuitMenu,
    QuitOneExport,
    QuitMultipleExports,
    QuitKeepExporting,
    QuitAnyway,
    SettingsCopyDiagnostics,
    SettingsDiagnosticsCopied,
    UninstallTitle,
    UninstallButton,
    UninstallConfirm,
    UninstallCancel,
    UninstallConfirmBody,
    UninstallDeleteData,
    UninstallRunningJobs,
    UninstallFailed,
    SplashStarting,
    ProcessAllUnavailable,
    SettingsTimeUnit,
    SettingsTimeUnitSeconds,
    SettingsTimeUnitMilliseconds,
    SettingsTheme,
    SettingsThemeSystem,
    SettingsThemeLight,
    SettingsThemeDark,
    SettingsTimeUnitSaveFailed,
    SettingsThemeSaveFailed,
    SettingsOtherSaveFailed,
    SegmentName,
    SegmentLength,
    SegmentShortHint,
    SegmentErrorFraction,
    SegmentErrorInvalidSeconds,
    SegmentErrorOverlaps,
    SegmentErrorTooShort,
    SegmentAddAtEnd,
    SegmentAddOverlaps,
    SegmentAddNoRoom,
    ProcessAllInvalidField,
    ExportChooseFolder,
    SplashSlow,
    ActivityLog,
    ActivityLogEmpty,
    PreviewMute,
    PreviewUnmute,
    TimelinePlayhead,
    DeleteSegmentTitle,
    DeleteSegmentConfirm,
    DeleteSegmentCancel,
    DeleteSegmentHint,
    DeleteSegmentDoneTitle,
    DeleteSegmentDoneBody,
    DeleteSegmentUndo,
    UndoTakenTitle,
    UndoTakenBody,
    UndoOtherSourceBody,
    SegmentMoreActions,
    InputCut,
    InputCopy,
    InputPaste,
    ExportFailureDurationMismatch,
    ExportFailureKeyframeUnavailable,
    ExportFailureReadMedia,
    ExportFailureContainerMismatch,
    ExportFailureStreamMismatch,
    PreviewAudioFailed,
    PreviewAudioRetry,
    InputSelectAll,
    ExportBusy,
    ExportThisVideo,
    ExportAgainTitle,
    ExportAgainOpen,
    ExportAgainNew,
    SettingsReleaseHistory,
    ReleaseHistoryTitle,
    ExportFailureRetryPrecise,
    ExportFailureChooseFolder,
    ExportFormat,
    ExportFormatSource,
    ExportFormatMp4,
    ExportFormatWav,
    ExportWavAudioOnly,
    ExportNoteBecomesMp4,
    ExportNoteImageSubtitlesDropped,
    ProcessAllBusy,
    ProcessAllDone,
    DetailsOpen,
    DetailsTitle,
    DetailsFile,
    DetailsVideo,
    DetailsAudio,
    DetailsName,
    DetailsFolder,
    DetailsSize,
    DetailsCodec,
    DetailsFrameRate,
    DetailsBitRate,
    DetailsDuration,
    DetailsNoAudio,
    DetailsTrack,
    DetailsMono,
    DetailsStereo,
    DetailsChannels,
    DetailsFps,
    DetailsHertz,
    DetailsRawFormat,
    InspectorContainer,
    InspectorVideo,
    SourceRemoveLabel,
    RemoveTitle,
    RemoveLength,
    RemoveCuts,
    RemoveCutOne,
    RemoveFileKept,
    RemoveExportRunning,
    RemoveKeep,
    RemoveConfirm,
    PreviewSkipBack,
    PreviewSkipForward,
    TimelineKept,
    RemoveToast,
    SourceCutsNone,
    SourceCutsOne,
    SourceCutsMany,
    EmptyStateBody,
    UpdateNewVersion,
}

/// Returns the plain-language reason to show for a failed export.
pub fn failure_text(kind: Option<FailureKind>) -> Text {
    match kind {
        Some(FailureKind::NoPermission) => Text::ExportFailureNoPermission,
        Some(FailureKind::DiskFull) => Text::ExportFailureDiskFull,
        Some(FailureKind::SourceMissing) => Text::ExportFailureSourceMissing,
        Some(FailureKind::FolderMissing) => Text::ExportFailureFolderMissing,
        Some(FailureKind::DurationMismatch) => Text::ExportFailureDurationMismatch,
        Some(FailureKind::KeyframeUnavailable) => Text::ExportFailureKeyframeUnavailable,
        Some(FailureKind::ProbeFailed | FailureKind::DecodeFailed) => Text::ExportFailureReadMedia,
        Some(FailureKind::ContainerMismatch) => Text::ExportFailureContainerMismatch,
        Some(FailureKind::StreamMismatch) => Text::ExportFailureStreamMismatch,
        Some(FailureKind::Unknown) | None => Text::ErrorGeneric,
    }
}

/// Returns the raw text for a language, with any `{n}` placeholders unfilled.
pub fn tr(lang: Language, text: Text) -> &'static str {
    match lang {
        Language::English => en::text(text),
        Language::Vietnamese => vi::text(text),
    }
}

/// Returns the text with `{0}`, `{1}`, ... replaced by `args[0]`, `args[1]`, ...
/// A placeholder without an argument is kept as written; an extra argument is ignored.
/// Substitution is single-pass, so an argument is never expanded again.
pub fn tr_fmt(lang: Language, text: Text, args: &[&str]) -> String {
    let template = tr(lang, text);
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        let key = &after[..end];
        let is_index = !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit());
        match key
            .parse::<usize>()
            .ok()
            .filter(|_| is_index)
            .and_then(|i| args.get(i))
        {
            Some(arg) => out.push_str(arg),
            None => out.push_str(&rest[start..start + end + 2]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod index_table;
#[cfg(test)]
mod tests;
