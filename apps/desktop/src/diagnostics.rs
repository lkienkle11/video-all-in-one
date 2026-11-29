//! The text a customer can copy and send to support, and the last audio state of the preview.

use std::sync::Mutex;
use vaio_core::domain::audio_report::AudioReport;

static LAST_AUDIO: Mutex<Option<AudioReport>> = Mutex::new(None);

/// Remembers what the preview player reported about sound; the newest report wins.
pub fn record_audio(report: AudioReport) {
    if let Ok(mut last) = LAST_AUDIO.lock() {
        *last = Some(report);
    }
}

/// The newest audio report, or `None` before a video was opened in the preview.
pub fn last_audio() -> Option<AudioReport> {
    LAST_AUDIO.lock().ok().and_then(|last| last.clone())
}

/// A few plain lines for a support message: version, system and the audio state.
pub fn diagnostics_text(version: &str, os: &str, audio: Option<&AudioReport>) -> String {
    let audio = audio.map_or_else(|| "no video loaded".to_owned(), AudioReport::summary);
    format!("Video All-in-One {version}\nSystem: {os}\nSound: {audio}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaio_core::domain::audio_report::AudioReport;

    #[test]
    fn diagnostics_text_contains_version_os_and_audio_summary() {
        let audio = AudioReport {
            codec: Some("aac".into()),
            params: Some("48000 Hz stereo".into()),
            output: Some("coreaudio".into()),
            device: Some("auto".into()),
        };
        let text = diagnostics_text("0.4.0", "macos", Some(&audio));
        assert!(text.contains("0.4.0") && text.contains("macos"), "{text}");
        assert!(text.contains("aac") && text.contains("coreaudio"), "{text}");
    }

    #[test]
    fn diagnostics_text_without_a_loaded_video_says_no_video_loaded() {
        let text = diagnostics_text("0.4.0", "windows", None);
        assert!(text.contains("no video loaded"), "{text}");
    }

    #[test]
    fn the_recorded_audio_report_is_the_last_one() {
        record_audio(AudioReport {
            codec: Some("mp3".into()),
            ..AudioReport::default()
        });
        record_audio(AudioReport {
            codec: Some("aac".into()),
            ..AudioReport::default()
        });
        assert_eq!(last_audio().unwrap().codec.as_deref(), Some("aac"));
    }
}
