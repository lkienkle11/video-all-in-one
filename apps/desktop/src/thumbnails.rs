//! Preview frames, extracted in the background and cached in `<data_dir>/cache/frames/`.
use gpui_kit::{Context, Task};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{runtime::Handle, sync::Semaphore};
use tokio_util::sync::CancellationToken;
use vaio_core::domain::time::TimeMs;
use vaio_media::{
    export_runner::ToolPathsCell,
    frames::{extract_frame, FrameError},
};

const MAX_CONCURRENT_EXTRACTIONS: usize = 2;

static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FrameKey {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
    at: TimeMs,
    width: u32,
}

impl FrameKey {
    fn from_source(source: &Path, at: TimeMs, width: u32) -> Option<Self> {
        let meta = std::fs::metadata(source).ok()?;
        Some(Self {
            path: source.to_path_buf(),
            modified: meta.modified().ok(),
            size: meta.len(),
            at,
            width,
        })
    }

    fn cache_filename(&self) -> String {
        let mut h = Hash128::new();
        h.write_path(&self.path);
        match self.modified {
            Some(time) => match time.duration_since(UNIX_EPOCH) {
                Ok(dur) => {
                    h.write_bytes(&[1]);
                    h.write_bytes(&dur.as_secs().to_le_bytes());
                    h.write_bytes(&dur.subsec_nanos().to_le_bytes());
                }
                Err(err) => {
                    let dur = err.duration();
                    h.write_bytes(&[2]);
                    h.write_bytes(&dur.as_secs().to_le_bytes());
                    h.write_bytes(&dur.subsec_nanos().to_le_bytes());
                }
            },
            None => h.write_bytes(&[0]),
        }
        h.write_bytes(&self.size.to_le_bytes());
        h.write_bytes(&self.at.0.to_le_bytes());
        h.write_bytes(&self.width.to_le_bytes());
        h.finish_png()
    }
}

/// Deterministic 128-bit FNV-1a pair with length-prefixed path encoding.
struct Hash128 {
    lo: u64,
    hi: u64,
}

