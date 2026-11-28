use super::*;
use crate::domain::job::FailureKind;
use crate::settings::Settings;

#[test]
fn every_failure_kind_has_plain_text_in_both_languages() {
    for (kind, english, vietnamese) in [
        (
            Some(FailureKind::NoPermission),
            "You don’t have permission to access a file or folder needed for this export.",
            "Bạn không có quyền truy cập một tệp hoặc thư mục cần cho lần xuất này.",
        ),
        (
            Some(FailureKind::DiskFull),
            "There isn’t enough free disk space to export.",
            "Không đủ dung lượng đĩa để xuất.",
        ),
        (
            Some(FailureKind::SourceMissing),
            "The source video could not be found.",
            "Không tìm thấy video nguồn.",
        ),
        (
            Some(FailureKind::FolderMissing),
            "The output folder could not be found.",
            "Không tìm thấy thư mục xuất.",
        ),
        (
            Some(FailureKind::Unknown),
            "Something went wrong. Please try again.",
            "Đã xảy ra lỗi. Vui lòng thử lại.",
        ),
    ] {
        let text = failure_text(kind);
        assert!(Text::ALL.contains(&text));
        assert_eq!(tr(Language::English, text), english);
        assert_eq!(tr(Language::Vietnamese, text), vietnamese);
    }
    assert_eq!(failure_text(None), failure_text(Some(FailureKind::Unknown)));
}

#[test]
fn every_text_has_non_empty_english_and_vietnamese() {
    for text in Text::ALL {
        assert!(
            !tr(Language::English, text).is_empty(),
            "{text:?} has no English text"
        );
        assert!(
            !tr(Language::Vietnamese, text).is_empty(),
            "{text:?} has no Vietnamese text"
        );
    }
}

#[test]
fn every_new_text_exists_in_both_languages() {
    for (text, english, vietnamese) in [
        (
            Text::UpdateJobsRunning,
            "{0} exports are still running. Updating now stops them.",
            "Đang có {0} lần xuất chưa xong. Cập nhật ngay sẽ dừng chúng.",
        ),
        (
            Text::UpdateAfterJobs,
            "Update after they finish",
            "Cập nhật sau khi xong",
        ),
        (
            Text::UpdateNowStop,
            "Update now and stop them",
            "Cập nhật ngay và dừng chúng",
        ),
        (
            Text::UpdateWaitingForJobs,
            "Waiting for the exports to finish…",
            "Đang chờ các lần xuất hoàn tất…",
        ),
    ] {
        assert!(Text::ALL.contains(&text));
        assert_eq!(tr(Language::English, text), english);
        assert_eq!(tr(Language::Vietnamese, text), vietnamese);
    }
    assert_eq!(
        tr_fmt(Language::English, Text::UpdateJobsRunning, &["3"]),
        "3 exports are still running. Updating now stops them."
    );
    assert_eq!(
        tr_fmt(Language::Vietnamese, Text::UpdateJobsRunning, &["3"]),
        "Đang có 3 lần xuất chưa xong. Cập nhật ngay sẽ dừng chúng."
    );
}

#[test]
fn vietnamese_differs_from_english_for_every_text_except_app_title() {
    for text in Text::ALL {
        // The app name and the language names are the same word in both languages.
        if matches!(
            text,
            Text::AppTitle | Text::LanguageEnglish | Text::LanguageVietnamese
        ) {
            continue;
        }
        assert_ne!(
            tr(Language::English, text),
            tr(Language::Vietnamese, text),
            "{text:?} is not translated"
        );
    }
}

#[test]
fn placeholder_count_matches_between_languages() {
    for text in Text::ALL {
        let english = tr(Language::English, text).matches('{').count();
        let vietnamese = tr(Language::Vietnamese, text).matches('{').count();
        assert_eq!(
            english, vietnamese,
            "{text:?} has a different placeholder count"
        );
    }
}

#[test]
fn tr_fmt_fills_indexed_placeholders_in_their_own_positions() {
    let text = tr_fmt(Language::English, Text::UpdateDownloading, &["AAA", "BBB"]);
    assert!(text.contains("AAA"), "first argument missing: {text}");
    assert!(text.contains("BBB"), "second argument missing: {text}");
    assert!(
        text.find("AAA") < text.find("BBB"),
        "arguments out of order: {text}"
    );
    assert!(!text.contains("{0}") && !text.contains("{1}"));
}

#[test]
fn tr_fmt_leaves_placeholder_without_argument_as_is() {
    let text = tr_fmt(Language::English, Text::UpdateAvailable, &["1.2.0"]);
    assert!(text.contains("1.2.0"));
    assert!(
        text.contains("{1}"),
        "missing placeholder was dropped: {text}"
    );
}

