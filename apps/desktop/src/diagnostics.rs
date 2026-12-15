//! The text a customer can copy and send to support, and the last audio state of the preview.

use std::{fmt::Write, sync::Mutex};
use vaio_core::domain::{
    audio_report::{AudioReport, KNOWN_AUDIO_CODECS},
    export::{CutMode, ExportMode, OutputFormat},
    job::{DurationEvidence, FailureKind, FailureStage},
};

pub struct Diagnostics<'a> {
    pub version: &'a str,
    pub os: &'a str,
    pub os_version: Option<String>,
    pub arch: &'a str,
    pub source: Option<SourceSummary>,
    pub audio: Option<&'a AudioReport>,
    pub failure: Option<LatestFailure>,
}

pub struct SourceSummary {
    pub container: String,
    pub duration_ms: u64,
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<(u32, u32)>,
    pub audio_codec: Option<String>,
    pub format: OutputFormat,
    pub cut: Option<CutMode>,
    pub export: ExportMode,
}

#[derive(Clone, Copy)]
pub struct LatestFailure {
    pub kind: FailureKind,
    pub stage: FailureStage,
    pub duration: Option<DurationEvidence>,
}

static LAST_AUDIO: Mutex<Option<AudioReport>> = Mutex::new(None);

const CONTAINERS: &[&str] = &[
    "avi", "asf", "flv", "matroska", "mkv", "mov", "mp4", "m4v", "mpeg", "mpegts", "ogg", "ogv",
    "webm", "wmv", "ts", "3gp", "mts", "m2ts", "vob",
];
const VIDEO_CODECS: &[&str] = &[
    "av1",
    "dvvideo",
    "ffv1",
    "flv1",
    "h263",
    "h264",
    "hevc",
    "mjpeg",
    "mpeg1video",
    "mpeg2video",
    "mpeg4",
    "msmpeg4v3",
    "prores",
    "theora",
    "vc1",
    "vp6",
    "vp6f",
    "vp8",
    "vp9",
    "vvc",
    "wmv1",
    "wmv2",
    "wmv3",
];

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

/// Formats the allowlisted fields for the support clipboard action.
pub fn diagnostics_text(d: &Diagnostics<'_>) -> String {
    let mut text = format!("Video All-in-One {}\nSystem: {}\n", d.version, d.os);
    if let Some(version) = d.os_version.as_deref().filter(|v| {
        v.len() <= 32
            && v.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    }) {
        let _ = writeln!(text, "OS version: {version}");
    }
    let _ = writeln!(text, "Architecture: {}", d.arch);
    if let Some(source) = &d.source {
        write_source(&mut text, source);
    }
    if let Some(audio) = d.audio {
        audio.write_support_text(&mut text);
    } else {
        text.push_str("Sound: no video loaded\n");
    }
    if let Some(failure) = d.failure {
        write_failure(&mut text, failure);
    }
    text
}

fn write_id(text: &mut String, key: &str, value: Option<&str>, allowed: &[&str]) {
    if let Some(value) = value.filter(|value| allowed.contains(value)) {
        let _ = writeln!(text, "{key}: {value}");
    }
}

fn write_source(text: &mut String, source: &SourceSummary) {
    let (vc, ac) = (source.video_codec.as_deref(), source.audio_codec.as_deref());
    write_id(text, "container", Some(&source.container), CONTAINERS);
    let _ = writeln!(text, "duration_ms: {}", source.duration_ms);
    write_id(text, "video_codec", vc, VIDEO_CODECS);
    if let (Some(width @ 1..), Some(height @ 1..)) = (source.width, source.height) {
        let _ = writeln!(text, "resolution: {width}x{height}");
    }
    if let Some((num @ 1.., den @ 1..)) = source.frame_rate {
        let _ = writeln!(text, "frame_rate: {:.2}", f64::from(num) / f64::from(den));
    }
    write_id(text, "audio_codec", ac, KNOWN_AUDIO_CODECS);
    let format = match source.format {
        OutputFormat::Source => "source",
        OutputFormat::Mp4 => "mp4",
        OutputFormat::Wav => "wav",
    };
    let _ = writeln!(text, "format: {format}");
    if let Some(cut) = source.cut.filter(|_| source.format != OutputFormat::Wav) {
        let mode = match cut {
            CutMode::Fast => "fast",
            CutMode::Precise => "precise",
        };
        let _ = writeln!(text, "mode: {mode}");
    }
    let output = match source.export {
        ExportMode::Separate => "separate",
        ExportMode::Merged => "merged",
    };
    let _ = writeln!(text, "output: {output}");
}

