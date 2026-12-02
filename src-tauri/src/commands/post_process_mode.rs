//! The command that stores the active profile's mode of post-processing.

use crate::app_events::EventSinkExt;
use tauri::AppHandle;

use crate::settings_store::update_settings;
use danywhere_core::events::CoreEvent;
use danywhere_core::post_process_mode::MODE;
use danywhere_core::settings::PostProcessMode;

/// Stores the active profile's mode of post-processing. The instruction
/// shortcuts follow it (`instruction_keys::taken`).
#[tauri::command]
#[specta::specta]
pub fn change_post_process_mode_setting(
    app: AppHandle,
    mode: PostProcessMode,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        settings.post_process_mode = mode;
        Ok(())
    })?;
    app.send(CoreEvent::SettingsChanged { setting: MODE });
    crate::shortcut::profile_sync::sync_now(&app);
    Ok(())
}
