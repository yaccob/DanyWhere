//! The commands of the sounds: the feedback sounds, their volume and theme,
//! muting while recording, and the sound that says a dictation is done.

use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub fn change_sound_theme_setting(app: AppHandle, theme: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::sound_theme(&theme);
    crate::settings_store::update_settings(&app, |settings| {
        settings.sound_theme = parsed;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_audio_feedback_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.audio_feedback = enabled;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_audio_feedback_volume_setting(app: AppHandle, volume: f32) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.audio_feedback_volume = volume;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_mute_while_recording_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.mute_while_recording = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: switches raising the microphone's input level while
/// recording on or off (`raise_microphone_level`).
#[tauri::command]
#[specta::specta]
pub fn change_raise_microphone_level_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.raise_microphone_level = enabled;
        Ok(())
    })?;
    Ok(())
}

/// Switches the sound that says a dictation is done on or off.
#[tauri::command]
#[specta::specta]
pub fn change_done_sound_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.done_sound = enabled;
        Ok(())
    })?;
    Ok(())
}
