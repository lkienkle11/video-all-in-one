//! Facts about a media file that the export planner needs.

use crate::domain::time::TimeMs;

/// The video stream of a media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoStream {
    /// The codec name as FFprobe reports it, such as `h264`.
    pub codec: String,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Average frame rate as `(numerator, denominator)` when reported.
    pub frame_rate: Option<(u32, u32)>,
}

/// One audio stream of a media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStream {
    /// The codec name as FFprobe reports it, such as `aac`.
    pub codec: String,
    /// The number of audio channels.
    pub channels: u32,
    /// Sample rate in Hz when reported.
    pub sample_rate: Option<u32>,
    /// The title of the track, when the file has one.
    pub title: Option<String>,
    /// The language tag, when the file has one.
    pub language: Option<String>,
}

/// One subtitle stream of a media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleStream {
    /// The codec name as FFprobe reports it, such as `subrip`.
    pub codec: String,
    /// The language tag, when the file has one.
    pub language: Option<String>,
    /// The title of the track, when the file has one.
    pub title: Option<String>,
    /// The disposition flags that are set, such as `default` or `forced`.
    pub disposition: Vec<String>,
}

impl SubtitleStream {
    /// Whether the cues are text, which every supported container can hold.
    pub fn is_text(&self) -> bool {
        matches!(
            self.codec.as_str(),
            "subrip" | "ass" | "ssa" | "mov_text" | "webvtt" | "text"
        )
    }

    /// Whether the stream is a PGS bitmap stream.
    pub fn is_pgs(&self) -> bool {
        self.codec == "hdmv_pgs_subtitle"
    }

    /// Whether an export to a file with `extension` keeps this stream. Text goes into mp4,
    /// mov and mkv and PGS into mkv; DVD and other bitmap subtitles are dropped.
    pub fn is_kept_in(&self, extension: &str) -> bool {
        match extension.to_ascii_lowercase().as_str() {
            "mkv" => self.is_text() || self.is_pgs(),
            "mp4" | "mov" => self.is_text(),
            _ => false,
        }
    }
}

/// What the analysis found in a media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    /// The total duration of the file.
    pub duration: TimeMs,
    /// The container format name as FFprobe reports it.
    pub container: String,
    /// Total file size in bytes when reported.
    pub file_size: Option<u64>,
    /// Overall bit rate in bits per second when reported.
    pub bit_rate: Option<u64>,
    /// The first video stream, when there is one.
    pub video: Option<VideoStream>,
    /// Every audio stream, in file order.
    pub audio: Vec<AudioStream>,
    /// Every subtitle stream, in file order, including the ones an export drops.
    pub subtitles: Vec<SubtitleStream>,
}