impl Hash128 {
    fn new() -> Self {
        Self {
            lo: 0xcbf2_9ce4_8422_2325,
            hi: 0x8422_2325_cbf2_9ce4,
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.lo ^= u64::from(byte);
            self.lo = self.lo.wrapping_mul(0x0100_0000_01b3);
            self.hi ^= u64::from(byte).rotate_left(3);
            self.hi = self.hi.wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn write_path(&mut self, path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bytes = path.as_os_str().as_bytes();
            self.write_bytes(&(bytes.len() as u64).to_le_bytes());
            self.write_bytes(bytes);
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            self.write_bytes(&(wide.len() as u64).to_le_bytes());
            for unit in wide {
                self.write_bytes(&unit.to_le_bytes());
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let text = path.to_string_lossy();
            let bytes = text.as_bytes();
            self.write_bytes(&(bytes.len() as u64).to_le_bytes());
            self.write_bytes(bytes);
        }
    }

    fn finish_png(self) -> String {
        format!("{:016x}{:016x}.png", self.lo, self.hi)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitState {
    Pending,
    Cancelled,
    Committed,
}

struct PendingEntry {
    source: PathBuf,
    cache_path: PathBuf,
    cancel: CancellationToken,
    commit: Arc<Mutex<CommitState>>,
    _task: Task<()>,
}

struct StagingGuard(Option<PathBuf>);

impl StagingGuard {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().expect("staging guard is active")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub struct Thumbnails {
    runtime: Handle,
    cache_dir: PathBuf,
    tools: ToolPathsCell,
    last_ffmpeg: PathBuf,
    semaphore: Arc<Semaphore>,
    ready: HashMap<FrameKey, Arc<Path>>,
    failed: HashSet<FrameKey>,
    pending: HashMap<FrameKey, PendingEntry>,
    extractions: usize,
}

impl Thumbnails {
    pub fn new(runtime: Handle, data_dir: PathBuf, tools: ToolPathsCell) -> Self {
        let last_ffmpeg = tools.get().ffmpeg.clone();
        Self {
            runtime,
            cache_dir: data_dir.join("cache").join("frames"),
            tools,
            last_ffmpeg,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_EXTRACTIONS)),
            ready: HashMap::new(),
            failed: HashSet::new(),
            pending: HashMap::new(),
            extractions: 0,
        }
    }

    /// The cached frame, or `None` while it is being extracted (observers are notified).
    pub fn request(
        &mut self,
        source: &Path,
        at: TimeMs,
        width: u32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Path>> {
        let tools = self.tools.get();
        if tools.ffmpeg != self.last_ffmpeg {
            self.last_ffmpeg = tools.ffmpeg.clone();
            self.failed.clear();
        }
        let key = FrameKey::from_source(source, at, width)?;
        if let Some(path) = self.ready.get(&key) {
            return Some(path.clone());
        }
        if self.pending.contains_key(&key) || self.failed.contains(&key) {
            return None;
        }
        let cache_path = self.cache_dir.join(key.cache_filename());
        if cache_path.is_file() {
            let path: Arc<Path> = Arc::from(cache_path);
            self.ready.insert(key, path.clone());
            return Some(path);
        }

        self.extractions += 1;
        let cancel = CancellationToken::new();
        let commit = Arc::new(Mutex::new(CommitState::Pending));
        let seq = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let staging_path = self
            .cache_dir
            .join(format!(".staging-{}-{seq}", std::process::id()));

        let source_for_task = source.to_path_buf();
        let cache_dir = self.cache_dir.clone();
        let cache_path_for_task = cache_path.clone();
        let cancel_for_task = cancel.clone();
        let commit_for_task = commit.clone();
        let semaphore = self.semaphore.clone();

        let job = self.runtime.spawn(async move {
            let _permit = tokio::select! {
                biased;
                _ = cancel_for_task.cancelled() => return Err(FrameError::Cancelled),
                permit = semaphore.acquire_owned() => permit.map_err(|_| FrameError::Failed)?,
            };
            if cancel_for_task.is_cancelled() {
                return Err(FrameError::Cancelled);
            }
            if std::fs::create_dir_all(&cache_dir).is_err() {
                return Err(FrameError::Failed);
            }
            let mut staging = StagingGuard::new(staging_path);
            extract_frame(
                &source_for_task,
                at,
                width,
                staging.path(),
                &tools,
                cancel_for_task.clone(),
            )
            .await?;

            // Serialize commit against `forget()` so a cancelled extraction never leaves a cached frame.
            let mut state = commit_for_task.lock().unwrap_or_else(|e| e.into_inner());
            if *state != CommitState::Pending || cancel_for_task.is_cancelled() {
                *state = CommitState::Cancelled;
                return Err(FrameError::Cancelled);
            }
            std::fs::rename(staging.path(), &cache_path_for_task)
                .map_err(|_| FrameError::Failed)?;
            staging.disarm();
            *state = CommitState::Committed;
            Ok(())
        });

        let key_for_ui = key.clone();
        let cache_path_for_ui = cache_path.clone();
        let cancel_for_ui = cancel.clone();
        let commit_for_ui = commit.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = match job.await {
                Ok(result) => result,
                Err(_) => Err(FrameError::Failed),
            };
            let _ = this.update(cx, |this, cx| {
                let still_pending = this
                    .pending
                    .get(&key_for_ui)
                    .is_some_and(|entry| Arc::ptr_eq(&entry.commit, &commit_for_ui));
                if !still_pending || cancel_for_ui.is_cancelled() {
                    return;
                }
                this.pending.remove(&key_for_ui);
                match result {
                    Ok(()) => {
                        this.ready.insert(key_for_ui, Arc::from(cache_path_for_ui));
                    }
                    Err(FrameError::Cancelled) => {}
                    Err(FrameError::NoVideo | FrameError::Failed) => {
                        this.failed.insert(key_for_ui);
                    }
                }
                cx.notify();
            });
        });

        self.pending.insert(
            key,
            PendingEntry {
                source: source.to_path_buf(),
                cache_path,
                cancel,
                commit,
                _task: task,
            },
        );
        None
    }

    /// Cancels the extractions of `source` that are still pending.
    pub fn forget(&mut self, source: &Path) {
        let keys: Vec<FrameKey> = self
            .pending
            .iter()
            .filter(|(_, entry)| entry.source == source)
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            if let Some(entry) = self.pending.remove(&key) {
                entry.cancel.cancel();
                let mut state = entry.commit.lock().unwrap_or_else(|e| e.into_inner());
                match *state {
                    CommitState::Pending => *state = CommitState::Cancelled,
                    CommitState::Committed => {
                        let _ = std::fs::remove_file(&entry.cache_path);
                    }
                    CommitState::Cancelled => {}
                }
            }
        }
    }

    /// How many FFmpeg extractions have been started.
    pub fn extractions(&self) -> usize {
        self.extractions
    }

    /// How many requested frames are not ready yet.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        for (_, entry) in self.pending.drain() {
            entry.cancel.cancel();
            let mut state = entry.commit.lock().unwrap_or_else(|e| e.into_inner());
            if *state == CommitState::Pending {
                *state = CommitState::Cancelled;
            }
        }
    }
}
