use super::{check_changelog, package_file_name, platform_key, update_extension, Release, Target};
use crate::release::changelog::VIETNAMESE_TITLE;
use crate::release::latest_json::match_artifact;
use vaio_platform::channel::Channel;

const PRODUCTION: Channel = Channel::Production;
const DEV: Channel = Channel::Development;

fn release(channel: Channel, key: &str) -> Release<'_> {
    Release {
        channel,
        version: "1.2.3",
        key,
    }
}

#[test]
fn tools_reach_frameworks_and_library_dependencies_stay_loader_relative() {
    use super::macos_libs::install_name_args;
    use std::path::Path;
    let tool = install_name_args(
        None,
        &["@rpath/libavcodec.dylib".into()],
        Path::new("App.app/Contents/Resources/bin/ffmpeg"),
    );
    assert!(tool
        .windows(2)
        .any(|args| args == ["-add_rpath", "@loader_path/../../Frameworks"]));
    assert!(tool.iter().any(|arg| arg == "@rpath/libavcodec.dylib"));
    let library = install_name_args(
        Some("libavcodec.dylib"),
        &["@rpath/libavutil.dylib".into()],
        Path::new("App.app/Contents/Frameworks/libavcodec.dylib"),
    );
    assert!(library
        .iter()
        .any(|arg| arg == "@loader_path/libavutil.dylib"));
}

pub(super) struct ToolFixture(pub std::path::PathBuf);

impl ToolFixture {
    pub(super) fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "vaio-package-tools-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(path.join("bin")).unwrap();
        std::fs::create_dir_all(path.join("LICENSES")).unwrap();
        std::fs::write(path.join("LICENSES/SOURCES.txt"), b"fixture sources").unwrap();
        for name in ["ffmpeg", "ffprobe", "ffmpeg.exe", "ffprobe.exe", "app"] {
            std::fs::write(path.join(name), b"fixture tool").unwrap();
        }
        for name in ["ffmpeg", "ffprobe"] {
            std::fs::write(path.join("bin").join(name), b"fixture tool").unwrap();
        }
        let phosphor = path.join("apps/desktop/assets/icons/phosphor");
        std::fs::create_dir_all(&phosphor).unwrap();
        std::fs::write(path.join("THIRD_PARTY.md"), b"fixture notices").unwrap();
        std::fs::write(phosphor.join("LICENSE"), b"fixture MIT licence").unwrap();
        Self(path)
    }
}

impl Drop for ToolFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn assert_phosphor_notices(dir: &std::path::Path) {
    for (name, contents) in [
        ("THIRD_PARTY.md", b"fixture notices".as_slice()),
        ("phosphor-LICENSE", b"fixture MIT licence".as_slice()),
    ] {
        let file = dir.join(name);
        assert_eq!(
            std::fs::read(&file)
                .unwrap_or_else(|error| panic!("missing {}: {error}", file.display())),
            contents
        );
    }
}

#[test]
fn deb_control_has_no_ffmpeg_recommendation() {
    let text = super::deb::control_file(PRODUCTION, "1.2.3", 42, &["libc6".into()]);
    assert!(
        !text.lines().any(|line| line.starts_with("Recommends:")),
        "{text}"
    );
}

#[test]
fn deb_lists_the_bundled_tools() {
    let dir = ToolFixture::new();
    let _ = super::deb::build(
        &dir.0,
        &dir.0.join("app"),
        &dir.0.join("out"),
        &release(PRODUCTION, "linux-x86_64"),
        &super::deb::Bundle {
            libmpv_dir: &dir.0,
            allow_gpl: false,
        },
    );
    for name in ["ffmpeg", "ffprobe"] {
        let path = dir
            .0
            .join("out/stage-deb/video-all-in-one_1.2.3_amd64/usr/lib/video-all-in-one/bin")
            .join(name);
        assert!(path.is_file(), "missing {}", path.display());
        assert_eq!(std::fs::read(path).unwrap(), b"fixture tool");
    }
}

#[test]
fn nsis_script_installs_bin_tools() {
    use std::path::Path;
    let script = super::nsis::installer_script(
        PRODUCTION,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &["video-all-in-one.exe".into(), "libmpv-2.dll".into()],
        Path::new("icon.ico"),
    )
    .unwrap();
    assert!(script.contains("SetOutPath \"$INSTDIR\\bin\""), "{script}");
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        assert!(
            script.contains(&format!("File \"stage\\bin\\{name}\"")),
            "{script}"
        );
        assert!(
            script.contains(&format!("Delete \"$INSTDIR\\bin\\{name}\"")),
            "{script}"
        );
    }
    assert!(script.contains("RMDir \"$INSTDIR\\bin\""));
    // The libmpv DLL stays beside the app only; the tools bring their own DLLs into bin.
    assert!(!script.contains("Delete \"$INSTDIR\\bin\\libmpv-2.dll\""));
    assert!(!script.contains("RMDir /r"));
}

