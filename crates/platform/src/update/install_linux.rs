use std::{path::Path, process::Command};

/// `pkexec <this executable> --apply-deb <deb> <sha256>`: the root side re-hashes
/// its own private copy (see `steps::deb`), so no path is trusted after this point.
pub(super) fn installer_command(executable: &Path, deb: &Path, sha256: &[u8; 32]) -> Command {
    let mut command = Command::new("pkexec");
    command
        .arg(executable)
        .arg("--apply-deb")
        .arg(deb)
        .arg(super::steps::hex(sha256));
    command
}

/// Starts the updated app once this process has ended. Only one copy may run and this one holds
/// the lock until it ends: a copy started now would ask it to show itself and exit.
///
/// The returned shell waits for its standard input to close. The caller keeps the write end of
/// that pipe until it ends, so nothing has to be polled and no process id can be mistaken.
/// The app then starts without arguments, as a normal copy that claims the lock itself.
#[cfg(unix)]
pub(super) fn relaunch_after_exit(executable: &Path) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    Command::new("/bin/sh")
        // The path is an argument of the script, never part of its text.
        .args(["-c", r#"read -r _; exec "$1""#, "sh"])
        .arg(executable)
        .stdin(std::process::Stdio::piped())
        // Closing the terminal of the old app must not end the waiter.
        .process_group(0)
        .spawn()
}

#[cfg(target_os = "linux")]
pub(super) fn install(
    staged: &vaio_core::update::StagedFile,
) -> Result<super::InstallOutcome, vaio_core::update::UpdateError> {
    let path = staged.path.canonicalize().map_err(super::install_error)?;
    let executable = std::env::current_exe()
        .map_err(super::install_error)?
        .canonicalize()
        .map_err(super::install_error)?;
    match installer_command(&executable, &path, &staged.sha256).status() {
        Ok(status) if status.success() => {
            let _ = std::fs::remove_file(&path); // used successfully
            let waiter = relaunch_after_exit(&executable).map_err(super::install_error)?;
            // Never dropped: the pipe must stay open until this process ends.
            std::mem::forget(waiter);
            Ok(super::InstallOutcome::RestartScheduled)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            super::fallback::reveal(&path)
        }
        Err(error) => Err(super::install_error(error)),
        Ok(status) => Err(super::install_error(format!(
            "package installer exited with {status}"
        ))),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::relaunch_after_exit;
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

    // The running app holds the single-instance lock until it ends, so a copy started before that
    // only asks it to show itself and exits: after the update no app would be left.
    #[test]
    fn the_linux_relaunch_waits_until_the_running_app_has_ended() {
        let root = std::env::temp_dir().join(format!("vaio-relaunch-{}", std::process::id()));
        // A path the shell would break apart if it were part of the script text.
        let folder = root.join("new app; $(false)");
        fs::create_dir_all(&folder).unwrap();
        let executable = folder.join("video");
        let started = folder.join("started");
        fs::write(
            &executable,
            "#!/bin/sh\necho \"$#\" > \"${0%/*}/started\"\n",
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();

        let mut relaunch = relaunch_after_exit(&executable).unwrap();
        // The write end of this pipe closes when the running app ends.
        let running_app = relaunch.stdin.take().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(!started.exists(), "started while the old app still runs");

        drop(running_app);
        assert!(relaunch.wait().unwrap().success());
        // Started once, and as a normal start: no argument that could skip the single-instance check.
        assert_eq!(fs::read_to_string(&started).unwrap(), "0\n");
        fs::remove_dir_all(&root).unwrap();
    }
}
