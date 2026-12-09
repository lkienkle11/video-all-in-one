//! Atomic JSON persistence for the main window. It has its own file, so that it has one writer
//! and saving the settings can never overwrite newer bounds.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use vaio_core::domain::window_state::WindowState;

#[derive(Clone)]
pub struct WindowStateStore {
    path: Option<PathBuf>,
}

impl WindowStateStore {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            path: Some(dir.as_ref().join("window_state.json")),
        }
    }

    /// Disables disk persistence.
    pub fn in_memory() -> Self {
        Self { path: None }
    }

    /// A missing, unreadable or invalid file means there is no saved state.
    pub fn read(&self) -> Option<WindowState> {
        let bytes = fs::read(self.path.as_ref()?).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Writes a complete temporary file before replacing the live one.
    pub fn save(&self, state: &WindowState) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(state)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let temp = path.with_extension(format!(
            "json.{}.{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()
        })();
        drop(file);
        let result = result.and_then(|_| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaio_core::domain::window_state::Rect;

    fn directory(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "vaio-window-state-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn corrupt_file_returns_none() {
        let dir = directory("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("window_state.json"), b"{invalid").unwrap();
        assert_eq!(WindowStateStore::new(&dir).read(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atomic_save_replaces_the_file() {
        let dir = directory("atomic");
        let store = WindowStateStore::new(&dir);
        let mut state = WindowState {
            bounds: Rect {
                x: 20,
                y: 30,
                width: 1000,
                height: 700,
            },
            maximized: false,
            display: None,
        };
        store.save(&state).unwrap();
        assert_eq!(store.read(), Some(state.clone()));

        #[cfg(unix)]
        let previous = fs::File::open(dir.join("window_state.json")).unwrap();
        let first = state.clone();
        state.maximized = true;
        store.save(&state).unwrap();
        assert_eq!(store.read(), Some(state));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        #[cfg(unix)]
        assert_eq!(
            serde_json::from_reader::<_, WindowState>(previous).unwrap(),
            first
        );
        #[cfg(not(unix))]
        let _ = first;
        fs::remove_dir_all(dir).unwrap();
    }
}
