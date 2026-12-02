//! How a core function reaches the stored settings without knowing where
//! they are kept (layer rework, strand W4b): the app passes its store file
//! (`settings_store`), a test the settings in memory
//! (`settings::testing::MemoryFile`). Reads and changes go through
//! [`settings::load`] and [`settings::update`], so every change takes the
//! settings' lock and nothing else writes them.

use crate::settings::{self, AppSettings, SettingsFile};

/// Where the settings a core function reads and changes are kept.
pub trait SettingsAccess {
    /// The file the settings are kept in.
    fn settings_file(&self) -> Box<dyn SettingsFile + '_>;
}

/// The stored settings, completed and migrated ([`settings::load`]).
pub fn read(access: &(impl SettingsAccess + ?Sized)) -> AppSettings {
    settings::load(&*access.settings_file())
}

/// Changes the stored settings ([`settings::update`]): the settings before
/// and after `change`, which stores nothing when it fails.
pub fn update(
    access: &(impl SettingsAccess + ?Sized),
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    settings::update(&*access.settings_file(), change)
}
