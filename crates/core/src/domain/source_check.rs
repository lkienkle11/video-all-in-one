//! Checks that a chosen source file is a video before it is analyzed.

use crate::domain::media::MediaInfo;
use crate::i18n::Text;
use std::path::Path;

/// File extensions accepted as video sources, in lower case.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "webm", "m4v", "mpg", "mpeg", "flv", "wmv", "ts", "3gp", "mts",
    "m2ts", "ogv", "vob",
];

/// Why a chosen source cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    NotFound,
    NotAFile,
    Unreadable,
    NotVideoExtension,
    NoVideoStream,
    ProbeFailed,
}

/// Accepts a path whose extension is a known video extension, ignoring case.
pub fn check_extension(path: &Path) -> Result<(), SourceError> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase());
    match extension {
        Some(extension) if VIDEO_EXTENSIONS.contains(&extension.as_str()) => Ok(()),
        _ => Err(SourceError::NotVideoExtension),
    }
}

/// Accepts media that has a video stream. Audio-only media is rejected.
pub fn check_media(info: &MediaInfo) -> Result<(), SourceError> {
    match info.video {
        Some(_) => Ok(()),
        None => Err(SourceError::NoVideoStream),
    }
}

/// The UI text that explains a source error.
pub fn source_error_text(error: &SourceError) -> Text {
    match error {
        SourceError::NotFound => Text::SourceErrorNotFound,
        SourceError::NotAFile => Text::SourceErrorNotAFile,
        SourceError::Unreadable => Text::SourceErrorUnreadable,
        SourceError::NotVideoExtension => Text::SourceErrorNotVideo,
        SourceError::NoVideoStream => Text::SourceErrorNoVideoStream,
        SourceError::ProbeFailed => Text::SourceErrorProbeFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::media::{AudioStream, VideoStream};
    use crate::domain::time::TimeMs;
    use crate::i18n::{tr, Language};

    fn info(video: Option<VideoStream>, audio: Vec<AudioStream>) -> MediaInfo {
        MediaInfo {
            duration: TimeMs(1_000),
            container: "mov,mp4,m4a,3gp,3g2,mj2".to_string(),
            file_size: None,
            bit_rate: None,
            video,
            audio,
            subtitles: Vec::new(),
        }
    }

    #[test]
    fn docx_and_png_are_rejected_by_extension() {
        assert_eq!(
            check_extension(Path::new("/videos/notes.docx")),
            Err(SourceError::NotVideoExtension)
        );
        assert_eq!(
            check_extension(Path::new("/videos/picture.png")),
            Err(SourceError::NotVideoExtension)
        );
    }

    #[test]
    fn extension_check_ignores_case() {
        assert_eq!(check_extension(Path::new("/videos/CLIP.MP4")), Ok(()));
        assert_eq!(check_extension(Path::new("/videos/Clip.Mov")), Ok(()));
    }

    #[test]
    fn common_phone_and_camera_formats_are_accepted_by_extension() {
        for filename in ["clip.3gp", "clip.MTS", "clip.m2ts", "clip.ogv", "clip.vob"] {
            assert_eq!(check_extension(Path::new(filename)), Ok(()), "{filename}");
        }
    }

    #[test]
    fn audio_only_media_info_is_rejected() {
        let audio = vec![AudioStream {
            codec: "aac".to_string(),
            channels: 2,
            sample_rate: None,
            title: None,
            language: None,
        }];
        assert_eq!(
            check_media(&info(None, audio)),
            Err(SourceError::NoVideoStream)
        );
    }

    #[test]
    fn media_with_a_video_stream_is_accepted() {
        let video = Some(VideoStream {
            codec: "h264".to_string(),
            width: 1920,
            height: 1080,
            frame_rate: None,
        });
        assert_eq!(check_media(&info(video, Vec::new())), Ok(()));
    }

    #[test]
    fn every_source_error_has_both_language_texts() {
        for error in [
            SourceError::NotFound,
            SourceError::NotAFile,
            SourceError::Unreadable,
            SourceError::NotVideoExtension,
            SourceError::NoVideoStream,
            SourceError::ProbeFailed,
        ] {
            let text = source_error_text(&error);
            assert!(
                !tr(Language::English, text).is_empty(),
                "{error:?} has no English text"
            );
            assert!(
                !tr(Language::Vietnamese, text).is_empty(),
                "{error:?} has no Vietnamese text"
            );
        }
    }
}
