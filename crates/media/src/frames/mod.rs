//! Single preview frames extracted from a source with FFmpeg.
use crate::{
    ffmpeg::FfmpegPaths,
    process_runner::{run, ProcessSpec, RunError},
};
use std::{
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::time::TimeMs;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Failure to extract a frame.
#[derive(Debug)]
pub enum FrameError {
    /// The source has no video stream to take a frame from.
    NoVideo,
    /// The caller cancelled extraction.
    Cancelled,
    /// FFmpeg could not produce the frame.
    Failed,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoVideo => f.write_str("the source has no video"),
            Self::Cancelled => f.write_str("frame extraction was cancelled"),
            Self::Failed => f.write_str("FFmpeg could not extract a frame"),
        }
    }
}

impl std::error::Error for FrameError {}

struct TempFileGuard(Option<PathBuf>);

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().expect("temp file guard is active")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn temp_path(out: &Path) -> Result<PathBuf, FrameError> {
    let file_name = out.file_name().ok_or(FrameError::Failed)?;
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let mut name = file_name.to_os_string();
    name.push(format!(".{}.{seq}.tmp", std::process::id()));
    Ok(out.with_file_name(name))
}

fn format_time(at: TimeMs) -> String {
    format!("{}.{:03}", at.0 / 1000, at.0 % 1000)
}

fn is_no_video_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("matches no streams") || lower.contains("does not contain any stream")
}

/// Writes the frame at `at`, scaled to `width` pixels, to `out` as a PNG.
pub async fn extract_frame(
    source: &Path,
    at: TimeMs,
    width: u32,
    out: &Path,
    tools: &FfmpegPaths,
    cancel: CancellationToken,
) -> Result<(), FrameError> {
    if cancel.is_cancelled() {
        return Err(FrameError::Cancelled);
    }
    if width == 0 || source.as_os_str().is_empty() || out.as_os_str().is_empty() {
        return Err(FrameError::Failed);
    }
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|_| FrameError::Failed)?;
    }

    let mut temp = TempFileGuard::new(temp_path(out)?);
    let args: Vec<OsString> = vec![
        "-v".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
        "-ss".into(),
        format_time(at).into(),
        "-i".into(),
        source.as_os_str().to_os_string(),
        "-map".into(),
        "0:V:0".into(),
        "-frames:v".into(),
        "1".into(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        format!("scale={width}:-1").into(),
        "-f".into(),
        "image2".into(),
        "-c:v".into(),
        "png".into(),
        "-update".into(),
        "1".into(),
        temp.path().as_os_str().to_os_string(),
    ];

    let exit = run(
        ProcessSpec {
            program: tools.ffmpeg.clone(),
            args,
            cwd: None,
        },
        |_, _| {},
        cancel.clone(),
    )
    .await
    .map_err(|err| match err {
        RunError::Cancelled => FrameError::Cancelled,
        RunError::Spawn(_) | RunError::Io(_) => FrameError::Failed,
    })?;

    if cancel.is_cancelled() {
        return Err(FrameError::Cancelled);
    }
    if exit.code != Some(0) {
        return Err(if is_no_video_error(&exit.stderr_tail) {
            FrameError::NoVideo
        } else {
            FrameError::Failed
        });
    }
    let meta = std::fs::metadata(temp.path()).map_err(|_| FrameError::Failed)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(FrameError::Failed);
    }
    if cancel.is_cancelled() {
        return Err(FrameError::Cancelled);
    }
    std::fs::rename(temp.path(), out).map_err(|_| FrameError::Failed)?;
    temp.disarm();
    Ok(())
}
