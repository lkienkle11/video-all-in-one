//! What the player knows about sound for the loaded video, and whether that is a fault.

use std::fmt::Write;

/// Codec identifiers safe to include in support text.
pub const KNOWN_AUDIO_CODECS: &[&str] = &[
    "aac",
    "aac_latm",
    "ac3",
    "alac",
    "dts",
    "eac3",
    "flac",
    "mp2",
    "mp3",
    "mp3float",
    "opus",
    "pcm_f32le",
    "pcm_s16be",
    "pcm_s16le",
    "pcm_s24le",
    "pcm_s32le",
    "truehd",
    "vorbis",
    "wmav2",
];

/// Player audio backends safe to include in support text.
const KNOWN_AUDIO_OUTPUTS: &[&str] = &[
    "alsa",
    "audiounit",
    "avfoundation",
    "coreaudio",
    "coreaudio_exclusive",
    "jack",
    "null",
    "opensles",
    "oss",
    "pipewire",
    "pulse",
    "sdl",
    "sndio",
    "wasapi",
];

/// What the player reported about the audio of the loaded video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioReport {
    /// The decoder in use, for example `aac`; `None` when no audio decoder started.
    pub codec: Option<String>,
    /// Sample rate and channel count, formatted as `48000 Hz 2` by the player.
    pub params: Option<String>,
    /// The audio output in use, for example `coreaudio` or `null`.
    pub output: Option<String>,
    /// The audio device in use, when the player names one.
    pub device: Option<String>,
}

/// Why sound cannot be heard although the video has an audio track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFault {
    /// No audio decoder started for the audio track.
    NoDecoder,
    /// A decoder started but no real audio output is open.
    NoOutput,
}

impl AudioReport {
    /// The fault in this report, if any. A video without an audio track is never a fault.
    /// `allow_null_output` accepts the silent `null` output, for checks that run without a speaker.
    pub fn fault(&self, has_audio_stream: bool, allow_null_output: bool) -> Option<AudioFault> {
        if !has_audio_stream {
            return None;
        }
        if self.codec.is_none() {
            return Some(AudioFault::NoDecoder);
        }
        match self.output.as_deref() {
            None => Some(AudioFault::NoOutput),
            Some("null") if !allow_null_output => Some(AudioFault::NoOutput),
            Some(_) => None,
        }
    }

    /// Whether the player uses its default device or an explicit device selection.
    pub fn device_selection(&self) -> Option<&'static str> {
        match self.device.as_deref()? {
            "" => None,
            "auto" => Some("auto"),
            _ => Some("explicit"),
        }
    }

    /// Appends only recognized identifiers, numeric audio parameters and device selection.
    pub fn write_support_text(&self, text: &mut String) {
        for (key, value, allowed) in [
            ("audio_decoder", self.codec.as_deref(), KNOWN_AUDIO_CODECS),
            ("audio_output", self.output.as_deref(), KNOWN_AUDIO_OUTPUTS),
        ] {
            if let Some(value) = value.filter(|value| allowed.contains(value)) {
                let _ = writeln!(text, "{key}: {value}");
            }
        }
        if let Some((rate, channels)) = self.params.as_deref().and_then(|p| p.split_once(" Hz ")) {
            if let Ok(rate @ 1..) = rate.parse::<u32>() {
                let _ = writeln!(text, "sample_rate_hz: {rate}");
            }
            if let Ok(channels @ 1..) = channels.parse::<u32>() {
                let _ = writeln!(text, "channels: {channels}");
            }
        }
        if let Some(selection) = self.device_selection() {
            let _ = writeln!(text, "device: {selection}");
        }
    }

    /// One line for the libmpv build check; every missing part reads `none`.
    pub fn summary(&self) -> String {
        let part = |value: &Option<String>| value.clone().unwrap_or_else(|| "none".to_owned());
        format!(
            "audio decoder: {}; format: {}; output: {}; device: {}",
            part(&self.codec),
            part(&self.params),
            part(&self.output),
            self.device_selection().unwrap_or("none")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(codec: Option<&str>, output: Option<&str>) -> AudioReport {
        AudioReport {
            codec: codec.map(str::to_owned),
            params: codec.map(|_| "48000 Hz stereo".to_owned()),
            output: output.map(str::to_owned),
            device: None,
        }
    }

    #[test]
    fn no_audio_stream_is_never_a_fault() {
        assert_eq!(report(None, None).fault(false, false), None);
    }

    #[test]
    fn audio_stream_without_codec_is_no_decoder() {
        assert_eq!(
            report(None, Some("coreaudio")).fault(true, false),
            Some(AudioFault::NoDecoder)
        );
    }

    #[test]
    fn codec_without_output_is_no_output() {
        assert_eq!(
            report(Some("aac"), None).fault(true, false),
            Some(AudioFault::NoOutput)
        );
    }

    #[test]
    fn null_output_is_a_fault_unless_allowed() {
        let null = report(Some("aac"), Some("null"));
        assert_eq!(null.fault(true, false), Some(AudioFault::NoOutput));
        assert_eq!(null.fault(true, true), None);
    }

    #[test]
    fn codec_params_and_real_output_is_no_fault() {
        assert_eq!(
            report(Some("aac"), Some("coreaudio")).fault(true, false),
            None
        );
    }

    #[test]
    fn summary_names_codec_output_and_device_and_never_panics_on_empty() {
        let full = AudioReport {
            codec: Some("aac".into()),
            params: Some("48000 Hz stereo".into()),
            output: Some("coreaudio".into()),
            device: Some("auto".into()),
        };
        let text = full.summary();
        assert!(text.contains("aac") && text.contains("coreaudio") && text.contains("auto"));
        assert!(!AudioReport::default().summary().is_empty());
    }

    #[test]
    fn support_text_keeps_avfoundation_audio_output() {
        let mut text = String::new();
        AudioReport {
            output: Some("avfoundation".into()),
            ..AudioReport::default()
        }
        .write_support_text(&mut text);
        assert_eq!(text, "audio_output: avfoundation\n");
    }
}
