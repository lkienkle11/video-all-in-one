//! The only folder an uninstall may delete as "my data": the app's own data folder, nothing else.
//!
//! Trust follows who wrote a value: the path reaches the uninstall helper as a command line
//! argument, so it is checked again here instead of being believed. A shape check is not enough;
//! the folder must be the exact data folder of this channel, must not be a symlink, and must hold
//! a file only this app writes (`jobs.db` or `settings.json`), read before anything is deleted.

use crate::{channel::Channel, paths::data_dir};
use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

/// Why a folder may not be deleted as the app's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardError {
    /// The path is not exactly the data folder of this channel (a parent, another channel, ...).
    NotTheDataFolder,
    /// The data folder is a symbolic link, so deleting it could reach somewhere else.
    IsASymlink,
    /// The base folder is the top of the file system, so no folder lies below it.
    TooShallow,
    /// The folder holds neither `jobs.db` nor `settings.json`, so it may not be ours.
    NoOwnershipEvidence,
    /// There is no such folder (nothing to delete).
    Missing,
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GuardError::NotTheDataFolder => "the path is not the data folder of this app",
            GuardError::IsASymlink => "the data folder is a symbolic link",
            GuardError::TooShallow => "the base folder is the top of the file system",
            GuardError::NoOwnershipEvidence => {
                "the folder has no database or settings file of this app"
            }
            GuardError::Missing => "the data folder does not exist",
        })
    }
}

impl std::error::Error for GuardError {}

/// Returns the resolved data folder when `candidate` may be deleted as the data of `channel`
/// under `base`, and the reason why not otherwise. Nothing is changed on disk.
pub fn checked_data_dir(
    channel: Channel,
    base: &Path,
    candidate: &Path,
) -> Result<PathBuf, GuardError> {
    let expected = data_dir(channel, base);
    if candidate != expected {
        return Err(GuardError::NotTheDataFolder);
    }
    if base.parent().is_none() {
        return Err(GuardError::TooShallow);
    }
    let metadata = match fs::symlink_metadata(candidate) {
        Ok(metadata) => metadata,
        Err(_) => return Err(GuardError::Missing),
    };
    if metadata.file_type().is_symlink() {
        return Err(GuardError::IsASymlink);
    }
    if !metadata.is_dir() {
        return Err(GuardError::NotTheDataFolder);
    }
    let resolved = candidate.canonicalize().map_err(|_| GuardError::Missing)?;
    let resolved_base = base
        .canonicalize()
        .map_err(|_| GuardError::NotTheDataFolder)?;
    if resolved != data_dir(channel, &resolved_base) {
        return Err(GuardError::NotTheDataFolder);
    }
    let has_evidence = ["jobs.db", "settings.json"].iter().any(|name| {
        fs::symlink_metadata(resolved.join(name)).is_ok_and(|entry| entry.file_type().is_file())
    });
    if !has_evidence {
        return Err(GuardError::NoOwnershipEvidence);
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{channel::Channel, paths::data_dir};
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A fresh base folder (like `Application Support`), removed on drop.
    struct Base(PathBuf);
    impl Base {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "vaio-guard-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn data(&self, channel: Channel) -> PathBuf {
            data_dir(channel, &self.0)
        }
    }
    impl Drop for Base {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn with_database(folder: &Path) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("jobs.db"), b"x").unwrap();
    }

    #[test]
    fn the_exact_data_folder_with_a_database_is_accepted() {
        let base = Base::new();
        let folder = base.data(Channel::Production);
        with_database(&folder);
        let accepted = checked_data_dir(Channel::Production, &base.0, &folder).unwrap();
        assert_eq!(accepted, folder.canonicalize().unwrap());
    }

    #[test]
    fn a_folder_with_only_settings_is_accepted() {
        let base = Base::new();
        let folder = base.data(Channel::Production);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("settings.json"), b"{}").unwrap();
        checked_data_dir(Channel::Production, &base.0, &folder).unwrap();
    }

    #[test]
    fn a_parent_of_the_data_folder_is_refused() {
        let base = Base::new();
        with_database(&base.data(Channel::Production));
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, &base.0),
            Err(GuardError::NotTheDataFolder)
        );
        assert!(base.data(Channel::Production).join("jobs.db").exists());
    }

    #[test]
    fn the_folder_above_the_base_is_refused() {
        let base = Base::new();
        with_database(&base.data(Channel::Production));
        let home = base.0.parent().unwrap();
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, home),
            Err(GuardError::NotTheDataFolder)
        );
    }

    #[test]
    fn the_other_channels_folder_is_refused() {
        let base = Base::new();
        let development = base.data(Channel::Development);
        with_database(&development);
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, &development),
            Err(GuardError::NotTheDataFolder)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_the_data_folder_is_refused() {
        let base = Base::new();
        let real = base.0.join("real-data");
        with_database(&real);
        let link = base.data(Channel::Production);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, &link),
            Err(GuardError::IsASymlink)
        );
        assert!(real.join("jobs.db").exists());
    }

    #[test]
    fn a_folder_without_jobs_db_or_settings_is_refused() {
        let base = Base::new();
        let folder = base.data(Channel::Production);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("holiday.mp4"), b"x").unwrap();
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, &folder),
            Err(GuardError::NoOwnershipEvidence)
        );
        assert!(folder.join("holiday.mp4").exists());
    }

    #[test]
    fn a_missing_folder_is_reported_as_missing() {
        let base = Base::new();
        let folder = base.data(Channel::Production);
        assert_eq!(
            checked_data_dir(Channel::Production, &base.0, &folder),
            Err(GuardError::Missing)
        );
    }

    #[test]
    fn a_base_that_is_the_filesystem_root_is_too_shallow() {
        let root = Path::new(std::path::MAIN_SEPARATOR_STR);
        let folder = data_dir(Channel::Production, root);
        assert_eq!(
            checked_data_dir(Channel::Production, root, &folder),
            Err(GuardError::TooShallow)
        );
    }

    #[test]
    fn every_refusal_has_a_message() {
        for error in [
            GuardError::NotTheDataFolder,
            GuardError::IsASymlink,
            GuardError::TooShallow,
            GuardError::NoOwnershipEvidence,
            GuardError::Missing,
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}
