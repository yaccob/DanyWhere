//! DanyWhere: the input method for the settings and the setup guide
//! (`input_method`; PROTOCOL.md in `src-tauri/macos/input-method/`).

use crate::app_events::EventSinkExt;
use tauri::AppHandle;

use danywhere_core::events::CoreEvent;
use danywhere_core::insertion::InputMethodStatus;
use danywhere_platform::input_method;

/// Where the input method stands. Without one (other platforms, builds
/// without it) everything is `false`. Runs off the main thread: the
/// settings ask every second, and the answer may wait for the main thread
/// (input sources) and for the link.
#[tauri::command]
#[specta::specta]
pub async fn get_input_method_status(app: AppHandle) -> InputMethodStatus {
    danywhere_core::runtime::spawn_blocking(move || {
        let status = input_method::current().status();
        // DanyWhere: the factory ends that press a key follow the source.
        crate::shortcut::input_method_keys::follow_input_method(&app, Some(status.added));
        status
    })
    .await
    .unwrap_or_else(|e| {
        log::warn!("Reading the input method's status stopped: {e}");
        InputMethodStatus::default()
    })
}

/// Installs or updates the input method, registers it and opens System
/// Settings where the user adds its source. Runs off the main thread: it
/// may wait for the running input method to quit.
#[tauri::command]
#[specta::specta]
pub async fn set_up_input_method() -> Result<(), String> {
    danywhere_core::runtime::spawn_blocking(|| input_method::current().set_up())
        .await
        .map_err(|e| format!("Setting up the input method stopped: {e}"))?
}

/// Records that the user has seen the guide to adding the input source.
#[tauri::command]
#[specta::specta]
pub fn set_input_method_guide_seen(app: AppHandle, seen: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.input_method_guide_seen = seen;
        Ok(())
    })?;
    app.send(CoreEvent::SettingsChanged {
        setting: "input_method_guide_seen",
    });
    Ok(())
}
