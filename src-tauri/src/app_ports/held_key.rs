//! DanyWhere: the app's side of the key that holds a recording
//! (`danywhere_core::app_profiles::HeldKey`, the user's decision A239, 4):
//! set after a start whose press holds and after a cut to an instruction
//! by an instruction key, let go of once the recording is
//! locked, ends or goes (`coordinator_effects`), and asked for the settings
//! the keys follow now by `shortcut::profile_sync` and the coordinator's
//! roles.

use danywhere_core::settings::AppSettings;
use tauri::{AppHandle, Manager};

/// DanyWhere: the settings the keys follow now, `now` being those of the
/// profile that applies now: the profile a recording began in while the
/// key that holds it means nothing in `now`, so that its release still
/// reaches the dictation (`app_profiles::HeldKey`, A239, 4).
pub fn keys_settings(app: &AppHandle, stored: &AppSettings, now: AppSettings) -> AppSettings {
    match app.try_state::<danywhere_core::app_profiles::HeldKey>() {
        Some(held) => held.keys_settings(stored, now),
        None => now,
    }
}

/// DanyWhere: a recording began on a press of `hotkey`: where the press
/// holds it, the key holds it in the profile whose keys apply now, until
/// [`key_let_go`].
pub fn key_holds(app: &AppHandle, hotkey: &str) {
    let Some(held) = app.try_state::<danywhere_core::app_profiles::HeldKey>() else {
        return;
    };
    held.holds(hotkey, keys_now(app, &held));
}

/// DanyWhere: the recording was cut to its instruction by the instruction
/// key `instruction_id`: it holds the recording beside the key that may
/// hold it already, until [`key_let_go`].
pub fn instruction_key_holds(app: &AppHandle, instruction_id: &str) {
    let Some(held) = app.try_state::<danywhere_core::app_profiles::HeldKey>() else {
        return;
    };
    held.instruction_holds(instruction_id, keys_now(app, &held));
}

/// The values of the profile whose keys apply now.
fn keys_now(
    app: &AppHandle,
    held: &danywhere_core::app_profiles::HeldKey,
) -> danywhere_core::profiles::ProfileValues {
    let settings = crate::settings_store::get_settings(app);
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &danywhere_platform::window_capture::SystemFrontmost,
    );
    let now = held.keys_settings(
        &settings,
        danywhere_core::app_profiles::settings_now(&settings, frontmost.as_deref()),
    );
    danywhere_core::profiles::ProfileValues::from_settings(&now)
}

/// DanyWhere: the recording was locked: its start or hold shortcut no longer
/// holds it, an instruction key that cut it still does.
pub fn key_locked(app: &AppHandle) {
    let changed = app
        .try_state::<danywhere_core::app_profiles::HeldKey>()
        .is_some_and(|held| held.locked());
    if changed {
        crate::shortcut::profile_sync::sync_now(app);
    }
}

/// DanyWhere: the instruction key that cut the recording was tapped and
/// holds it no longer; a start or hold shortcut still down still does.
pub fn instruction_key_let_go(app: &AppHandle) {
    let changed = app
        .try_state::<danywhere_core::app_profiles::HeldKey>()
        .is_some_and(|held| held.instruction_let_go());
    if changed {
        crate::shortcut::profile_sync::sync_now(app);
    }
}

/// DanyWhere: no key holds the recording any more (locked, ended, gone):
/// the keys follow the profile that applies now again.
pub fn key_let_go(app: &AppHandle) {
    let let_go = app
        .try_state::<danywhere_core::app_profiles::HeldKey>()
        .is_some_and(|held| held.let_go());
    if let_go {
        crate::shortcut::profile_sync::sync_now(app);
    }
}
