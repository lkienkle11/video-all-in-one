//! `--finish-uninstall <pid> <data-dir or ->`: waits for the app to exit, deletes the data
//! folder when asked (checked again by the guard) and removes the app.

use super::commands::{removal_spec, UninstallError};
use super::guard::checked_data_dir;
use crate::channel::Channel;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// How long the helper waits for the app to exit before it gives up and deletes nothing.
const EXIT_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FinishRequest {
    pub pid: u32,
    pub data: Option<PathBuf>,
}

/// Helper mode starts only when argument 0 is exactly the flag; the same text anywhere else
/// (a file name, a later argument) never triggers it.
pub(crate) fn parse(args: &[OsString]) -> Result<Option<FinishRequest>, UninstallError> {
    if args.first().and_then(|arg| arg.to_str()) != Some("--finish-uninstall") {
        return Ok(None);
    }
    let bad = |message: &str| UninstallError::BadArguments(message.to_owned());
    if args.len() != 3 {
        return Err(bad("expected --finish-uninstall <pid> <data-dir or ->"));
    }
    let pid = args[1]
        .to_str()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|pid| *pid > 0 && *pid != std::process::id())
        .ok_or_else(|| bad("invalid app PID"))?;
    let data = if args[2] == "-" {
        None
    } else {
        let path = PathBuf::from(&args[2]);
        if !path.is_absolute() {
            return Err(bad("the data folder must be an absolute path"));
        }
        Some(path)
    };
    Ok(Some(FinishRequest { pid, data }))
}

/// Waits until `alive` says the app has exited, then deletes the data folder. The guard runs
/// before the wait (refuse early) and again right before the delete.
pub(crate) fn delete_data_after_exit(
    channel: Channel,
    base: &Path,
    data: &Path,
    alive: &mut dyn FnMut() -> bool,
    poll: Duration,
    timeout: Duration,
) -> Result<(), UninstallError> {
    checked_data_dir(channel, base, data).map_err(UninstallError::Guard)?;
    wait_until_gone(alive, poll, timeout)?;
    let folder = checked_data_dir(channel, base, data).map_err(UninstallError::Guard)?;
    fs::remove_dir_all(folder).map_err(|error| UninstallError::Io(error.to_string()))
}

fn wait_until_gone(
    alive: &mut dyn FnMut() -> bool,
    poll: Duration,
    timeout: Duration,
) -> Result<(), UninstallError> {
    let start = Instant::now();
    while alive() {
        if start.elapsed() >= timeout {
            return Err(UninstallError::TimedOut);
        }
        thread::sleep(poll);
    }
    Ok(())
}

#[cfg(unix)]
fn pid_is_alive(pid: u32) -> bool {
    std::process::Command::new("/bin/sh")
        .args(["-c", "kill -0 \"$0\" 2>/dev/null"])
        .arg(pid.to_string())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(not(unix))]
fn pid_is_alive(_pid: u32) -> bool {
    false
}

/// Returns an exit code for helper mode, or `None` for normal startup. `base` is the folder that
/// holds the data folders (the application data directory of the operating system).
pub fn handle_finish_uninstall(
    args: impl IntoIterator<Item = OsString>,
    channel: Channel,
    base: Option<&Path>,
) -> Option<i32> {
    let request = match parse(&args.into_iter().collect::<Vec<_>>()) {
        Ok(None) => return None,
        Ok(Some(request)) => request,
        Err(error) => {
            eprintln!("{error}");
            return Some(1);
        }
    };
    match run(&request, channel, base) {
        Ok(()) => Some(0),
        Err(error) => {
            // The app has quit, so nobody reads stderr; leave a file the customer can send.
            record_failure(&std::env::temp_dir(), &error.to_string());
            eprintln!("{error}");
            Some(1)
        }
    }
}

/// Name of the file (in the temporary folder) that tells why an uninstall did not finish.
pub const FAILURE_LOG: &str = "video-all-in-one-uninstall.log";

/// Writes the reason an uninstall stopped after the app had quit. Best effort: a failure to write
/// the file changes nothing.
fn record_failure(dir: &Path, message: &str) {
    let _ = fs::write(dir.join(FAILURE_LOG), format!("{message}\n"));
}

