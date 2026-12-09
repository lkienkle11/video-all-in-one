use super::*;
use crate::package::Channel;
use std::path::Path;

fn at(script: &str, needle: &str) -> usize {
    script
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` is missing from:\n{script}"))
}

#[test]
fn tool_dlls_go_to_bin_only_and_libmpv_is_not_duplicated_there() {
    let script = installer_script(
        Channel::Production,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &[
            "video-all-in-one.exe".into(),
            "libmpv-2.dll".into(),
            "bin\\avcodec-62.dll".into(),
            "third-party\\SOURCES.txt".into(),
        ],
        Path::new("icon.ico"),
    )
    .unwrap();
    let install = &script[..at(&script, "Section \"Uninstall\"")];
    assert!(install.contains("File \"stage\\bin\\avcodec-62.dll\""));
    assert!(install.contains("FileWrite $R2 \"bin\\avcodec-62.dll$\\r$\\n\""));
    assert!(!install.contains("FileWrite $R2 \"bin\\libmpv-2.dll"));
    assert!(script.contains("Delete \"$INSTDIR\\bin\\avcodec-62.dll\""));
    assert!(!script.contains("Delete \"$INSTDIR\\bin\\libmpv-2.dll\""));
}

/// Splits a script line into words, keeping a quoted text as one word.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut current, mut quote) = (Vec::new(), String::new(), None::<char>);
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' || c == '`' => quote = Some(c),
            None if c.is_whitespace() => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            None => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// makensis refuses a jump to a label that is not in the same function or section, and the only
/// other check of the script is a real Windows build, so every jump target is checked here.
#[test]
fn every_jump_target_exists_in_its_own_function_or_section() {
    let script = installer_script(
        Channel::Production,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &[
            "video-all-in-one.exe".into(),
            "libmpv-2.dll".into(),
            "bin\\avcodec-62.dll".into(),
            "third-party\\SOURCES.txt".into(),
        ],
        Path::new("icon.ico"),
    )
    .unwrap();
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in script.lines() {
        let head = line.trim_start();
        if head.starts_with("Function ") || head.starts_with("Section") {
            blocks.push(Vec::new());
        }
        if let Some(block) = blocks.last_mut() {
            block.push(line);
        }
    }
    assert!(blocks.len() >= 3);
    for block in &blocks {
        let labels: Vec<String> = block
            .iter()
            .filter_map(|l| l.trim().strip_suffix(':').map(str::to_owned))
            .collect();
        for line in block {
            let w = words(line);
            let targets: Vec<&String> = match w.first().map(String::as_str) {
                Some("Goto") => w.iter().skip(1).collect(),
                Some("IfErrors" | "IfSilent") => w.iter().skip(1).collect(),
                Some("StrCmp" | "StrCmpS" | "IntCmp") => w.iter().skip(3).collect(),
                Some("IfFileExists") => w.iter().skip(2).collect(),
                _ => Vec::new(),
            };
            for target in targets {
                let relative = target.starts_with('+') || target.starts_with('-');
                if relative || target == "0" || target.starts_with('$') {
                    continue;
                }
                assert!(
                    labels.contains(target),
                    "`{line}` jumps to `{target}`, which is not a label of {}",
                    block[0]
                );
            }
        }
    }
}

/// A restore with no error must not set the "restore failed" flag. `IfErrors 0 +N` skips N-1
/// instructions when there is no error; with two lines to skip it must be `+3`, otherwise it lands
/// on the second line and every restored file looks like a failure (the backup then stays and
/// blocks the next update).
#[test]
fn a_restore_without_error_skips_both_failure_lines() {
    let script = installer_script(
        Channel::Production,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &[
            "video-all-in-one.exe".into(),
            "libmpv-2.dll".into(),
            "third-party\\SOURCES.txt".into(),
        ],
        Path::new("icon.ico"),
    )
    .unwrap();
    let failure = &script[at(&script, "Function .onInstFailed")..];
    let lines: Vec<&str> = failure.lines().map(str::trim).collect();
    let note = lines
        .iter()
        .position(|l| l.contains("restoring $R3 also failed"))
        .expect("the per-file restore failure line");
    let guard = lines[note - 1];
    let jump: usize = guard
        .strip_prefix("IfErrors 0 +")
        .unwrap_or_else(|| panic!("unexpected guard {guard:?}"))
        .parse()
        .unwrap();
    let landing = lines[note - 1 + jump];
    assert!(
        !landing.starts_with("StrCpy $UpdateRestoreFailed 1")
            && !landing.starts_with("StrCpy $UpdateFailure"),
        "no error must skip both failure lines, but lands on {landing:?}"
    );
}

#[test]
fn the_development_installer_compresses_fast_and_the_production_one_small() {
    let script = |channel| {
        installer_script(
            channel,
            "1.2.3",
            Path::new("installer.exe"),
            Path::new("stage"),
            &["video-all-in-one.exe".into()],
            Path::new("icon.ico"),
        )
        .unwrap()
    };
    assert!(script(Channel::Production).contains("SetCompressor /SOLID lzma"));
    let development = script(Channel::Development);
    assert!(development.contains("SetCompressor zlib"), "{development}");
    assert!(!development.contains("lzma"), "{development}");
}

#[test]
fn nsis_script_carries_and_removes_license_and_source_notices() {
    let script = installer_script(
        Channel::Production,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &[
            "video-all-in-one.exe".into(),
            "third-party\\SOURCES.txt".into(),
            "third-party\\openh264-LICENSE".into(),
        ],
        Path::new("icon.ico"),
    )
    .unwrap();
    assert!(script.contains("SetOutPath \"$INSTDIR\\third-party\""));
    for name in ["SOURCES.txt", "openh264-LICENSE"] {
        assert!(script.contains(&format!("File \"stage\\third-party\\{name}\"")));
        assert!(script.contains(&format!("Delete \"$INSTDIR\\third-party\\{name}\"")));
    }
    assert!(script.contains("RMDir \"$INSTDIR\\third-party\""));
}

#[test]
fn script_writes_a_manifest_of_every_installed_file() {
    let script = super::tests::upgrade_script();
    let open = at(&script, "FileOpen $R2 \"$INSTDIR\\install-manifest.txt\" w");
    let install_end = at(&script, "Section \"Uninstall\"");
    assert!(open > at(&script, "File \"stage\\bin\\ffprobe.exe\"") && open < install_end);
    for name in [
        "video-all-in-one.exe",
        "libmpv-2.dll",
        "third-party\\SOURCES.txt",
        "bin\\ffmpeg.exe",
        "bin\\ffprobe.exe",
    ] {
        let write = at(&script, &format!("FileWrite $R2 \"{name}$\\r$\\n\""));
        assert!(write > open && write < install_end, "{name}");
    }
    assert!(!script.contains("FileWrite $R2 \"uninstall.exe"));
    assert!(!script.contains("FileWrite $R2 \"install-manifest.txt"));
}

#[test]
fn script_adds_a_start_menu_shortcut_and_an_uninstall_entry_for_the_current_user() {
    let script = super::tests::script();
    assert!(script.contains(
        "CreateShortcut \"$SMPROGRAMS\\Video All-in-One.lnk\" \"$INSTDIR\\video-all-in-one.exe\""
    ));
    assert!(script.contains("Delete \"$SMPROGRAMS\\Video All-in-One.lnk\""));
    let key = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\app.videoallinone";
    assert!(script.contains(&format!(
        "WriteRegStr HKCU \"{key}\" \"DisplayVersion\" \"0.1.0\""
    )));
    assert!(script.contains(&format!("DeleteRegKey HKCU \"{key}\"")));
    assert!(
        !script.contains("HKLM"),
        "a per-user install never writes machine-wide keys"
    );
}

#[test]
fn gpl_ffmpeg_exe_is_refused() {
    let dir = super::super::tests::ToolFixture::new();
    std::fs::write(
        dir.0.join("ffmpeg.exe"),
        b"\x00\x01\x02\xff--enable-gpl\x00\x09\x08",
    )
    .unwrap();
    let error = build(
        &dir.0,
        &dir.0.join("app"),
        &dir.0.join("out"),
        &super::super::Release::production("1.2.3", "windows-x86_64"),
        Some(&dir.0),
        None,
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("--enable-gpl"), "{error}");
}

pub(super) fn stage_fixture_without_an_icon() -> super::super::tests::ToolFixture {
    use super::super::{tests::ToolFixture, Release};
    let dir = ToolFixture::new();
    std::fs::write(dir.0.join("libmpv-2.dll"), b"fixture dll").unwrap();
    let out = dir.0.join("out");
    let error = build(
        &dir.0,
        &dir.0.join("app"),
        &out,
        &Release::production("1.2.3", "windows-x86_64"),
        Some(&dir.0),
        None,
        false,
    )
    .unwrap_err();
    // The intentionally absent icon stops the fixture build before invoking makensis.
    assert!(error.to_string().contains("icon.ico"), "{error:#}");
    dir
}