#[test]
fn tr_fmt_ignores_extra_argument() {
    let with_extra = tr_fmt(
        Language::English,
        Text::UpdateAvailable,
        &["1.2.0", "45.5", "EXTRA"],
    );
    let without = tr_fmt(Language::English, Text::UpdateAvailable, &["1.2.0", "45.5"]);
    assert_eq!(with_extra, without);
    assert!(!with_extra.contains("EXTRA"));
}

#[test]
fn tr_fmt_does_not_expand_placeholders_inside_arguments() {
    let text = tr_fmt(Language::English, Text::UpdateAvailable, &["{1}", "45.5"]);
    assert_eq!(
        text.matches("45.5").count(),
        1,
        "argument was re-expanded: {text}"
    );
    assert_eq!(
        text.matches("{1}").count(),
        1,
        "argument was re-expanded: {text}"
    );
}

#[test]
fn needs_language_choice_when_unset() {
    assert!(Settings::default().needs_language_choice());
    let chosen = Settings {
        language: Some(Language::Vietnamese),
        ..Default::default()
    };
    assert!(!chosen.needs_language_choice());
}

/// Position of each text in the enum, numbered from 0. Exhaustive on purpose:
/// a new variant fails to compile until it is numbered here.
fn index(t: Text) -> usize {
    match t {
        Text::AppTitle => 0,
        Text::ChooseLanguageTitle => 1,
        Text::ChooseLanguageBody => 2,
        Text::LanguageEnglish => 3,
        Text::LanguageVietnamese => 4,
        Text::SettingsTitle => 5,
        Text::SettingsLanguage => 6,
        Text::SettingsVersion => 7,
        Text::UpdateChecking => 8,
        Text::UpdateUpToDate => 9,
        Text::UpdateAvailable => 10,
        Text::UpdateDownload => 11,
        Text::UpdateInstall => 12,
        Text::UpdateDownloading => 13,
        Text::UpdateRetry => 14,
        Text::UpdateConfirmTitle => 15,
        Text::UpdateConfirmBody => 16,
        Text::UpdateLater => 17,
        Text::UpdateNow => 18,
        Text::ErrorGeneric => 19,
        Text::SettingsUpdates => 20,
        Text::UpdateCheck => 21,
        Text::UpdateReady => 22,
        Text::UpdateInstalled => 23,
        Text::UpdateFailed => 24,
        Text::UpdateInstallFailed => 25,
        Text::UpdateDownloaded => 26,
        Text::SettingsSaveFailed => 27,
        Text::Close => 28,
        Text::UpdateDownloadingUnknown => 29,
        Text::WorkspaceAddFile => 30,
        Text::WorkspaceSettings => 31,
        Text::SourcesTitle => 32,
        Text::SourcesEmpty => 33,
        Text::PreviewTitle => 34,
        Text::PreviewEmpty => 35,
        Text::InspectorTitle => 36,
        Text::InspectorEmpty => 37,
        Text::TimelineTitle => 38,
        Text::TimelineEmpty => 39,
        Text::QueueTitle => 40,
        Text::QueueEmpty => 41,
        Text::QueueCollapse => 42,
        Text::QueueExpand => 43,
        Text::SourceErrorTitle => 44,
        Text::SourceErrorBody => 45,
        Text::PreviewPlay => 46,
        Text::PreviewPause => 47,
        Text::PreviewSeek => 48,
        Text::PreviewLoading => 49,
        Text::PreviewFailed => 50,
        Text::JobQueued => 51,
        Text::JobRunning => 52,
        Text::JobSucceeded => 53,
        Text::JobFailed => 54,
        Text::JobCancelled => 55,
        Text::JobUnknown => 56,
        Text::InspectorContainer => 57,
        Text::InspectorVideo => 58,
        Text::InspectorAudio => 59,
        Text::SegmentsTitle => 60,
        Text::SegmentStart => 61,
        Text::SegmentEnd => 62,
        Text::SegmentAdd => 63,
        Text::SegmentRemove => 64,
        Text::SegmentsEmptyHint => 65,
        Text::SegmentErrorInvalid => 66,
        Text::SegmentErrorReversed => 67,
        Text::SegmentErrorBeyond => 68,
        Text::ExportTitle => 69,
        Text::ExportCutFast => 70,
        Text::ExportCutPrecise => 71,
        Text::ExportCutFastHint => 72,
        Text::ExportCutPreciseHint => 73,
        Text::ExportModeSeparate => 74,
        Text::ExportModeMerged => 75,
        Text::ExportOutputFolder => 76,
        Text::ExportNameStem => 77,
        Text::ExportButton => 78,
        Text::ExportQueued => 79,
        Text::ExportSubmitting => 80,
        Text::ExportErrorNoSource => 81,
        Text::ExportErrorUnavailable => 82,
        Text::ExportErrorSegments => 83,
        Text::ExportErrorStem => 84,
        Text::ExportErrorFolder => 85,
        Text::ExportErrorFolderIsFile => 86,
        Text::ExportErrorFolderCreate => 87,
        Text::ExportErrorOverwrite => 88,
        Text::ExportErrorUnsafePath => 89,
        Text::ExportErrorSubmit => 90,
        Text::ProcessAllButton => 91,
        Text::ProcessAllQueued => 92,
        Text::ProcessAllSkipped => 93,
        Text::ProcessAllFailed => 94,
        Text::MissingToolTitle => 95,
        Text::MissingToolBody => 96,
        Text::MissingToolFolder => 97,
        Text::MissingToolCheck => 98,
        Text::MissingToolInvalid => 99,
        Text::MissingToolDamaged => 100,
        Text::UpdateNotSetUp => 101,
        Text::UpdateErrorFileTitle => 102,
        Text::StartupErrorTitle => 103,
        Text::StartupNewerData => 104,
        Text::StartupUnknownDatabase => 105,
        Text::StartupOther => 106,
        Text::StartupDataFolder => 107,
        Text::UpdateJobsRunning => 108,
        Text::UpdateAfterJobs => 109,
        Text::UpdateNowStop => 110,
        Text::UpdateWaitingForJobs => 111,
        Text::SourceErrorNotFound => 112,
        Text::SourceErrorNotAFile => 113,
        Text::SourceErrorUnreadable => 114,
        Text::SourceErrorNotVideo => 115,
        Text::SourceErrorNoVideoStream => 116,
        Text::SourceErrorProbeFailed => 117,
        Text::ExportFailureNoPermission => 118,
        Text::ExportFailureDiskFull => 119,
        Text::ExportFailureSourceMissing => 120,
        Text::ExportFailureFolderMissing => 121,
        Text::ToastExportFailedTitle => 122,
        Text::ToastBatchFailedTitle => 123,
        Text::ToastJobFailedTitle => 124,
        Text::ToastJobsFailedTitle => 125,
        Text::ToastSeeQueue => 126,
        Text::ToastExportDoneTitle => 127,
        Text::ToastExportsDoneTitle => 128,
        Text::ToastExportDoneBody => 129,
        Text::ToastSourceFailedTitle => 130,
    }
}

