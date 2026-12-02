//! DanyWhere: the app's side of the Secure Input monitor's port
//! (`secure_input::SecureInputHost`; strand W4c, 2026-12-02): the
//! shortcuts' state and their Carbon registration, the status event and the
//! tray.

use tauri::Manager;

use super::AppSide;
use crate::app_events::EventSinkExt;
use crate::events::CoreEvent;
use crate::secure_input::{SecureInputHost, SecureInputStatus};
use crate::settings::{KeyboardImplementation, ShortcutBinding};

impl SecureInputHost for AppSide {
    fn shortcuts_initialized(&self) -> bool {
        self.0
            .try_state::<crate::commands::ShortcutsInitialized>()
            .is_some()
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        crate::shortcut::backend::for_implementation(&self.0, KeyboardImplementation::Tauri)
            .register(binding)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        crate::shortcut::backend::for_implementation(&self.0, KeyboardImplementation::Tauri)
            .unregister(binding)
    }

    fn publish(&self, status: SecureInputStatus) {
        self.0.send(CoreEvent::SecureInput(status));
    }

    fn refresh_tray(&self) {
        crate::surface::Surface::refresh_tray(self);
    }
}
