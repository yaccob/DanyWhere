//! The commands of the app itself: its appearance and the overlay's, debug
//! mode, starting hidden and at login, update checks and What's New, the
//! interface's language, the tray icon, the main window and the license notices.

use crate::app_events::EventSinkExt;
use tauri::AppHandle;

use crate::tray;
use danywhere_core::events::CoreEvent;
use danywhere_core::settings::OverlayStyle;

#[tauri::command]
#[specta::specta]
pub fn change_theme_setting(app: AppHandle, theme: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::theme(&theme);
    crate::settings_store::update_settings(&app, |settings| {
        settings.theme = parsed;
        Ok(())
    })?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        crate::shortcut::apply_window_theme(&app, parsed);
        // DanyWhere: the tray follows the theme it keeps
        // (`tray::KeptTheme`); a synchronous command runs on the main
        // thread, where asking the window waits for nothing.
        crate::tray::keep_chosen_theme(&app, parsed);
    }
    // Notify other webviews (the recording overlay) so they re-apply the palette
    // live — they set `data-theme` on their own document and can't see this one.
    let _ = tauri_specta::Event::emit(&crate::app_events::ThemeChanged(parsed), &app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_overlay_position_setting(app: AppHandle, position: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::overlay_position(&position);
    crate::settings_store::update_settings(&app, |settings| {
        settings.overlay_position = parsed;
        Ok(())
    })?;

    // Whether the overlay shows at all is owned by overlay_style now; position
    // only ever toggles Top/Bottom, so the enabled cache is untouched here.
    // Update overlay position without recreating window
    crate::overlay::update_overlay_position(&app);

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_overlay_style_setting(app: AppHandle, style: String) -> Result<(), String> {
    let parsed = danywhere_core::setting_choices::overlay_style(&style);
    crate::settings_store::update_settings(&app, |settings| {
        settings.overlay_style = parsed;
        Ok(())
    })?;

    // Keep the cached overlay-enabled flag in sync so emit_levels stops (or
    // resumes) emitting on the next audio callback.
    crate::overlay::update_overlay_enabled_cache(parsed != OverlayStyle::None);

    // Reposition in case the window needs to re-center for the new style.
    crate::overlay::update_overlay_position(&app);

    Ok(())
}

/// DanyWhere: whether the recording overlay is an ordinary window here
/// (Linux without the compositor's layer shell), where it can take the
/// keyboard focus while it shows; the overlay's setting then says so.
#[tauri::command]
#[specta::specta]
pub fn overlay_is_ordinary_window() -> bool {
    danywhere_core::overlay_look::is_ordinary_window(
        danywhere_core::settings::system_platform(),
        crate::overlay::layer_shell_active(),
    )
}

#[tauri::command]
#[specta::specta]
pub fn change_debug_mode_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.debug_mode = enabled;
        Ok(())
    })?;

    // Keep webview log streaming in sync: the live log viewer only exists in
    // debug mode, so logs are forwarded to the frontend only while it is on.
    crate::logging::WEBVIEW_LOG_STREAMING.store(enabled, std::sync::atomic::Ordering::Relaxed);

    // Emit event to notify frontend of debug mode change
    app.send(CoreEvent::SettingsChanged {
        setting: "debug_mode",
    });

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_start_hidden_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.start_hidden = enabled;
        Ok(())
    })?;

    // Notify frontend
    app.send(CoreEvent::SettingsChanged {
        setting: "start_hidden",
    });

    Ok(())
}

/// DanyWhere: what the window shows after DanyWhere starts (`start_page`).
#[tauri::command]
#[specta::specta]
pub fn change_start_page_setting(
    app: AppHandle,
    page: danywhere_core::start_page::StartPage,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.start_page = page;
        Ok(())
    })?;

    app.send(CoreEvent::SettingsChanged {
        setting: "start_page",
    });

    Ok(())
}

/// DanyWhere: keeps the page the window shows for the next start, by the
/// window's name for it.
#[tauri::command]
#[specta::specta]
pub fn note_shown_page(app: AppHandle, page: String) -> Result<(), String> {
    danywhere_core::start_page::note_shown(&crate::app_ports::AppSide::of(&app), &page)
}

#[tauri::command]
#[specta::specta]
pub fn change_autostart_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.autostart_enabled = enabled;
        Ok(())
    })?;

    // Apply the autostart setting immediately
    crate::autostart::apply_autostart(&app, enabled);

    // Notify frontend
    app.send(CoreEvent::SettingsChanged {
        setting: "autostart_enabled",
    });

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_update_checks_setting(
    app: AppHandle,
    checks: danywhere_core::updates::UpdateChecks,
) -> Result<(), String> {
    if crate::update_checks::looking_locked() {
        return Err(
            "Update checks are switched off by system configuration (DANYWHERE_DISABLE_UPDATER=all)".into(),
        );
    }

    crate::settings_store::update_settings(&app, |settings| {
        settings.update_checks = checks;
        Ok(())
    })?;

    app.send(CoreEvent::SettingsChanged {
        setting: "update_checks",
    });

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_news_after_update_setting(app: AppHandle, shown: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.news_after_update = shown;
        Ok(())
    })?;

    app.send(CoreEvent::SettingsChanged {
        setting: "news_after_update",
    });

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_whats_new_last_seen_version_setting(
    app: AppHandle,
    version: String,
) -> Result<(), String> {
    let version = version.trim().to_string();
    crate::settings_store::update_settings(&app, |settings| {
        settings.whats_new_last_seen_version = version.clone();
        Ok(())
    })?;

    app.send(CoreEvent::SettingsChanged {
        setting: "whats_new_last_seen_version",
    });

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_app_language_setting(app: AppHandle, language: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.app_language = language.clone();
        Ok(())
    })?;

    // Refresh the tray menu and macOS's menu bar with the new language
    tray::update_tray_menu(&app);
    crate::menu_bar::follow_language(&app);

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_show_tray_icon_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.show_tray_icon = enabled;
        Ok(())
    })?;

    // Apply change immediately
    tray::set_tray_visibility(&app, enabled);

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn show_main_window_command(app: AppHandle) -> Result<(), String> {
    // The page shows its own window (a permission, an offer): nobody
    // opened it.
    crate::app_ports::main_window::show_main_window_by_app(&app);
    Ok(())
}

/// Opens the license notices in the system's default app for text files
/// (About page).
#[tauri::command]
#[specta::specta]
pub fn open_license_notices(app: AppHandle) -> Result<(), String> {
    crate::license_notices::open_notices(app)
}
