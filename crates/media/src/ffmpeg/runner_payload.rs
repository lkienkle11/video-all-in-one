use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use vaio_core::domain::export::{CutMode, ExportMode};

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
    /// Absolute output directory.
    pub out_dir: PathBuf,
    /// User-selected output name without an extension.
    pub stem: String,
}
impl ExportJobPayload {
    /// Encodes the payload for durable storage.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
    /// Decodes stored inputs without panicking on malformed JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}
