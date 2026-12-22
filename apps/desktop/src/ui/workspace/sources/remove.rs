//! Removing a source from the list: its entry and its draft go, the file on disk stays.
use super::AppState;
use gpui_kit::Context;
use std::path::{Path, PathBuf};

impl AppState {
    /// The shared FFmpeg paths, for readers that must follow a later change.
    pub(crate) fn tool_cell(&self) -> vaio_media::export_runner::ToolPathsCell {
        self.tools.clone()
    }

    /// Drops `path` from the list and its draft. Removing the selected source selects the next
    /// one, or the previous one when it was last. Returns the selection after the removal.
    pub fn remove_source(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<PathBuf> {
        let index = self.sources.iter().position(|source| source.path == path)?;
        self.sources.remove(index);
        self.drafts.remove(path);
        if self.selected.as_deref() == Some(path) {
            self.selected = self
                .sources
                .get(index)
                .or_else(|| index.checked_sub(1).and_then(|old| self.sources.get(old)))
                .map(|source| source.path.clone());
        }
        cx.notify();
        self.selected.clone()
    }
}
