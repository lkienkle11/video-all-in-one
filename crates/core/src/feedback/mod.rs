//! User feedback models: the toast queue and the in-memory activity log.

pub mod toasts;

#[cfg(test)]
mod toasts_tests;

pub use toasts::{duration_for, Level, ToastId, ToastQueue, ToastSpec};