#[test]
fn package_names_follow_version_and_target() {
    assert_eq!(
        package_file_name(PRODUCTION, "0.1.0", "macos-aarch64", "zip"),
        "video-all-in-one-0.1.0-macos-aarch64.zip"
    );
    assert_eq!(
        package_file_name(PRODUCTION, "0.1.0", "macos-aarch64", "dmg"),
        "video-all-in-one-0.1.0-macos-aarch64.dmg"
    );
    assert_eq!(
        platform_key(Target::Macos, "aarch64").unwrap(),
        "macos-aarch64"
    );
    assert_eq!(
        platform_key(Target::Macos, "x86_64").unwrap(),
        "macos-x86_64"
    );
    assert_eq!(
        platform_key(Target::Windows, "x86_64").unwrap(),
        "windows-x86_64"
    );
    assert_eq!(
        platform_key(Target::Ubuntu, "x86_64").unwrap(),
        "linux-x86_64"
    );
    assert!(platform_key(Target::Windows, "aarch64").is_err());
    assert!(platform_key(Target::Ubuntu, "aarch64").is_err());
    assert_eq!(update_extension("macos-x86_64").unwrap(), "zip");
    assert_eq!(update_extension("windows-x86_64").unwrap(), "exe");
    assert_eq!(update_extension("linux-x86_64").unwrap(), "deb");
    assert!(update_extension("plan9-mips").is_err());
}

#[test]
fn update_artifact_names_are_the_names_latest_json_looks_for() {
    for key in [
        "macos-aarch64",
        "macos-x86_64",
        "windows-x86_64",
        "linux-x86_64",
    ] {
        let name = package_file_name(PRODUCTION, "1.2.3", key, update_extension(key).unwrap());
        assert_eq!(match_artifact(&name), Some((key, "1.2.3")), "{name}");
    }
    // The macOS disk image is a download for people, never an update artifact.
    let dmg = package_file_name(PRODUCTION, "1.2.3", "macos-aarch64", "dmg");
    assert_eq!(match_artifact(&dmg), None);
}

#[test]
fn changelog_section_for_version_has_both_languages() {
    let text = format!(
        "# Changelog\n\n## 0.1.0\n\n### English\n\n- First release\n\n### {VIETNAMESE_TITLE}\n\n- Ban dau\n\n## 0.0.9\n\nold\n"
    );
    let notes = check_changelog(&text, "0.1.0").unwrap();
    assert_eq!(notes.english, "- First release");
    assert_eq!(notes.vietnamese, "- Ban dau");

    let no_vietnamese = "## 0.1.0\n\n### English\n\n- First release\n";
    let message = format!("{:#}", check_changelog(no_vietnamese, "0.1.0").unwrap_err());
    assert!(message.contains(VIETNAMESE_TITLE), "{message}");

    let other_version = format!("## 0.2.0\n\n### English\n\nEn\n\n### {VIETNAMESE_TITLE}\n\nVi\n");
    assert!(check_changelog(&other_version, "0.1.0").is_err());
    assert!(
        check_changelog(&text, "0.1").is_err(),
        "a version must be X.Y.Z"
    );
}

#[test]
fn dev_artifact_names_carry_the_dev_suffix() {
    assert_eq!(
        package_file_name(DEV, "0.1.0", "macos-aarch64", "dmg"),
        "video-all-in-one-0.1.0-dev-macos-aarch64.dmg"
    );
    assert_eq!(
        package_file_name(DEV, "0.1.0", "windows-x86_64", "exe"),
        "video-all-in-one-0.1.0-dev-windows-x86_64.exe"
    );
    assert_eq!(
        package_file_name(DEV, "0.1.0", "linux-x86_64", "deb"),
        "video-all-in-one-0.1.0-dev-linux-x86_64.deb"
    );
    assert_eq!(
        package_file_name(PRODUCTION, "0.1.0", "linux-x86_64", "deb"),
        "video-all-in-one-0.1.0-linux-x86_64.deb"
    );
    for (key, ext) in crate::release::latest_json::PLATFORMS {
        let name = package_file_name(DEV, "0.1.0", key, ext);
        assert_eq!(
            match_artifact(&name),
            None,
            "{name} is not an update artifact"
        );
    }
}

