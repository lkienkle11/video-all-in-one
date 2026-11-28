use std::path::{Path, PathBuf};
use vaio_core::domain::source_check::VIDEO_EXTENSIONS;

fn video_filter() -> (&'static str, &'static [&'static str]) {
    ("Video files", VIDEO_EXTENSIONS)
}

/// Selects the first existing directory from the saved path and fallback.
pub fn existing_start_dir(candidate: Option<&Path>, fallback: Option<&Path>) -> Option<PathBuf> {
    candidate
        .filter(|path| path.is_dir())
        .or_else(|| fallback.filter(|path| path.is_dir()))
        .map(Path::to_path_buf)
}

/// Opens a native dialog to select video files.
pub async fn pick_video_files(start_dir: Option<&Path>) -> Option<Vec<PathBuf>> {
    let (name, extensions) = video_filter();
    let mut dialog = rfd::AsyncFileDialog::new().add_filter(name, extensions);
    if let Some(directory) = existing_start_dir(start_dir, None) {
        dialog = dialog.set_directory(directory);
    }
    dialog.pick_files().await.map(|files| {
        files
            .into_iter()
            .map(|file| file.path().to_path_buf())
            .collect()
    })
}

/// Opens a native dialog to select a folder.
pub async fn pick_folder(start_dir: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(directory) = existing_start_dir(start_dir, None) {
        dialog = dialog.set_directory(directory);
    }
    dialog
        .pick_folder()
        .await
        .map(|folder| folder.path().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_dir_uses_the_saved_path_when_it_exists() {
        let saved = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            existing_start_dir(Some(saved), None),
            Some(saved.to_path_buf())
        );
    }

    #[test]
    fn start_dir_falls_back_when_the_saved_path_is_gone() {
        let fallback = Path::new(env!("CARGO_MANIFEST_DIR"));
        let missing = fallback.join("nonexistent-file-dialog-directory");
        assert_eq!(
            existing_start_dir(Some(&missing), Some(fallback)),
            Some(fallback.to_path_buf())
        );
    }

    #[test]
    fn filter_name_and_extensions_match_the_core_list() {
        assert_eq!(video_filter(), ("Video files", VIDEO_EXTENSIONS));
    }
}
