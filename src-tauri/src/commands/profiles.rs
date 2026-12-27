//! Commands of the profiles, of choosing them by application and of their
//! export and import. Each passes the app to the core (`profiles`,
//! `app_profiles`, `profile_transfer`), which changes the settings and does
//! what goes with it.

use crate::app_ports::AppSide;
use tauri::AppHandle;
use zeroize::Zeroizing;

use danywhere_core::app_profiles;
use danywhere_core::app_profiles::ApplicationInfo;
use danywhere_core::own_app::OwnApp;
use danywhere_core::profile_import_trust::ImportConsent;
use danywhere_core::profile_transfer;
use danywhere_core::profile_transfer::{
    ImportPreview, ImportResult, KeyConflictChoice, TransferError,
};
use danywhere_core::profiles;
use danywhere_core::profiles::{DeletedProfile, Profile, RestoredProfile, DEFAULT_PROFILE_ID};

/// Puts profile `id` in use, or the defaults for `"default"` (P2).
#[tauri::command]
#[specta::specta]
pub fn switch_profile(app: AppHandle, id: String) -> Result<(), String> {
    profiles::switch_stored(&AppSide::of(&app), &id)
}

/// A copy of profile `source_id` that keeps its own values and their
/// coupling, or, from `"default"`, a new profile that follows the defaults
/// (P9). It isn't put in use.
#[tauri::command]
#[specta::specta]
pub fn duplicate_profile(
    app: AppHandle,
    source_id: String,
    name: String,
) -> Result<Profile, String> {
    let now = chrono::Utc::now().timestamp_millis();
    let profile = profiles::duplicate_stored(&AppSide::of(&app), &source_id, &name, now)?;
    Ok(crate::settings_store::profile_for_window(&app, profile))
}

/// A new profile named `name` that follows the defaults in everything (P9).
/// It isn't put in use.
#[tauri::command]
#[specta::specta]
pub fn create_profile(app: AppHandle, name: String) -> Result<Profile, String> {
    duplicate_profile(app, DEFAULT_PROFILE_ID.to_string(), name)
}

#[tauri::command]
#[specta::specta]
pub fn rename_profile(app: AppHandle, id: String, name: String) -> Result<(), String> {
    profiles::rename_stored(&AppSide::of(&app), &id, &name)
}

/// Deletes profile `id`; deleting the one in use puts the defaults in use.
/// Answers with what "Undo" needs (`restore_profile`); `earlier` is the
/// order the deleting before remembers.
#[tauri::command]
#[specta::specta]
pub fn delete_profile(
    app: AppHandle,
    id: String,
    earlier: Vec<String>,
) -> Result<DeletedProfile, String> {
    let deleted = profiles::delete_stored(&AppSide::of(&app), &id, &earlier)?;
    Ok(crate::settings_store::deleted_for_window(&app, deleted))
}

/// Takes a `delete_profile` back.
#[tauri::command]
#[specta::specta]
pub fn restore_profile(
    app: AppHandle,
    mut deleted: DeletedProfile,
) -> Result<RestoredProfile, String> {
    deleted.taken = crate::settings_store::taken_from_window(&app, deleted.taken);
    let restored = profiles::restore_stored(&AppSide::of(&app), &deleted)?;
    crate::server_model_choice::choose_where_due(&app);
    Ok(restored)
}

#[tauri::command]
#[specta::specta]
pub fn set_profile_auto_by_app(app: AppHandle, enabled: bool) -> Result<(), String> {
    app_profiles::set_auto(&AppSide::of(&app), |settings| {
        settings.profile_auto_by_app = enabled;
        enabled
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn set_profile_apps(app: AppHandle, id: String, apps: Vec<String>) -> Result<(), String> {
    app_profiles::set_apps_stored(&AppSide::of(&app), &id, apps)
}

/// The applications that can be assigned, running ones first. Only macOS
/// lists others than DanyWhere; elsewhere their ids are typed in.
#[tauri::command]
#[specta::specta]
pub fn list_applications(app: AppHandle) -> Vec<ApplicationInfo> {
    let own = AppSide::of(&app);
    app_profiles::merge_applications(
        danywhere_platform::window_capture::running_applications(),
        danywhere_platform::window_capture::installed_applications(),
        (&own.id(), &own.name()),
    )
}

/// Whether exporting profile `id` asks for a password, i.e. whether it
/// carries an API key.
#[tauri::command]
#[specta::specta]
pub fn profile_export_needs_password(app: AppHandle, id: String) -> Result<bool, TransferError> {
    profile_transfer::needs_password(&crate::settings_store::get_settings(&app), &id)
}

/// Writes profile `id` to `path` (`.yaml` is appended when it has no
/// extension). The key derivation takes about a second, so it runs off the
/// main thread; the password is wiped afterwards.
#[tauri::command]
#[specta::specta]
pub async fn export_profile(
    app: AppHandle,
    id: String,
    path: String,
    password: Option<String>,
) -> Result<(), TransferError> {
    let password = password.map(Zeroizing::new);
    danywhere_core::runtime::spawn_blocking(move || {
        let settings = crate::settings_store::get_settings(&app);
        let yaml =
            profile_transfer::export_text(&settings, &id, password.as_deref().map(String::as_str))?;
        let path = profile_transfer::with_yaml_extension(&path);
        std::fs::write(&path, yaml).map_err(profile_transfer::io_error)?;
        log::info!("Exported profile {id} to the file the person chose");
        Ok(())
    })
    .await
    .map_err(profile_transfer::join_error)?
}

/// What the import dialog shows about the file at `path`, before anything
/// is imported.
#[tauri::command]
#[specta::specta]
pub fn inspect_profile_import(
    app: AppHandle,
    path: String,
) -> Result<ImportPreview, TransferError> {
    profile_transfer::preview(
        &danywhere_storage::profile_file::read_file(&path)?,
        &crate::settings_store::get_settings(&app),
    )
}

/// Imports the profile at `path` as a new profile, without switching to it.
/// With a password the file's key is decrypted and stored as `key_conflict`
/// says; without one the key is left out. `consent` is what the user allowed
/// the import to take from the file (`profile_import_trust`). The password
/// is wiped afterwards.
#[tauri::command]
#[specta::specta]
pub async fn import_profile(
    app: AppHandle,
    path: String,
    password: Option<String>,
    key_conflict: KeyConflictChoice,
    consent: ImportConsent,
) -> Result<ImportResult, TransferError> {
    let password = password.map(Zeroizing::new);
    danywhere_core::runtime::spawn_blocking(move || {
        let text = danywhere_storage::profile_file::read_file(&path)?;
        let now = chrono::Utc::now().timestamp_millis();
        let runs_here = crate::server_model_choice::runs_here(&app);
        let result = profile_transfer::import_beside(
            &AppSide::of(&app),
            &text,
            password.as_deref().map(String::as_str),
            key_conflict,
            &consent,
            now,
            &runs_here,
        )?;
        if let Some(profile) = &result.profile {
            crate::server_model_choice::choose_where_due(&app);
            log::info!(
                "Imported profile {} from the file the person chose (key: {:?})",
                profile.id,
                result.key
            );
        }
        Ok(ImportResult {
            profile: result
                .profile
                .map(|profile| crate::settings_store::profile_for_window(&app, profile)),
            ..result
        })
    })
    .await
    .map_err(profile_transfer::join_error)?
}