#[test]
fn text_all_lists_every_variant_in_enum_order() {
    for (position, text) in Text::ALL.iter().enumerate() {
        assert_eq!(
            index(*text),
            position,
            "Text::ALL[{position}] is {text:?}, which is out of enum order"
        );
    }
    // The last variant has the highest index.
    let highest = index(Text::ToastSourceFailedTitle);
    assert_eq!(
        Text::ALL.len(),
        highest + 1,
        "Text::ALL does not list every variant"
    );
}

/// The numbers of the well-formed `{N}` placeholders in `s`, in order of appearance.
fn placeholder_numbers(s: &str) -> Vec<usize> {
    let mut numbers = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        let key = &after[..end];
        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(number) = key.parse::<usize>() {
                numbers.push(number);
            }
        }
        rest = &after[end + 1..];
    }
    numbers
}

#[test]
fn placeholders_appear_in_the_same_order_in_both_languages() {
    for text in Text::ALL {
        assert_eq!(
            placeholder_numbers(tr(Language::English, text)),
            placeholder_numbers(tr(Language::Vietnamese, text)),
            "{text:?} has its placeholders in a different order"
        );
    }
}

#[test]
fn language_roundtrips_through_code() {
    assert_eq!(Language::English.code(), "en");
    assert_eq!(Language::Vietnamese.code(), "vi");
    assert_eq!(Language::from_code("en"), Some(Language::English));
    assert_eq!(Language::from_code("vi"), Some(Language::Vietnamese));
    assert_eq!(Language::from_code("EN"), None);
    assert_eq!(Language::from_code("fr"), None);
    assert_eq!(Language::from_code(""), None);
    for language in [Language::English, Language::Vietnamese] {
        assert_eq!(Language::from_code(language.code()), Some(language));
    }
}

#[test]
fn every_startup_text_exists_in_both_languages() {
    for text in [
        Text::StartupErrorTitle,
        Text::StartupNewerData,
        Text::StartupUnknownDatabase,
        Text::StartupOther,
        Text::StartupDataFolder,
    ] {
        assert!(Text::ALL.contains(&text), "{text:?} is not in Text::ALL");
        assert!(
            !tr(Language::English, text).is_empty(),
            "{text:?} has no English text"
        );
        assert!(
            !tr(Language::Vietnamese, text).is_empty(),
            "{text:?} has no Vietnamese text"
        );
    }
}
