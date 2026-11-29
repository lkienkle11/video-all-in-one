#[cfg(unix)]
use super::checked_data_dir;
use super::commands::*;
use crate::channel::Channel;
#[cfg(unix)]
use crate::paths::data_dir;
#[cfg(unix)]
use std::path::PathBuf;
use std::{ffi::OsString, path::Path};

fn args(spec: &CommandSpec) -> Vec<String> {
    spec.args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}
fn env<'a>(spec: &'a CommandSpec, name: &str) -> Option<&'a OsString> {
    spec.envs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

#[test]
fn windows_launch_uses_powershell_with_values_in_the_environment() {
    let exe = Path::new(r"C:\Users\A\AppData\Local\Programs\Video All-in-One\video-all-in-one.exe");
    let data = Path::new(r"C:\Users\A\AppData\Roaming\app.videoallinone");
    let spec = launch_spec("windows", exe, 1234, Some(data), Channel::Production);
    assert_eq!(spec.program, Path::new("powershell.exe"));
    let joined = args(&spec).join(" ");
    assert!(
        joined.contains("-Command") && joined.contains("-NoProfile"),
        "{joined}"
    );
    assert!(
        !joined.contains("1234") && !joined.contains("AppData"),
        "{joined}"
    );
    assert_eq!(env(&spec, "VAIO_PID").unwrap(), "1234");
    assert_eq!(env(&spec, "VAIO_DATA").unwrap(), data.as_os_str());
    assert_eq!(env(&spec, "VAIO_DATA_NAME").unwrap(), "app.videoallinone");
    assert_eq!(
        env(&spec, "VAIO_UNINSTALLER").unwrap(),
        exe.parent().unwrap().join("uninstall.exe").as_os_str()
    );
}

#[test]
fn windows_launch_without_data_leaves_the_data_value_empty() {
    let exe = Path::new(r"C:\App\video-all-in-one.exe");
    let spec = launch_spec("windows", exe, 7, None, Channel::Production);
    assert_eq!(env(&spec, "VAIO_DATA").unwrap(), "");
}

#[test]
fn unix_launch_reruns_the_executable_with_the_pid_and_the_data_folder() {
    let exe = Path::new("/opt/app/bin/video-all-in-one");
    let data = Path::new("/home/a/.local/share/app.videoallinone");
    let spec = launch_spec("linux", exe, 1234, Some(data), Channel::Production);
    assert_eq!(spec.program, exe);
    assert_eq!(
        args(&spec),
        [
            "--finish-uninstall",
            "1234",
            "/home/a/.local/share/app.videoallinone"
        ]
    );
    let none = launch_spec("macos", exe, 9, None, Channel::Production);
    assert_eq!(args(&none), ["--finish-uninstall", "9", "-"]);
}

#[test]
fn ubuntu_removal_uses_pkexec_apt_get_remove_of_the_package_name() {
    let exe = Path::new("/usr/bin/video-all-in-one");
    let production = removal_spec("linux", exe, Channel::Production)
        .unwrap()
        .unwrap();
    assert_eq!(production.program, Path::new("pkexec"));
    assert_eq!(
        args(&production),
        ["apt-get", "remove", "-y", "video-all-in-one"]
    );
    let dev = removal_spec("linux", exe, Channel::Development)
        .unwrap()
        .unwrap();
    assert_eq!(args(&dev).last().unwrap(), "video-all-in-one-dev");
}

#[test]
fn macos_removal_moves_the_bundle_to_the_trash() {
    let exe = Path::new("/Applications/Video All-in-One.app/Contents/MacOS/video-all-in-one");
    let spec = removal_spec("macos", exe, Channel::Production)
        .unwrap()
        .unwrap();
    assert_eq!(spec.program, Path::new("/usr/bin/osascript"));
    let script = args(&spec).join(" ");
    assert!(
        script.contains("Finder") && script.contains("delete"),
        "{script}"
    );
    assert!(
        script.contains(r#"POSIX file "/Applications/Video All-in-One.app""#),
        "{script}"
    );
}

#[test]
fn macos_removal_refuses_a_path_outside_an_app_bundle_or_with_a_quote() {
    let loose = Path::new("/usr/local/bin/video-all-in-one");
    assert!(matches!(
        removal_spec("macos", loose, Channel::Production),
        Err(UninstallError::NotInBundle)
    ));
    let quoted = Path::new("/Applications/Bad\"Name.app/Contents/MacOS/x");
    assert!(matches!(
        removal_spec("macos", quoted, Channel::Production),
        Err(UninstallError::NotInBundle)
    ));
}

#[test]
fn windows_has_no_removal_step_because_the_installer_does_it() {
    let exe = Path::new(r"C:\App\video-all-in-one.exe");
    assert!(removal_spec("windows", exe, Channel::Production)
        .unwrap()
        .is_none());
}

#[cfg(unix)]
#[test]
fn the_data_path_sent_to_the_helper_passes_the_helpers_own_check() {
    // The base folder is reached through a link, as /home or XDG_DATA_HOME may be.
    let root = std::env::temp_dir().join(format!("vaio-prepare-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let real = root.join("real");
    std::fs::create_dir_all(&real).unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let data = data_dir(Channel::Production, &link);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("jobs.db"), b"x").unwrap();
    let exe = Path::new("/usr/bin/video-all-in-one");
    let spec = prepare(
        &UninstallRequest { remove_data: true },
        Channel::Production,
        &link,
        "linux",
        exe,
        5,
    )
    .unwrap();
    let sent = PathBuf::from(spec.args.last().unwrap());
    let checked = checked_data_dir(Channel::Production, &link, &sent);
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        checked.is_ok(),
        "the helper would refuse {sent:?}: {checked:?}"
    );
}

#[test]
fn a_program_outside_an_app_bundle_is_refused_before_the_app_quits() {
    let exe = Path::new("/Users/a/target/debug/video-all-in-one");
    let result = prepare(
        &UninstallRequest { remove_data: false },
        Channel::Production,
        Path::new("/nonexistent-base"),
        "macos",
        exe,
        5,
    );
    assert_eq!(result.unwrap_err(), UninstallError::NotInBundle);
}
