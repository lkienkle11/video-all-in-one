//! Checks that a save folder exists and can be written, before an export needs it.
use std::{
    fs, io,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

/// What the check found out about an output folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderCheck {
    /// The folder exists and a file can be written in it.
    Ready,
    /// The folder was missing and has been created.
    Created,
    /// The path is relative, so it has no fixed place.
    NotAbsolute,
    /// The path names an existing file.
    IsAFile,
    /// The folder exists, or its parent does, but this user cannot write in it.
    NotWritable,
    /// The folder is missing and could not be created; carries the system's reason.
    CannotCreate(String),
}

/// Checks `path`: a missing folder is created, an existing one is tested by creating and
/// deleting a temporary file, so nothing stays behind. This does file-system work: call it
/// from a blocking worker, never from a UI handler.
pub fn check_output_folder(path: &Path) -> FolderCheck {
    if !path.is_absolute() {
        return FolderCheck::NotAbsolute;
    }
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => probe_result(path, FolderCheck::Ready),
        Ok(_) => FolderCheck::IsAFile,
        // A folder below a file reports "not a directory", and it can never be created.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            match fs::create_dir_all(path) {
                Ok(()) => probe_result(path, FolderCheck::Created),
                Err(error) if is_permission(&error) => FolderCheck::NotWritable,
                Err(error) => FolderCheck::CannotCreate(error.to_string()),
            }
        }
        Err(error) if is_permission(&error) => FolderCheck::NotWritable,
        Err(error) => FolderCheck::CannotCreate(error.to_string()),
    }
}

fn is_permission(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
    )
}

/// `ok` when a probe file can be created and deleted in `dir`, otherwise `NotWritable`.
fn probe_result(dir: &Path, ok: FolderCheck) -> FolderCheck {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let file = dir.join(format!(
        ".vaio-write-check-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file);
    match created.and_then(|handle| {
        drop(handle);
        fs::remove_file(&file)
    }) {
        Ok(()) => ok,
        Err(_) => FolderCheck::NotWritable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-folder-check-{}-{}-{name}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_folder_is_created_and_reported_as_created() {
        let base = scratch("created");
        let target = base.join("a").join("b");
        assert_eq!(check_output_folder(&target), FolderCheck::Created);
        assert!(target.is_dir());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn writable_folder_is_ready_and_leaves_no_probe_file() {
        let base = scratch("ready");
        assert_eq!(check_output_folder(&base), FolderCheck::Ready);
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn read_only_folder_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let base = scratch("readonly");
        fs::set_permissions(&base, fs::Permissions::from_mode(0o555)).unwrap();
        let result = check_output_folder(&base);
        fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(&base);
        assert_eq!(result, FolderCheck::NotWritable);
    }

    #[test]
    fn path_that_is_a_file_is_rejected() {
        let base = scratch("file");
        let file = base.join("not-a-folder");
        fs::write(&file, "x").unwrap();
        assert_eq!(check_output_folder(&file), FolderCheck::IsAFile);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn relative_path_is_rejected() {
        assert_eq!(
            check_output_folder(Path::new("relative/out")),
            FolderCheck::NotAbsolute
        );
    }

    #[test]
    fn folder_that_cannot_be_created_is_cannot_create() {
        let base = scratch("blocked");
        let file = base.join("blocker");
        fs::write(&file, "x").unwrap();
        assert!(matches!(
            check_output_folder(&file.join("out")),
            FolderCheck::CannotCreate(_)
        ));
        let _ = fs::remove_dir_all(&base);
    }
}
