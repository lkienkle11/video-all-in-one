//! Uninstalling the app: the guard for the data folder, and the helper that finishes the job
//! after the app has exited.

pub mod guard;

pub use guard::{checked_data_dir, GuardError};
