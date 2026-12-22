use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use vaio_core::domain::export::{CutMode, ExportMode, OutputFormat};

#[derive(Serialize, Deserialize)]
#[serde(remote = "CutMode")]
enum CutModeJson {
    Fast,
    Precise,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "ExportMode")]
enum ExportModeJson {
    Separate,
    Merged,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "OutputFormat")]
enum OutputFormatJson {
    Source,
    Mp4,
    Wav,
}
mod option_format_json {
    use super::{OutputFormat, OutputFormatJson};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(
        value: &Option<OutputFormat>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Helper<'a>(#[serde(with = "OutputFormatJson")] &'a OutputFormat);
        value.as_ref().map(Helper).serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<OutputFormat>, D::Error> {
        #[derive(Deserialize)]
        struct Helper(#[serde(with = "OutputFormatJson")] OutputFormat);
        Option::<Helper>::deserialize(deserializer).map(|opt| opt.map(|h| h.0))
    }
}

/// Serializable inputs retained by the job store across restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportJobPayload {
    /// Absolute source path.
    pub source: PathBuf,
    /// Requested intervals in milliseconds, normalized before planning.
    pub segments: Vec<(u64, u64)>,
    /// Stream copy or precise re-encoding.
    #[serde(with = "CutModeJson")]
    pub cut: CutMode,
    /// Separate outputs or a concatenated output.
    #[serde(with = "ExportModeJson")]
    pub export: ExportMode,
    /// Selected output format; older stored jobs omit it and derive from `cut`.
    #[serde(default, with = "option_format_json")]
    pub format: Option<OutputFormat>,
    /// Absolute output directory.
    pub out_dir: PathBuf,
    /// User-selected output name without an extension.
    pub stem: String,
    /// Re-encodes every segment in the chosen format; older stored jobs omit it.
    #[serde(default)]
    pub force_reencode: bool,
}
impl ExportJobPayload {
    /// Returns the effective output format (`None` + Precise -> `Mp4`, `None` + Fast -> `Source`).
    pub fn output_format(&self) -> OutputFormat {
        self.format.unwrap_or(match self.cut {
            CutMode::Fast => OutputFormat::Source,
            CutMode::Precise => OutputFormat::Mp4,
        })
    }
    /// Encodes the payload for durable storage.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
    /// Decodes stored inputs without panicking on malformed JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_payload_keeps_its_format() {
        let precise_json = r#"{
            "source": "/tmp/in.mkv",
            "segments": [[0, 5000]],
            "cut": "Precise",
            "export": "Separate",
            "out_dir": "/tmp/out",
            "stem": "clip"
        }"#;
        let fast_json = r#"{
            "source": "/tmp/in.mkv",
            "segments": [[0, 5000]],
            "cut": "Fast",
            "export": "Merged",
            "out_dir": "/tmp/out",
            "stem": "clip"
        }"#;
        let precise = ExportJobPayload::from_json(precise_json).unwrap();
        let fast = ExportJobPayload::from_json(fast_json).unwrap();
        assert_eq!(precise.output_format(), OutputFormat::Mp4);
        assert_eq!(fast.output_format(), OutputFormat::Source);
        assert!(!precise.force_reencode && !fast.force_reencode);
    }
}
