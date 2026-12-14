use super::index_table::index;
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
            "The original video could not be found.",
            "Không tìm thấy video gốc.",
        ),
        (
            Some(FailureKind::FolderMissing),
            "The save folder could not be found.",
            "Không tìm thấy thư mục lưu.",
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
fn failed_event_reasons_have_plain_text_in_both_languages() {
    for (kind, english, vietnamese) in [
        (
            FailureKind::DurationMismatch,
            "The exported file’s duration doesn’t match.",
            "Thời lượng tệp xuất không khớp.",
        ),
        (
            FailureKind::KeyframeUnavailable,
            "Could not read the frames needed to start the cut.",
            "Không đọc được khung hình cần thiết để bắt đầu đoạn cắt.",
        ),
        (
            FailureKind::ProbeFailed,
            "Could not read or decode the file.",
            "Không đọc hoặc giải mã được tệp.",
        ),
        (
            FailureKind::DecodeFailed,
            "Could not read or decode the file.",
            "Không đọc hoặc giải mã được tệp.",
        ),
        (
            FailureKind::ContainerMismatch,
            "The exported file has the wrong format.",
            "Định dạng tệp xuất không đúng.",
        ),
        (
            FailureKind::StreamMismatch,
            "The exported file has the wrong streams.",
            "Luồng trong tệp xuất không đúng.",
        ),
    ] {
        let text = failure_text(Some(kind));
        assert!(Text::ALL.contains(&text));
        assert_eq!(tr(Language::English, text), english);
        assert_eq!(tr(Language::Vietnamese, text), vietnamese);
    }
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
            "{0} exports are still going. Updating now stops them.",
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
        "3 exports are still going. Updating now stops them."
    );
    assert_eq!(
        tr_fmt(Language::Vietnamese, Text::UpdateJobsRunning, &["3"]),
        "Đang có 3 lần xuất chưa xong. Cập nhật ngay sẽ dừng chúng."
    );
}

#[test]
fn vietnamese_differs_from_english_for_every_text_except_app_title() {
    for text in Text::ALL {
        // The app name, language names, and format acronyms are the same in both languages.
        if matches!(
            text,
            Text::AppTitle
                | Text::LanguageEnglish
                | Text::LanguageVietnamese
                | Text::ExportFormatMp4
                | Text::ExportFormatWav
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
    let highest = index(Text::ExportWavAudioOnly);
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

// Programmer terms that must not reach a customer. The owner approved this list together with
// the wording table (docs/superpowers/specs/2026-11-29-copy-review-table.md, section C).
/// English terms, matched as whole words, ignoring case.
const BANNED_TERMS_EN: &[&str] = &[
    "inspector",
    "container",
    "keyframe",
    "codec",
    "re-encode",
    "re-encodes",
    "re-encoding",
    "absolute path",
    "control character",
    "queue",
    "queued",
    "job",
    "jobs",
    "source",
    "sources",
    "output folder",
    "seek",
];

/// Vietnamese terms, matched anywhere in the text, ignoring case.
const BANNED_TERMS_VI: &[&str] = &[
    "đường dẫn tuyệt đối",
    "khung hình chính",
    "mã hóa",
    "ký tự điều khiển",
    "hàng đợi",
    "tác vụ",
    "thư mục xuất",
    "thư mục đầu ra",
    "container",
    "codec",
    "inspector",
    "keyframe",
];

fn contains_word(text: &str, term: &str) -> bool {
    let (text, term) = (text.to_lowercase(), term.to_lowercase());
    text.match_indices(&term).any(|(start, found)| {
        let before = text[..start].chars().next_back();
        let after = text[start + found.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn banned_uses(language: Language, terms: &[&str], whole_words: bool) -> Vec<String> {
    let mut found = Vec::new();
    for text in Text::ALL {
        let line = tr(language, text);
        for term in terms {
            let hit = if whole_words {
                contains_word(line, term)
            } else {
                line.to_lowercase().contains(&term.to_lowercase())
            };
            if hit {
                found.push(format!("{text:?} uses “{term}”: {line}"));
            }
        }
    }
    found
}

#[test]
fn no_english_text_contains_a_banned_term() {
    let found = banned_uses(Language::English, BANNED_TERMS_EN, true);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn no_vietnamese_text_contains_a_banned_term() {
    let found = banned_uses(Language::Vietnamese, BANNED_TERMS_VI, false);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_banned_term_matcher_respects_word_boundaries() {
    assert!(contains_word("Open the job queue", "queue"));
    assert!(contains_word("Re-encodes the video", "re-encodes"));
    assert!(!contains_word("Sourced locally", "source"));
    assert!(!contains_word("Unqueued", "queue"));
}
