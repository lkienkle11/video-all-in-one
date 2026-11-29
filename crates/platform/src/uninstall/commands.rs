//! The commands an uninstall runs, as plain data so each one can be tested without running it.
//!
//! Windows has no copy of the app to re-run (its folder is locked while it runs), so a short
//! PowerShell script waits for the app and then starts the NSIS uninstaller. Every value reaches
//! the script through the environment, never through the script text, so no path is ever
//! interpolated into a command line. macOS and Ubuntu re-run the app's own executable in helper
//! mode (see `finish`), which does the same checks in Rust.

use super::{checked_data_dir, GuardError};
use crate::{channel::Channel, paths::data_dir};
use std::{
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What the customer asked for in the confirmation window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UninstallRequest {
    /// Also delete the settings and job history of this app.
    pub remove_data: bool,
}

/// Why an uninstall could not start or finish.
#[derive(Debug, PartialEq, Eq)]
pub enum UninstallError {
    /// The data folder failed the guard; nothing was deleted.
    Guard(GuardError),
    /// The running program is not inside a macOS app bundle with a plain name.
    NotInBundle,
    /// The helper arguments are not valid.
    BadArguments(String),
    /// The app did not exit in time, so nothing was deleted.
    TimedOut,
    /// A process could not be started or failed.
    Io(String),
}

impl fmt::Display for UninstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UninstallError::Guard(error) => write!(f, "the data folder was not deleted: {error}"),
            UninstallError::NotInBundle => f.write_str("the app is not inside an app bundle"),
            UninstallError::BadArguments(message) => {
                write!(f, "invalid uninstall arguments: {message}")
            }
            UninstallError::TimedOut => f.write_str("the app did not exit in time"),
            UninstallError::Io(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for UninstallError {}

/// A program with its arguments and environment, not yet started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub envs: Vec<(OsString, OsString)>,
}

impl CommandSpec {
    fn new(program: impl Into<PathBuf>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            envs: Vec::new(),
        }
    }

    /// The process to start, with the environment applied.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        for (key, value) in &self.envs {
            command.env(key, value);
        }
        command
    }
}

const WINDOWS_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
Wait-Process -Id ([int]$env:VAIO_PID) -Timeout 60 -ErrorAction SilentlyContinue; \
if ($env:VAIO_DATA -ne '') { \
  $item = Get-Item -LiteralPath $env:VAIO_DATA -Force -ErrorAction SilentlyContinue; \
  if ($item -and $item.PSIsContainer -and -not ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $item.Name -eq $env:VAIO_DATA_NAME) { \
    Remove-Item -LiteralPath $env:VAIO_DATA -Recurse -Force } }; \
Start-Process -FilePath $env:VAIO_UNINSTALLER -ArgumentList '/S'";

/// The process that outlives the app and finishes the uninstall.
pub(crate) fn launch_spec(
    os: &str,
    exe: &Path,
    pid: u32,
    data: Option<&Path>,
    channel: Channel,
) -> CommandSpec {
    if os == "windows" {
        let mut spec = CommandSpec::new(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                WINDOWS_SCRIPT,
            ],
        );
        let uninstaller = exe.parent().unwrap_or(exe).join("uninstall.exe");
        let data_value = data
            .map(|path| path.as_os_str().to_owned())
            .unwrap_or_default();
        let name = data_dir(channel, Path::new("")).into_os_string();
        spec.envs = vec![
            ("VAIO_PID".into(), pid.to_string().into()),
            ("VAIO_DATA".into(), data_value),
            ("VAIO_DATA_NAME".into(), name),
            ("VAIO_UNINSTALLER".into(), uninstaller.into_os_string()),
        ];
        return spec;
    }
    let mut spec = CommandSpec::new(exe, &["--finish-uninstall"]);
    spec.args.push(pid.to_string().into());
    spec.args
        .push(data.map_or_else(|| OsString::from("-"), |path| path.as_os_str().to_owned()));
    spec
}

/// The command that removes the app itself, after the data folder was handled. Windows has none
/// here: its uninstaller is started by the launch script.
pub(crate) fn removal_spec(
    os: &str,
    exe: &Path,
    channel: Channel,
) -> Result<Option<CommandSpec>, UninstallError> {
    match os {
        "linux" => Ok(Some(CommandSpec::new(
            "pkexec",
            &["apt-get", "remove", "-y", channel.binary_name()],
        ))),
        "macos" => {
            let bundle = bundle_of(exe)?;
            let script = format!(
                "tell application \"Finder\" to delete POSIX file \"{}\"",
                bundle.display()
            );
            Ok(Some(CommandSpec::new(
                "/usr/bin/osascript",
                &["-e", &script],
            )))
        }
        _ => Ok(None),
    }
}

/// `X.app` for `X.app/Contents/MacOS/<exe>`; names with a quote or a backslash are refused,
/// because the path is written into an AppleScript string.
fn bundle_of(exe: &Path) -> Result<PathBuf, UninstallError> {
    let macos = exe.parent().ok_or(UninstallError::NotInBundle)?;
    let contents = macos.parent().ok_or(UninstallError::NotInBundle)?;
    let bundle = contents.parent().ok_or(UninstallError::NotInBundle)?;
    let plain = !bundle.to_string_lossy().contains(['"', '\\']);
    let shaped = macos.file_name() == Some("MacOS".as_ref())
        && contents.file_name() == Some("Contents".as_ref())
        && bundle.extension() == Some("app".as_ref());
    if plain && shaped {
        Ok(bundle.to_path_buf())
    } else {
        Err(UninstallError::NotInBundle)
    }
}

/// Checks everything that can be checked while the app is still open and returns the command
/// that starts the helper. A failure here keeps the app open with a message; once the app has
/// quit, a failure would be invisible.
pub(crate) fn prepare(
    request: &UninstallRequest,
    channel: Channel,
    base: &Path,
    os: &str,
    exe: &Path,
    pid: u32,
) -> Result<CommandSpec, UninstallError> {
    // The helper repeats these checks; this is the same check made early, so it can be reported.
    removal_spec(os, exe, channel)?;
    let data = if request.remove_data {
        let expected = data_dir(channel, base);
        match checked_data_dir(channel, base, &expected) {
            // The helper compares against the same unresolved path the guard expects, so the
            // resolved path is not sent (it differs when the base folder is behind a link).
            Ok(_) => Some(expected),
            Err(GuardError::Missing) => None,
            Err(error) => return Err(UninstallError::Guard(error)),
        }
    } else {
        None
    };
    Ok(launch_spec(os, exe, pid, data.as_deref(), channel))
}

/// Checks the data folder (when asked) and starts the helper that outlives this app. The caller
/// quits the app right after this returns `Ok`.
pub fn start(
    request: &UninstallRequest,
    channel: Channel,
    base: &Path,
) -> Result<(), UninstallError> {
    let exe = std::env::current_exe().map_err(|error| UninstallError::Io(error.to_string()))?;
    let spec = prepare(
        request,
        channel,
        base,
        std::env::consts::OS,
        &exe,
        std::process::id(),
    )?;
    let mut command = spec.command();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    command
        .spawn()
        .map_err(|error| UninstallError::Io(error.to_string()))?;
    Ok(())
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
    command.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
}

#[cfg(not(any(unix, windows)))]
fn detach(_command: &mut Command) {}