fn run(
    request: &FinishRequest,
    channel: Channel,
    base: Option<&Path>,
) -> Result<(), UninstallError> {
    let mut alive = || pid_is_alive(request.pid);
    match (&request.data, base) {
        (Some(data), Some(base)) => {
            delete_data_after_exit(channel, base, data, &mut alive, POLL, EXIT_TIMEOUT)?
        }
        (Some(_), None) => {
            return Err(UninstallError::BadArguments(
                "no application data directory".into(),
            ))
        }
        (None, _) => wait_until_gone(&mut alive, POLL, EXIT_TIMEOUT)?,
    }
    let exe = std::env::current_exe().map_err(|error| UninstallError::Io(error.to_string()))?;
    if let Some(spec) = removal_spec(std::env::consts::OS, &exe, channel)? {
        let status = spec
            .command()
            .status()
            .map_err(|error| UninstallError::Io(error.to_string()))?;
        if !status.success() {
            return Err(UninstallError::Io(format!(
                "the removal step exited with {status}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{channel::Channel, paths::data_dir, uninstall::GuardError};
    use std::{cell::Cell, ffi::OsString, fs, path::PathBuf, time::Duration};

    fn os(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    fn base_with_data() -> (PathBuf, PathBuf) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = std::env::temp_dir().join(format!(
            "vaio-finish-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&base);
        let data = data_dir(Channel::Production, &base);
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("jobs.db"), b"x").unwrap();
        (base, data)
    }

    #[test]
    fn finish_uninstall_ignores_other_arguments() {
        assert_eq!(parse(&os(&["--apply-update", "a"])).unwrap(), None);
        assert_eq!(
            parse(&os(&["video.mp4", "--finish-uninstall", "1", "-"])).unwrap(),
            None
        );
        assert_eq!(parse(&[]).unwrap(), None);
    }

    #[test]
    fn parse_reads_the_pid_and_the_data_folder_or_a_dash() {
        // An absolute path on every system: the parser refuses a relative one.
        let folder = std::env::temp_dir().join("app.videoallinone");
        let argument = folder.to_string_lossy().into_owned();
        let with = parse(&os(&["--finish-uninstall", "4321", &argument]))
            .unwrap()
            .unwrap();
        assert_eq!((with.pid, with.data), (4321, Some(folder)));
        let without = parse(&os(&["--finish-uninstall", "4321", "-"]))
            .unwrap()
            .unwrap();
        assert_eq!(without.data, None);
    }

    #[test]
    fn parse_rejects_a_bad_pid_our_own_pid_and_a_missing_argument() {
        assert!(parse(&os(&["--finish-uninstall", "zero", "-"])).is_err());
        assert!(parse(&os(&["--finish-uninstall", "0", "-"])).is_err());
        let own = std::process::id().to_string();
        assert!(parse(&os(&["--finish-uninstall", &own, "-"])).is_err());
        assert!(parse(&os(&["--finish-uninstall", "5"])).is_err());
    }

    #[test]
    fn deleting_waits_for_the_pid_to_exit_first() {
        let (base, data) = base_with_data();
        let calls = Cell::new(0);
        let existed_while_alive = Cell::new(true);
        let result = delete_data_after_exit(
            Channel::Production,
            &base,
            &data,
            &mut || {
                calls.set(calls.get() + 1);
                existed_while_alive.set(existed_while_alive.get() && data.exists());
                calls.get() < 4
            },
            Duration::ZERO,
            Duration::from_secs(5),
        );
        assert!(result.is_ok(), "{result:?}");
        assert!(
            existed_while_alive.get(),
            "the folder must survive until the app exited"
        );
        assert_eq!(calls.get(), 4);
        assert!(!data.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_the_guard_rejects_is_never_deleted() {
        let (base, data) = base_with_data();
        let result = delete_data_after_exit(
            Channel::Production,
            &base,
            &base,
            &mut || false,
            Duration::ZERO,
            Duration::from_secs(5),
        );
        assert!(matches!(
            result,
            Err(crate::uninstall::UninstallError::Guard(
                GuardError::NotTheDataFolder
            ))
        ));
        assert!(data.join("jobs.db").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn an_app_that_never_exits_times_out_without_deleting() {
        let (base, data) = base_with_data();
        let result = delete_data_after_exit(
            Channel::Production,
            &base,
            &data,
            &mut || true,
            Duration::from_millis(1),
            Duration::from_millis(20),
        );
        assert!(result.is_err());
        assert!(data.join("jobs.db").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_failed_uninstall_leaves_a_file_with_the_reason() {
        let (dir, _) = base_with_data();
        record_failure(&dir, "the removal step exited with 1");
        let text = fs::read_to_string(dir.join(FAILURE_LOG)).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert!(text.contains("the removal step exited with 1"), "{text}");
    }
}
