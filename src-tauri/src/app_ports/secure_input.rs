//! DanyWhere: the app's side of the Secure Input monitor's port
//! (`secure_input::SecureInputHost`; strand W4c, 2026-12-02): the
//! shortcuts' state and their Carbon registration, the status event and the
//! tray.

use tauri::{AppHandle, Manager};

use super::AppSide;
use crate::app_events::EventSinkExt;
use danywhere_core::events::CoreEvent;
use danywhere_core::events::SecureInputStatus;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_platform::secure_input::{SecureInput, SecureInputHost};

/// Starts the monitor with the app as its host and keeps its state in the
/// app (strand A4: the adapter no longer looks it up in the `AppHandle`).
pub fn init(app: &AppHandle) {
    app.manage(danywhere_platform::secure_input::init(Box::new(
        AppSide::of(app),
    )));
}

/// [`danywhere_platform::secure_input::status`] of the app's monitor.
pub fn status(app: &AppHandle) -> SecureInputStatus {
    danywhere_platform::secure_input::status(&app.state::<SecureInput>())
}

/// The binding ids that don't get through now; none before the monitor
/// started.
pub fn uncovered(app: &AppHandle) -> Vec<String> {
    app.try_state::<SecureInput>()
        .map(|monitor| danywhere_platform::secure_input::status(&monitor).uncovered_bindings)
        .unwrap_or_default()
}

/// [`danywhere_platform::secure_input::note_recorder_blocked`] of the app's
/// monitor, which tells the first refusal alone; the bar shows at each.
pub fn note_recorder_blocked(app: &AppHandle) {
    danywhere_platform::secure_input::note_recorder_blocked(&app.state::<SecureInput>());
    super::key_lock::recorder_refused(app);
}

/// [`danywhere_platform::secure_input::register_cancel_fallback`] of the app's monitor.
pub fn register_cancel_fallback(app: &AppHandle) {
    danywhere_platform::secure_input::register_cancel_fallback(&app.state::<SecureInput>());
}

/// [`danywhere_platform::secure_input::unregister_cancel_fallback`] of the app's monitor.
pub fn unregister_cancel_fallback(app: &AppHandle) {
    danywhere_platform::secure_input::unregister_cancel_fallback(&app.state::<SecureInput>());
}

/// [`danywhere_platform::secure_input::reconcile_fallback`] of the app's monitor.
pub fn reconcile_fallback(app: &AppHandle) {
    danywhere_platform::secure_input::reconcile_fallback(&app.state::<SecureInput>());
}

/// [`danywhere_platform::secure_input::tray_warning_active`] of the app's monitor;
/// `false` before it started.
pub fn tray_warning_active(app: &AppHandle) -> bool {
    app.try_state::<SecureInput>()
        .is_some_and(|monitor| danywhere_platform::secure_input::tray_warning_active(&monitor))
}

impl SecureInputHost for AppSide {
    fn shortcuts_initialized(&self) -> bool {
        self.0
            .try_state::<crate::shortcut::ShortcutsInitialized>()
            .is_some()
    }

    fn shadows(&self, recording: bool, registered: &[ShortcutBinding]) -> Vec<ShortcutBinding> {
        let settings = crate::settings_store::get_settings(&self.0);
        // The keys of the profile that applies, as a held key keeps them,
        // and during a recording the workflow it kept, as the shortcuts
        // registered otherwise.
        let (now, layer, _) = super::held_key::keys_and_layer(&self.0, &settings);
        crate::shortcut::profile_sync::shadows_beside(
            registered,
            &now,
            &layer,
            recording,
            danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
            &crate::shortcut::profile_sync::kept_workflows(&self.0),
        )
        .into_values()
        .collect()
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        crate::shortcut::backend::for_implementation(&self.0, KeyboardImplementation::Tauri)
            .register(binding)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        crate::shortcut::backend::for_implementation(&self.0, KeyboardImplementation::Tauri)
            .unregister(binding)
    }

    fn ends_with_its_key(&self, binding: &ShortcutBinding) {
        let releases = self
            .0
            .try_state::<danywhere_core::main_key::MainKeyReleases>();
        if let Some(releases) = releases {
            releases.ends_with_its_key(&binding.current_binding);
        }
    }

    fn publish(&self, status: SecureInputStatus, recording: bool) {
        super::key_lock::keys_changed(&self.0, &status, recording);
        crate::shortcut::profile_sync::let_go_of_others_missed(&self.0);
        self.0.send(CoreEvent::SecureInput(status));
    }

    fn refresh_tray(&self) {
        danywhere_core::surface::Surface::refresh_tray(self);
    }
}
