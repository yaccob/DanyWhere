//! DanyWhere: the app's side of the key that holds a recording
//! (`danywhere_core::app_profiles::HeldKey`, the user's decision A239, 4):
//! set after a start whose press holds and after a cut to an instruction
//! by an instruction key, let go of once the recording is
//! locked, ends or goes (`coordinator_effects`), and asked for the settings
//! the keys follow now by `shortcut::profile_sync` and the coordinator's
//! roles.

use danywhere_core::settings::AppSettings;
use tauri::{AppHandle, Manager};

/// DanyWhere: a recording began on a press of `hotkey`: where the press
/// holds it, the key holds it in the profile whose keys apply now, until
/// [`key_let_go`].
pub fn key_holds(app: &AppHandle, hotkey: &str) {
    let Some(held) = app.try_state::<danywhere_core::app_profiles::HeldKey>() else {
        return;
    };
    let (values, layer) = keys_now(app, &held);
    if held.holds(hotkey, values) {
        held.began_in(&layer);
    }
}

/// DanyWhere: the recording was cut to its instruction by the instruction
/// key `instruction_id`: it holds the recording beside the key that may
/// hold it already, until [`key_let_go`].
pub fn instruction_key_holds(app: &AppHandle, instruction_id: &str) {
    let Some(held) = app.try_state::<danywhere_core::app_profiles::HeldKey>() else {
        return;
    };
    let fresh = !held.is_held();
    let (values, layer) = keys_now(app, &held);
    if held.instruction_holds(instruction_id, values) && fresh {
        held.began_in(&layer);
    }
}

/// The values of the profile whose keys apply now, and its layer.
fn keys_now(
    app: &AppHandle,
    held: &danywhere_core::app_profiles::HeldKey,
) -> (danywhere_core::profiles::ProfileValues, String) {
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, _) = keys_and_layer_with(&settings, held, &super::AppSide::of(app));
    (
        danywhere_core::profiles::ProfileValues::from_settings(&now),
        layer,
    )
}

/// DanyWhere: the settings the keys follow now (those of the profile that
/// applies now, or, where the coordinator of before decides, of the profile a
/// recording began in while the key that holds it means nothing there,
/// `HeldKey::keys_settings`, A239, 4), the
/// layer they are of (the profile whose keys apply: the one the
/// application in front chooses, else the one in use, or the one a held
/// key keeps, `HeldKey::keys_layer`) and the application in front where it
/// chooses. The coordinator's run and the shortcuts registered during a
/// recording ask this one place, so they mean the same layer
/// (`workflow::Followed`).
pub fn keys_and_layer(
    app: &AppHandle,
    settings: &AppSettings,
) -> (AppSettings, String, Option<String>) {
    let front = super::AppSide::of(app);
    match app.try_state::<danywhere_core::app_profiles::HeldKey>() {
        Some(held) => keys_and_layer_with(settings, &held, &front),
        None => keys_and_layer_with(
            settings,
            &danywhere_core::app_profiles::HeldKey::default(),
            &front,
        ),
    }
}

fn keys_and_layer_with(
    settings: &AppSettings,
    held: &danywhere_core::app_profiles::HeldKey,
    front: &dyn danywhere_core::app_profiles::FrontmostApp,
) -> (AppSettings, String, Option<String>) {
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(settings, front);
    let applies = danywhere_core::app_profiles::settings_now(settings, frontmost.as_deref());
    let layer_now = danywhere_core::app_profiles::dictation_profile(settings, frontmost.as_deref())
        .map(|profile| profile.id.clone())
        .unwrap_or_else(|| settings.active_profile_id.clone());
    let layer = held.keys_layer(&applies, layer_now);
    let now = held.keys_settings(settings, applies);
    (now, layer, frontmost)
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
