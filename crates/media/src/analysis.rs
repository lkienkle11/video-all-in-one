//! Asynchronous local-source analysis through the media process runner.
use crate::{
    ffmpeg::FfmpegPaths,
    ffprobe::{self, ffprobe_args, parse_ffprobe_json},
    process_runner::{run, ProcessSpec, RunError, Stream},
};
use std::{fmt, path::Path};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::media::MediaInfo;
use vaio_core::domain::source_check::SourceError;

/// Failure to run FFprobe or interpret its bounded JSON output.
#[derive(Debug)]
pub enum AnalyzeError {
    Probe(ffprobe::AnalyzeError),
    Process(RunError),
    Failed,
    Source(SourceError),
}

impl fmt::Display for AnalyzeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe(error) => write!(f, "{error}"),
            Self::Process(error) => write!(f, "{error}"),
            Self::Failed => f.write_str("FFprobe could not analyze the source"),
            Self::Source(SourceError::NotFound) => f.write_str("the source file was not found"),
            Self::Source(SourceError::NotAFile) => f.write_str("the source is not a file"),
            Self::Source(SourceError::Unreadable) => f.write_str("the source file cannot be read"),
            Self::Source(_) => f.write_str("the source is not a video"),
        }
    }
}
impl std::error::Error for AnalyzeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Probe(error) => Some(error),
            Self::Process(error) => Some(error),
            Self::Failed | Self::Source(_) => None,
        }
    }
}

/// Checks that the path is an existing, readable file.
pub fn check_source(path: &Path) -> Result<(), SourceError> {
    let metadata = std::fs::metadata(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => SourceError::NotFound,
        _ => SourceError::Unreadable,
    })?;
    if !metadata.is_file() {
        return Err(SourceError::NotAFile);
    }
    std::fs::File::open(path)
        .map(|_| ())
        .map_err(|_| SourceError::Unreadable)
}

/// Analyzes an absolute local path on a caller-owned Tokio runtime.
pub async fn analyze_source(
    path: &Path,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<MediaInfo, AnalyzeError> {
    check_source(path).map_err(AnalyzeError::Source)?;
    let args = ffprobe_args(path).map_err(AnalyzeError::Probe)?;
    let mut json = String::new();
    let mut diagnostics = false;
    let exit = run(
        ProcessSpec {
            program: tools.ffprobe.clone(),
            args,
            cwd: None,
        },
        |stream, line| match stream {
            Stream::Stderr => diagnostics = true,
            Stream::Stdout if json.len() <= 1_048_576 => {
                json.push_str(line);
                json.push('\n');
            }
            Stream::Stdout => {}
        },
        cancel,
    )
    .await
    .map_err(AnalyzeError::Process)?;
    if exit.code != Some(0) || diagnostics || json.len() > 1_048_576 {
        return Err(AnalyzeError::Failed);
    }
    parse_ffprobe_json(&json).map_err(AnalyzeError::Probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_source_is_reported_before_ffprobe() {
        // The FFprobe path does not exist, so reaching FFprobe would give a Process error.
        let tools = FfmpegPaths {
            ffmpeg: "/nonexistent/ffmpeg".into(),
            ffprobe: "/nonexistent/ffprobe".into(),
        };
        let path = std::env::temp_dir().join(format!("vaio-missing-{}.mp4", std::process::id()));
        let result = analyze_source(&path, &tools, CancellationToken::new()).await;
        assert!(
            matches!(result, Err(AnalyzeError::Source(SourceError::NotFound))),
            "{result:?}"
        );
    }
}
