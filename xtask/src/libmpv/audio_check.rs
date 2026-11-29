//! `cargo xtask libmpv check-audio`: proves that a packaged libmpv decodes audio, without a speaker.
//!
//! The check runs the `audio_check` example of `vaio-media` against the libmpv in `--dir`. The
//! example plays the fixture with the silent `null` audio output and prints one JSON line; `judge`
//! reads that line with the same verdict the app uses (`AudioReport::fault`).

use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;
use vaio_core::domain::audio_report::AudioReport;

/// Runs the example against the libmpv in `dir` and fails when the fixture's sound cannot be decoded.
pub(crate) fn run(dir: &Path, fixture: &Path) -> Result<()> {
    let variable = if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else if cfg!(windows) {
        "PATH"
    } else {
        "LD_LIBRARY_PATH"
    };
    let lib = if dir.join("lib").is_dir() {
        dir.join("lib")
    } else {
        dir.to_path_buf()
    };
    let mut paths = vec![lib];
    paths.extend(std::env::split_paths(
        &std::env::var_os(variable).unwrap_or_default(),
    ));
    let output = Command::new("cargo")
        .args([
            "run",
            "--quiet",
            "-p",
            "vaio-media",
            "--example",
            "audio_check",
            "--",
        ])
        .arg(fixture)
        .env(variable, std::env::join_paths(paths)?)
        .output()
        .context("starting cargo to run the audio_check example")?;
    if !output.status.success() {
        bail!(
            "the audio check could not play the fixture: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .rev()
        .find(|line| line.starts_with('{'))
        .unwrap_or("");
    judge(line).map_err(|message| anyhow::anyhow!(message))?;
    println!("libmpv in {} decodes audio: {line}", dir.display());
    Ok(())
}

/// Judges the one-line JSON report of the example.
pub(crate) fn judge(report_json: &str) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(report_json)
        .map_err(|error| format!("the audio check report is not valid: {error}"))?;
    let text = |name: &str| value.get(name).and_then(|v| v.as_str()).map(str::to_owned);
    let has_audio = value
        .get("has_audio")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !has_audio {
        return Err("the fixture has no audio track, so nothing was checked".to_owned());
    }
    let report = AudioReport {
        codec: text("codec"),
        params: text("params"),
        output: text("output"),
        device: text("device"),
    };
    match report.fault(true, true) {
        None => Ok(()),
        Some(fault) => Err(format!(
            "this libmpv cannot play the audio of the fixture ({fault:?}): no audio decoder or output started; {}",
            report.summary()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::judge;

    #[test]
    fn report_without_a_codec_fails_with_the_decoder_named_missing() {
        let error =
            judge(r#"{"has_audio":true,"codec":null,"params":null,"output":"null","device":null}"#)
                .unwrap_err();
        assert!(error.contains("decoder"), "{error}");
    }

    #[test]
    fn report_with_codec_and_null_output_passes() {
        judge(r#"{"has_audio":true,"codec":"aac","params":"48000 Hz mono","output":"null","device":"auto"}"#)
            .unwrap();
    }

    #[test]
    fn malformed_report_fails_with_a_clear_message() {
        let error = judge("not json").unwrap_err();
        assert!(error.contains("report"), "{error}");
    }

    #[test]
    fn a_fixture_without_an_audio_track_fails_the_check() {
        let error =
            judge(r#"{"has_audio":false,"codec":null,"params":null,"output":null,"device":null}"#)
                .unwrap_err();
        assert!(error.contains("audio track"), "{error}");
    }
}
