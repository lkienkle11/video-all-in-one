//! User settings held in memory. Reading and writing the settings file is not done here.

use crate::{domain::time::TimeUnit, i18n::Language};
use std::path::PathBuf;

/// The UI appearance mode chosen by the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemePreference {
    /// Follow the operating system appearance.
    #[default]
    System,
    /// Always use the light theme.
    Light,
    /// Always use the dark theme.
    Dark,
}

/// Settings the app remembers between launches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The chosen language, or `None` when the user has not chosen one yet.
    pub language: Option<Language>,
    /// The folder the user chose to find FFmpeg and FFprobe in, searched before `PATH`.
    pub tool_dir: Option<PathBuf>,
    /// The smallest unit times are shown and typed in.
    pub time_unit: TimeUnit,
    /// The chosen UI appearance theme.
    pub theme: ThemePreference,
}

impl Settings {
    /// Returns true when the language picker must be shown.
    pub fn needs_language_choice(&self) -> bool {
        self.language.is_none()
    }
}