#[test]
fn dev_package_uses_the_dev_identifier_name_and_icon() {
    use std::path::Path;
    let plist = super::macos::info_plist(DEV, "1.2.3", "13.0");
    for expected in [
        "<key>CFBundleIdentifier</key>\n\t<string>app.videoallinone.dev</string>",
        "<key>CFBundleExecutable</key>\n\t<string>video-all-in-one-dev</string>",
        "<key>CFBundleName</key>\n\t<string>Video All-in-One (Dev)</string>",
        "<key>CFBundleDisplayName</key>\n\t<string>Video All-in-One (Dev)</string>",
    ] {
        assert!(plist.contains(expected), "missing {expected:?} in\n{plist}");
    }

    let script = super::nsis::installer_script(
        DEV,
        "1.2.3",
        Path::new("installer.exe"),
        Path::new("stage"),
        &["video-all-in-one-dev.exe".into(), "libmpv-2.dll".into()],
        Path::new("icon.ico"),
    )
    .unwrap();
    for expected in [
        "Name \"Video All-in-One (Dev)\"",
        "InstallDir \"$LOCALAPPDATA\\Programs\\Video All-in-One (Dev)\"",
        "CreateShortcut \"$SMPROGRAMS\\Video All-in-One (Dev).lnk\" \"$INSTDIR\\video-all-in-one-dev.exe\"",
        "Uninstall\\app.videoallinone.dev\"",
        "Exec '\"$INSTDIR\\video-all-in-one-dev.exe\"'",
    ] {
        assert!(script.contains(expected), "missing {expected:?} in\n{script}");
    }
    assert!(
        !script.contains("Uninstall\\app.videoallinone\""),
        "{script}"
    );

    let control = super::deb::control_file(DEV, "1.2.3", 42, &["libc6".into()]);
    assert!(control
        .lines()
        .any(|l| l == "Package: video-all-in-one-dev"));
    let entry = super::deb::desktop_entry(DEV);
    for line in [
        "Name=Video All-in-One (Dev)",
        "Exec=/usr/bin/video-all-in-one-dev",
        "Icon=video-all-in-one-dev",
        "StartupWMClass=app.videoallinone.dev",
    ] {
        assert!(entry.lines().any(|l| l == line), "missing {line}\n{entry}");
    }
    assert_eq!(super::deb::lib_dir(DEV), "usr/lib/video-all-in-one-dev");
    assert_eq!(
        super::deb::run_path(DEV),
        "$ORIGIN/../lib/video-all-in-one-dev"
    );
    assert_eq!(
        super::deb::licenses_dir(DEV),
        "usr/share/doc/video-all-in-one-dev/third-party"
    );
    assert_eq!(
        super::deb::icon_path(DEV),
        "usr/share/icons/hicolor/512x512/apps/video-all-in-one-dev.png"
    );

    let icon = super::icon_path(Path::new("/repo"), DEV, "icon.png");
    assert_eq!(
        icon,
        Path::new("/repo/assets/icons/generated/development/icon.png")
    );
    let icon = super::icon_path(Path::new("/repo"), PRODUCTION, "icon.png");
    assert_eq!(
        icon,
        Path::new("/repo/assets/icons/generated/production/icon.png")
    );
}

#[test]
fn dev_packages_are_staged_apart_from_production_ones() {
    let dir = ToolFixture::new();
    let _ = super::deb::build(
        &dir.0,
        &dir.0.join("app"),
        &dir.0.join("out"),
        &release(DEV, "linux-x86_64"),
        &super::deb::Bundle {
            libmpv_dir: &dir.0,
            allow_gpl: false,
        },
    );
    let tool = dir.0.join(
        "out/stage-deb-dev/video-all-in-one-dev_1.2.3_amd64/usr/lib/video-all-in-one-dev/bin/ffmpeg",
    );
    assert!(tool.is_file(), "missing {}", tool.display());
    let _ = super::macos::build(
        &dir.0,
        &dir.0.join("app"),
        &dir.0.join("out"),
        &release(DEV, "macos-aarch64"),
        false,
        Some(&dir.0),
    );
    let tool = dir
        .0
        .join("out/stage-macos-dev/Video All-in-One (Dev).app/Contents/Resources/bin/ffmpeg");
    assert!(tool.is_file(), "missing {}", tool.display());
}

/// The release workflow runs on `v*`; the development pre-release tag must not start it again.
#[test]
fn dev_tag_does_not_match_the_release_trigger() {
    let workflow = include_str!("../../../.github/workflows/release.yml");
    let pattern = workflow
        .lines()
        .skip_while(|line| line.trim() != "tags:")
        .nth(1)
        .and_then(|line| line.trim().strip_prefix("- "))
        .map(|text| text.trim_matches('"'))
        .expect("release.yml has a tags: trigger");
    assert_eq!(pattern, "v*");
    let matches = |tag: &str| tag.starts_with(pattern.trim_end_matches('*'));
    assert!(matches("v1.2.3"));
    assert!(!matches("dev-v1.2.3"));
    assert!(
        workflow.contains("dev-v${VERSION}"),
        "the dev release must be tagged dev-v<version>"
    );
}

#[test]
fn desktop_entry_starts_the_executable_from_usr_bin() {
    let entry = super::deb::desktop_entry(PRODUCTION);
    assert!(entry.starts_with("[Desktop Entry]\n"));
    for line in [
        "Type=Application",
        "Name=Video All-in-One",
        "Exec=/usr/bin/video-all-in-one",
        "Terminal=false",
        "Icon=video-all-in-one",
        "Categories=AudioVideo;Video;",
    ] {
        assert!(entry.lines().any(|l| l == line), "missing {line}\n{entry}");
    }
}

#[test]
fn icon_is_installed_where_the_desktop_entry_finds_it_by_name() {
    assert_eq!(
        super::deb::icon_path(PRODUCTION),
        "usr/share/icons/hicolor/512x512/apps/video-all-in-one.png"
    );
}