fn write_failure(text: &mut String, failure: LatestFailure) {
    let stage = match failure.stage {
        FailureStage::OutputPreparation => "output_preparation",
        FailureStage::SourceProbe => "source_probe",
        FailureStage::Planning => "planning",
        FailureStage::Execution => "execution",
        FailureStage::Verification => "verification",
        FailureStage::Finalization => "finalization",
        FailureStage::Unknown => "unknown",
    };
    let _ = writeln!(text, "stage: {stage}\nreason: {}", failure.kind.code());
    if let (FailureKind::DurationMismatch, Some(d)) = (failure.kind, failure.duration) {
        let _ = writeln!(
            text,
            "expected_ms: {}\nmeasured_ms: {}\nlower_ms: {}\nupper_ms: {}",
            d.expected_ms, d.measured_ms, d.lower_ms, d.upper_ms
        );
    }
}

pub(crate) fn os_version() -> Option<String> {
    use std::process::Command;
    match std::env::consts::OS {
        "macos" => {
            let out = Command::new("/usr/bin/sw_vers")
                .arg("-productVersion")
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        }
        "linux" => std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("VERSION_ID="))
            .map(|version| version.trim_matches(['"', '\'']).to_owned()),
        #[cfg(windows)]
        "windows" => {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let system = std::path::PathBuf::from(std::env::var_os("SystemRoot")?);
            let output = Command::new(system.join("System32/cmd.exe"))
                .args(["/D", "/C", "ver"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            let output = String::from_utf8_lossy(&output.stdout);
            let (_, version) = output.trim_end().strip_suffix(']')?.rsplit_once(' ')?;
            Some(version.to_owned())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support_input() -> Diagnostics<'static> {
        Diagnostics {
            version: "0.5.1",
            os: "macos",
            os_version: Some("15.4".into()),
            arch: "aarch64",
            source: None,
            audio: None,
            failure: None,
        }
    }

    fn source_summary() -> SourceSummary {
        SourceSummary {
            container: "mp4".into(),
            duration_ms: 45_000,
            video_codec: Some("h264".into()),
            width: Some(320),
            height: Some(240),
            frame_rate: Some((30000, 1001)),
            audio_codec: Some("aac".into()),
            format: OutputFormat::Source,
            cut: Some(CutMode::Fast),
            export: ExportMode::Separate,
        }
    }

    const EVIDENCE: DurationEvidence = DurationEvidence {
        expected_ms: 2000,
        measured_ms: 3400,
        lower_ms: 1860,
        upper_ms: 2140,
    };

    #[test]
    fn diagnostics_omits_duration_evidence_for_other_reasons() {
        let text = diagnostics_text(&Diagnostics {
            failure: Some(LatestFailure {
                kind: FailureKind::ProbeFailed,
                stage: FailureStage::SourceProbe,
                duration: Some(EVIDENCE),
            }),
            ..support_input()
        });
        assert!(text.contains("reason: probe_failed"), "{text}");
        assert!(!text.contains("_ms:"), "{text}");
    }

    #[test]
    fn diagnostics_without_source_omits_source_and_export_fields() {
        let text = diagnostics_text(&support_input());
        assert_eq!(
            text,
            "Video All-in-One 0.5.1\nSystem: macos\nOS version: 15.4\nArchitecture: aarch64\nSound: no video loaded\n"
        );
    }

    #[test]
    fn diagnostics_omits_unknown_codec_container_and_audio_output() {
        let audio = AudioReport {
            codec: Some("custom-decoder".into()),
            output: Some("custom-backend".into()),
            params: Some("/Users/x/secret.mp4".into()),
            device: Some("auto".into()),
        };
        let text = diagnostics_text(&Diagnostics {
            audio: Some(&audio),
            source: Some(SourceSummary {
                container: "private-container".into(),
                video_codec: Some("private-video-codec".into()),
                audio_codec: Some("private-audio-codec".into()),
                ..source_summary()
            }),
            ..support_input()
        });
        assert_eq!(
            text,
            concat!(
                "Video All-in-One 0.5.1\nSystem: macos\nOS version: 15.4\nArchitecture: aarch64\n",
                "duration_ms: 45000\nresolution: 320x240\nframe_rate: 29.97\n",
                "format: source\nmode: fast\noutput: separate\ndevice: auto\n",
            )
        );
    }

    #[test]
    fn diagnostics_reports_device_selection_without_its_name() {
        for (device, selection) in [("auto", "auto"), ("coreaudio/Kien-AirPods", "explicit")] {
            let audio = AudioReport {
                codec: Some("aac".into()),
                params: Some("48000 Hz 2".into()),
                output: Some("coreaudio".into()),
                device: Some(device.into()),
            };
            let text = diagnostics_text(&Diagnostics {
                audio: Some(&audio),
                ..support_input()
            });
            assert_eq!(
                text.lines().skip(4).collect::<Vec<_>>().join("\n"),
                format!("audio_decoder: aac\naudio_output: coreaudio\nsample_rate_hz: 48000\nchannels: 2\ndevice: {selection}")
            );
        }
    }

    #[test]
    fn support_text_lists_export_settings() {
        let text = diagnostics_text(&Diagnostics {
            source: Some(source_summary()),
            ..support_input()
        });
        assert!(
            text.contains(concat!(
                "container: mp4\nduration_ms: 45000\nvideo_codec: h264\nresolution: 320x240\n",
                "frame_rate: 29.97\naudio_codec: aac\nformat: source\nmode: fast\noutput: separate\n",
            )),
            "{text}"
        );
        let text = diagnostics_text(&Diagnostics {
            source: Some(SourceSummary {
                format: OutputFormat::Wav,
                cut: None,
                export: ExportMode::Merged,
                ..source_summary()
            }),
            ..support_input()
        });
        assert!(
            text.contains("format: wav") && text.contains("output: merged"),
            "{text}"
        );
        assert!(!text.contains("mode:"), "{text}");
    }

    #[test]
    fn diagnostics_text_contains_version_os_and_audio_summary() {
        let audio = AudioReport {
            codec: Some("aac".into()),
            params: Some("48000 Hz stereo".into()),
            output: Some("coreaudio".into()),
            device: Some("auto".into()),
        };
        let text = diagnostics_text(&Diagnostics {
            version: "0.4.0",
            audio: Some(&audio),
            ..support_input()
        });
        assert!(text.contains("0.4.0") && text.contains("macos"), "{text}");
        assert!(text.contains("aac") && text.contains("coreaudio"), "{text}");
    }

    #[test]
    fn diagnostics_text_without_a_loaded_video_says_no_video_loaded() {
        let text = diagnostics_text(&support_input());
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

    #[test]
    fn diagnostics_includes_flv1_adpcm_and_legacy_codecs() {
        let pairs =
            "flv1:adpcm_ms vp6f:wmapro msmpeg4v3:amr_nb flv1:amrnb vp6f:amrwb msmpeg4v3:pcm_mulaw";
        for pair in pairs.split(' ') {
            let (v, a) = pair.split_once(':').unwrap();
            let mut src = source_summary();
            (src.container, src.video_codec, src.audio_codec) =
                ("flv".into(), Some(v.into()), Some(a.into()));
            let text = diagnostics_text(&Diagnostics {
                source: Some(src),
                ..support_input()
            });
            assert!(
                text.contains(&format!("video_codec: {v}\n"))
                    && text.contains(&format!("audio_codec: {a}\n")),
                "{text}"
            );
        }
    }
}
