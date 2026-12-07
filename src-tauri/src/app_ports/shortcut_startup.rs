//! DanyWhere: the app's side of registering the shortcuts at the start
//! (`danywhere_core::shortcut_startup`): what the system grants, read
//! without a prompt, and the simulated key presses (Enigo) the main window's
//! page asks for together with the shortcuts.

use tauri::{AppHandle, Manager};

use super::AppSide;
use crate::commands::audio::{PermissionAccess, WindowsMicrophonePermissionStatus};
use danywhere_core::shortcut_startup::PermissionProbe;

impl PermissionProbe for AppSide {
    fn accessibility_granted(&self) -> bool {
        danywhere_platform::accessibility::state(&crate::settings_store::get_settings(&self.0))
            .trusted()
    }

    fn microphone_granted(&self) -> bool {
        microphone_usable(
            &crate::commands::audio::get_windows_microphone_permission_status(),
            danywhere_platform::microphone_permission::granted(),
        )
    }
}

/// Whether the system lets DanyWhere use the microphone, from Windows'
/// privacy settings (not supported on other systems) and macOS's answer
/// (`true` on other systems). The frontend's rule at its start (`App.tsx`):
/// on Windows only a plain "denied" counts against it.
fn microphone_usable(windows: &WindowsMicrophonePermissionStatus, macos_granted: bool) -> bool {
    let denied_by_windows = windows.supported && windows.overall_access == PermissionAccess::Denied;
    macos_granted && !denied_by_windows
}

/// Sets up the simulated key presses (Enigo), unless they are set up
/// already or the user chose to go without Accessibility; the work of the
/// command `initialize_enigo`, which the app's start asks for too
/// (`shortcut::lifecycle::AtStart`). On macOS it fails without the
/// Accessibility permission.
pub(crate) fn initialize_enigo(app: &AppHandle) -> Result<(), String> {
    use danywhere_platform::input::EnigoState;

    // Check if already initialized
    if app.try_state::<EnigoState>().is_some() {
        log::debug!("Enigo already initialized");
        return Ok(());
    }

    if !danywhere_platform::input::enigo_wanted(&crate::settings_store::get_settings(app)) {
        log::debug!("Running without Accessibility; not initializing Enigo");
        return Ok(());
    }

    // Try to initialize
    match EnigoState::new() {
        Ok(enigo_state) => {
            app.manage(enigo_state);
            log::info!("Enigo initialized successfully after permission grant");
            Ok(())
        }
        Err(e) => {
            if cfg!(target_os = "macos") {
                log::warn!(
                    "Failed to initialize Enigo: {} (accessibility permissions may not be granted)",
                    e
                );
            } else {
                log::warn!("Failed to initialize Enigo: {}", e);
            }
            Err(format!("Failed to initialize input system: {}", e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `get_windows_microphone_permission_status` answers on Windows
    /// with `overall` as the outcome of its three registry values.
    fn windows(overall: PermissionAccess) -> WindowsMicrophonePermissionStatus {
        WindowsMicrophonePermissionStatus {
            supported: true,
            overall_access: overall,
            device_access: PermissionAccess::Unknown,
            app_access: PermissionAccess::Unknown,
            desktop_app_access: PermissionAccess::Unknown,
        }
    }

    /// What it answers on every other system.
    fn not_windows() -> WindowsMicrophonePermissionStatus {
        WindowsMicrophonePermissionStatus {
            supported: false,
            ..windows(PermissionAccess::Unknown)
        }
    }

    #[test]
    fn on_windows_only_a_denied_microphone_counts_against_it() {
        assert!(!microphone_usable(&windows(PermissionAccess::Denied), true));
        assert!(microphone_usable(&windows(PermissionAccess::Allowed), true));
        // As in the frontend: what Windows doesn't say isn't a refusal.
        assert!(microphone_usable(&windows(PermissionAccess::Unknown), true));
    }

    #[test]
    fn off_windows_macos_answer_decides() {
        assert!(microphone_usable(&not_windows(), true));
        assert!(!microphone_usable(&not_windows(), false));
    }

    #[test]
    fn a_status_that_is_not_windows_own_never_counts_as_denied() {
        let mut elsewhere = not_windows();
        elsewhere.overall_access = PermissionAccess::Denied;
        assert!(microphone_usable(&elsewhere, true));
    }
}
