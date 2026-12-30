//! The commands of how a dictation's text gets out: pasting and its delays,
//! the typing tool, an external script, the clipboard and its notice,
//! submitting after inserting, a trailing space, and what the dictation
//! shortcuts insert.

use log::warn;
use tauri::AppHandle;

use danywhere_core::dictation_key_inserts::{
    end_key_insertions, values_of_scope, EndKeyInsertionOf,
};

#[tauri::command]
#[specta::specta]
pub fn change_paste_method_setting(app: AppHandle, method: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::paste_method(&method);
    crate::settings_store::update_settings(&app, |settings| {
        settings.paste_method = parsed;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_typing_tool_setting(app: AppHandle, tool: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::typing_tool(&tool);
    crate::settings_store::update_settings(&app, |settings| {
        settings.typing_tool = parsed;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_clipboard_handling_setting(app: AppHandle, handling: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::clipboard_handling(&handling);
    crate::settings_store::update_settings(&app, |settings| {
        settings.clipboard_handling = parsed;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_auto_submit_key_setting(app: AppHandle, key: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::auto_submit_key(&key);
    crate::settings_store::update_settings(&app, |settings| {
        settings.auto_submit_key = parsed;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_paste_delay_ms_setting(app: AppHandle, ms: u64) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.paste_delay_ms = ms;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_paste_delay_after_ms_setting(app: AppHandle, ms: u64) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.paste_delay_after_ms = ms;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_reliable_paste_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.reliable_paste = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: "Forward typed keys" (`danywhere_core::typed_keys`).
#[tauri::command]
#[specta::specta]
pub fn change_forward_typed_keys_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.forward_typed_keys = enabled;
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: whether keys typed during a dictation can be held back here,
/// and why not.
/// Async: on Linux it asks the accessibility bus, which may take a moment.
#[tauri::command]
#[specta::specta]
pub async fn get_typed_keys_availability(
    app: AppHandle,
) -> danywhere_core::typed_keys::Availability {
    let settings = crate::settings_store::get_settings(&app);
    danywhere_core::typed_keys::availability_here(
        danywhere_core::append_text::KeyPlatform::current(),
        settings.keyboard_implementation,
        danywhere_core::accessibility_choice::AccessibilityChoice::of(&settings)
            .runs_without_accessibility(),
        danywhere_core::typed_keys::LinuxFacts {
            library_runs: crate::shortcut::typed_keys::of(&app).is_some(),
            focus_readable: danywhere_platform::focused_field::readable(),
        },
    )
}

#[tauri::command]
#[specta::specta]
pub fn get_available_typing_tools() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        danywhere_platform::clipboard::get_available_typing_tools()
    }
    #[cfg(not(target_os = "linux"))]
    {
        vec!["auto".to_string()]
    }
}

#[tauri::command]
#[specta::specta]
pub fn change_external_script_path_setting(
    app: AppHandle,
    path: Option<String>,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.external_script_path = path;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_auto_submit_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.auto_submit = enabled;
        Ok(())
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_append_trailing_space_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.append_trailing_space = enabled;
        Ok(())
    })?;
    Ok(())
}

/// How long the "on the clipboard" notice stays visible; 0 switches it off.
#[tauri::command]
#[specta::specta]
pub fn change_clipboard_notice_ms_setting(app: AppHandle, ms: u64) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.clipboard_notice_ms = ms;
        Ok(())
    })?;
    Ok(())
}

/// What the dictation shortcuts' services do when nothing records: start a
/// recording or nothing.
#[tauri::command]
#[specta::specta]
pub fn change_dictation_service_when_idle_setting(
    app: AppHandle,
    choice: danywhere_core::settings::DictationServiceWhenIdle,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.dictation_service_when_idle = choice;
        Ok(())
    })?;
    Ok(())
}

/// Switches "Dictation shortcut also inserts" on or off and gives the "end
/// dictation" services their shortcuts, or takes them away.
#[tauri::command]
#[specta::specta]
pub fn change_dictation_key_inserts_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.dictation_key_inserts = enabled;
        Ok(())
    })?;
    danywhere_platform::insert_service::sync_dictation_service_shortcuts(
        &crate::app_ports::AppSide::of(&app),
    );
    Ok(())
}

/// How each end shortcut of `scope` (none: the values in use) inserts now
/// ([`end_key_insertions`]), for the end shortcuts' list.
#[tauri::command]
#[specta::specta]
pub async fn get_end_key_insertions(
    app: AppHandle,
    scope: Option<danywhere_core::profile_layers::Scope>,
) -> Vec<EndKeyInsertionOf> {
    let settings = crate::settings_store::get_settings(&app);
    let values = values_of_scope(&settings, scope.as_ref());
    let added = danywhere_core::runtime::spawn_blocking(|| {
        danywhere_platform::input_method::current().added()
    })
    .await
    .unwrap_or_else(|e| {
        warn!("Asking whether the input source is added stopped: {e}");
        false
    });
    end_key_insertions(
        &settings,
        &values,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
        added,
        crate::app_dictation_keys::can_call_a_service,
    )
}

/// What [`copy_to_clipboard`] answers where it copies nothing because
/// DanyWhere starts again: the window tells the person so
/// (`COPY_REFUSED_FOR_RESTART` in `src/lib/clipboard.ts`).
pub(crate) const COPY_REFUSED_FOR_RESTART: &str = "restarting-for-update";

/// What [`copy_to_clipboard`] answers where it copies nothing because
/// DanyWhere quits (`COPY_REFUSED_FOR_QUIT` in `src/lib/clipboard.ts`).
pub(crate) const COPY_REFUSED_FOR_QUIT: &str = "quitting";

/// Why a copy asked while starts are held isn't made: DanyWhere quits
/// (`quitting`), or else starts again (an update's restart, a package
/// replaced on disk).
pub(crate) fn copy_refused(quitting: bool) -> &'static str {
    if quitting {
        COPY_REFUSED_FOR_QUIT
    } else {
        COPY_REFUSED_FOR_RESTART
    }
}

/// Puts `text` on the clipboard for the window's copy buttons (History,
/// the log), as "Copy Last Transcript" does: once no paste is under way,
/// and as the clipboard that stays (`clipboard_copy`).
#[tauri::command]
#[specta::specta]
pub async fn copy_to_clipboard(app: AppHandle, text: String) -> Result<(), String> {
    use tauri::Manager;
    let copies = app
        .try_state::<danywhere_platform::clipboard_copy::Copies>()
        .ok_or("the copies aren't started")?;
    // DanyWhere starts again or quits: the copy would go down with it.
    let board = app
        .try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        .map(|coordinator| coordinator.phase_board());
    let held = || board.as_ref().is_some_and(|board| board.starts_held());
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    if !copies.copy_unless_held(text, held, move |copied| {
        let _ = tx.send(copied);
    }) {
        return Err(copy_refused(crate::app_ports::update_install::quitting(&app)).into());
    }
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "the copy was dropped".to_string())?
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy refused while starts are held says what follows: a Quit ends
    /// DanyWhere, anything else starts it again.
    #[test]
    fn a_refused_copy_says_whether_danywhere_quits_or_starts_again() {
        assert_eq!(copy_refused(true), "quitting");
        assert_eq!(copy_refused(false), "restarting-for-update");
    }
}
