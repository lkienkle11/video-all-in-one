//! One running copy of the app per data folder.
//!
//! The first copy holds a lock on `instance.lock`; the system releases it when the process ends,
//! however it ends. It listens on the loopback interface and writes the port and a random token
//! to `instance.json`. A later copy reads that file, asks the first one to show itself and exits.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LOCK_FILE: &str = "instance.lock";
const INFO_FILE: &str = "instance.json";
/// The answer that tells a later copy its request was accepted.
const ACCEPTED: &str = "ok\n";
/// How long a later copy keeps asking, and trying the lock, before it gives up.
const WAIT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(50);
/// The longest one side waits for the other on an open connection.
const IO_TIMEOUT: Duration = Duration::from_secs(1);
/// No request or answer of this protocol comes near this size.
const MAX_MESSAGE: u64 = 8 * 1024;

/// What this process is after asking for the data folder.
pub enum Claim {
    /// No other copy runs: this one holds the lock.
    Primary(Instance),
    /// Another copy holds the lock: this one must exit.
    Secondary,
}

/// The held lock of the first copy. Dropping it releases the lock.
pub struct Instance {
    lock: File,
    directory: PathBuf,
}

/// The listening first copy. Keep it for as long as the app runs; dropping it stops the listener
/// and releases the lock.
pub struct Guard {
    stop: Arc<AtomicBool>,
    port: u16,
    listener: Option<JoinHandle<()>>,
    directory: PathBuf,
    // Declared last: the lock is released only after `drop` has removed `instance.json`.
    _lock: File,
}

/// Locks `<dir>/instance.lock`. When another process holds it, asks that process to show
/// itself and returns `Secondary`.
pub fn claim(dir: &Path) -> io::Result<Claim> {
    // Only Linux hands the right to take the focus from one process to another as a token.
    let activation = if cfg!(target_os = "linux") {
        std::env::var("XDG_ACTIVATION_TOKEN").ok()
    } else {
        None
    };
    claim_with(dir, WAIT, activation)
}

/// `claim` with the waiting time and the activation token given by the caller.
pub(crate) fn claim_with(
    dir: &Path,
    wait: Duration,
    activation: Option<String>,
) -> io::Result<Claim> {
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK_FILE))?;
    let deadline = Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        // A holder that never answers is still a running copy, so a second one must not start.
        if ask_to_show(dir, activation.as_deref()) || Instant::now() >= deadline {
            return Ok(Claim::Secondary);
        }
        thread::sleep(RETRY);
    }
    // What an earlier copy wrote points at a port that is no longer ours.
    match fs::remove_file(dir.join(INFO_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    Ok(Claim::Primary(Instance {
        lock,
        directory: dir.to_path_buf(),
    }))
}

impl Instance {
    /// Starts answering later copies. `on_show` runs on the listener thread for each accepted
    /// request and receives the caller's activation token, when it sent one.
    pub fn listen(self, on_show: impl Fn(Option<String>) + Send + 'static) -> io::Result<Guard> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let token = random_token()?;
        write_info(
            &self.directory,
            &serde_json::json!({ "port": port, "token": token, "pid": std::process::id() }),
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    match stream {
                        Ok(stream) => answer(stream, &token, &on_show),
                        // Do not spin when the system cannot accept, for example out of handles.
                        Err(_) => thread::sleep(RETRY),
                    }
                }
            })?;
        Ok(Guard {
            stop,
            port,
            listener: Some(thread),
            directory: self.directory,
            _lock: self.lock,
        })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The connection only wakes the listener so that it sees the flag.
        let woken = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok();
        if let Some(thread) = self.listener.take() {
            if woken {
                let _ = thread.join();
            }
        }
        let _ = fs::remove_file(self.directory.join(INFO_FILE));
    }
}

/// Reads one request and runs `on_show` when it carries the token of this listener.
fn answer(mut stream: TcpStream, token: &str, on_show: &impl Fn(Option<String>)) {
    let Some(request) = read_message(&mut stream) else {
        return;
    };
    if request["token"].as_str() != Some(token) {
        return;
    }
    // A caller that has gone away still asked for the window.
    let _ = stream.write_all(ACCEPTED.as_bytes());
    drop(stream);
    on_show(request["activation"].as_str().map(str::to_owned));
}

/// The one-line JSON request on `stream`. The time limit covers the whole line, so a caller that
/// sends it byte by byte cannot hold the listener.
fn read_message(stream: &mut TcpStream) -> Option<serde_json::Value> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut message = Vec::new();
    let mut chunk = [0; 512];
    while !message.contains(&b'\n') {
        let left = deadline.checked_duration_since(Instant::now())?;
        stream.set_read_timeout(Some(left.max(RETRY))).ok()?;
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 || (message.len() + read) as u64 > MAX_MESSAGE {
            return None;
        }
        message.extend_from_slice(&chunk[..read]);
    }
    serde_json::from_slice(&message).ok()
}

/// Asks the copy that wrote `instance.json` to show itself. `true` only when it accepted.
fn ask_to_show(dir: &Path, activation: Option<&str>) -> bool {
    try_ask(dir, activation).unwrap_or(false)
}

fn try_ask(dir: &Path, activation: Option<&str>) -> Option<bool> {
    let mut bytes = Vec::new();
    File::open(dir.join(INFO_FILE))
        .ok()?
        .take(MAX_MESSAGE)
        .read_to_end(&mut bytes)
        .ok()?;
    let info: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let port = u16::try_from(info["port"].as_u64()?).ok()?;
    let token = info["token"].as_str()?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, IO_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    // Before asking: the first copy may raise its window as soon as it reads the request.
    allow_foreground(u32::try_from(info["pid"].as_u64()?).ok()?);
    let request = serde_json::json!({ "token": token, "activation": activation });
    stream.write_all(format!("{request}\n").as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(stream.take(MAX_MESSAGE))
        .read_line(&mut answer)
        .ok()?;
    Some(answer == ACCEPTED)
}

/// Windows lets a process take the foreground only when the process that has that right passes
/// it on.
#[cfg(windows)]
fn allow_foreground(process: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    // SAFETY: the call takes a process id by value; a wrong or ended id only makes it fail.
    unsafe {
        AllowSetForegroundWindow(process);
    }
}

#[cfg(not(windows))]
fn allow_foreground(_process: u32) {}

fn random_token() -> io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Replaces `instance.json` as a whole, so a reader never sees half of it. On Unix only the
/// owner may read it; on Windows it inherits the access list of the user's data folder.
fn write_info(dir: &Path, info: &serde_json::Value) -> io::Result<()> {
    let temporary = dir.join(format!("{INFO_FILE}.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&temporary);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = options
        .open(&temporary)
        .and_then(|mut file| file.write_all(info.to_string().as_bytes()))
        .and_then(|()| fs::rename(&temporary, dir.join(INFO_FILE)));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
