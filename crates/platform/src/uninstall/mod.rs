//! Uninstalling the app: the guard for the data folder, the commands as plain data, and the
//! helper that finishes the job after the app has exited.

pub mod commands;
#[cfg(test)]
mod commands_tests;
pub mod finish;
pub mod guard;

pub use commands::{start, UninstallError, UninstallRequest};
pub use finish::handle_finish_uninstall;
pub use guard::{checked_data_dir, GuardError};
