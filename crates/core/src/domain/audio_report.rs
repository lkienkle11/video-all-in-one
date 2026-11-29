//! What the player knows about sound for the loaded video, and whether that is a fault.

/// What the player reported about the audio of the loaded video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioReport {
    /// The decoder in use, for example `aac`; `None` when no audio decoder started.
    pub codec: Option<String>,
    /// Sample rate and channel layout as the player describes them.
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

    /// One line for a support message; every missing part reads `none`.
    pub fn summary(&self) -> String {
        let part = |value: &Option<String>| value.clone().unwrap_or_else(|| "none".to_owned());
        format!(
            "audio decoder: {}; format: {}; output: {}; device: {}",
            part(&self.codec),
            part(&self.params),
            part(&self.output),
            part(&self.device)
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
}
