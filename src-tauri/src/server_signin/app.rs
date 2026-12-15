//! DanyWhere: the sign-in to a Sharplight server on the app's side: kept in
//! Tauri's state with the app's sign-in file ([`install`]), a key that
//! settings of an earlier build held moved there at the start
//! ([`move_pasted_key_at_start`]), and the host the sign-in talks to: the
//! browser through the opener, the typed event, the window in front, and the
//! link to the server set anew whenever what it asks with changed. A person
//! the server lets in after it refused them hears it from the system
//! ([`tell_let_in`]).

use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tauri_specta::Event as _;

use super::commands::{ServerSignInFinished, ServerSignInHost, ServerSignIns};
use crate::post_process_signin::commands::app_ports;
use crate::post_process_signin::vault::{self, move_pasted_key};

/// Keeps the sign-in in Tauri's state, with the app's sign-in file; without
/// that file (no data directory) there is none, and the link asks with
/// nothing.
pub fn install(app: &AppHandle) {
    match vault::for_app(app) {
        Ok(vault) => {
            let sign_ins = ServerSignIns::new(Arc::new(VaultStore(vault)));
            let handle = app.clone();
            sign_ins.when_let_in(move || tell_let_in(&handle));
            app.manage(sign_ins);
        }
        Err(error) => log::error!("No sign-in to a Sharplight server: {error}"),
    }
}

/// Tells a person the server let in after it refused them (231 b) with the
/// system's notification, titled with the app's name and in the app's
/// language, unless the app's window is in front and shows it itself
/// (`danywhere_core::server_let_in::told_by_system`). The plugin hands it to
/// the system: Notification Center on macOS (the system decides at the
/// app's first notification whether to ask the person), a toast on Windows
/// (only for an installed app), the desktop's notification server over
/// D-Bus on Linux, under X11 and Wayland alike. Whether it was shown, the
/// app can't learn; a failure to hand it over is logged.
fn tell_let_in(app: &AppHandle) {
    let in_front = app.get_webview_window("main").is_some_and(|window| {
        window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
    });
    if !danywhere_core::server_let_in::told_by_system(in_front) {
        log::info!("The server lets the person in; the window in front shows it");
        return;
    }
    let locale = crate::settings_store::get_settings(app).app_language;
    let text = danywhere_core::tray_i18n::get_tray_translations(Some(locale)).server_let_you_in;
    match app.notification().builder().body(text).show() {
        Ok(()) => log::info!("The system's notification says that the server lets the person in"),
        Err(error) => log::warn!(
            "Cannot hand the system the notification that the server lets the person in: {error}"
        ),
    }
}

/// Says with the system's notification, in the app's language, that
/// DanyWhere tells the person there as soon as the server lets them in.
/// Shown whatever is in front: on macOS the plugin posts through
/// `NSUserNotificationCenter` (mac-notification-sys), where the app's first
/// notification brings the system's question whether it may notify, and
/// only that question; asked now, the notice at the unlock gets through. On
/// Windows and Linux it is a plain notification, which says the same as the
/// screen.
pub fn tell_ahead(app: &AppHandle) {
    let locale = crate::settings_store::get_settings(app).app_language;
    let text = danywhere_core::tray_i18n::get_tray_translations(Some(locale)).server_will_tell_you;
    match app.notification().builder().body(text).show() {
        Ok(()) => log::info!("The system's notification says that DanyWhere tells the person once the server lets them in"),
        Err(error) => log::warn!(
            "Cannot hand the system the notification that DanyWhere tells the person once the server lets them in: {error}"
        ),
    }
}

/// The app's sign-in file as the sign-in's store.
struct VaultStore(&'static vault::Vault);

impl super::session::SignInStore for VaultStore {
    fn load(&self) -> Option<crate::post_process_signin::vault::ServerSignInStored> {
        super::session::SignInStore::load(self.0)
    }
    fn save(
        &self,
        stored: &crate::post_process_signin::vault::ServerSignInStored,
    ) -> Result<(), String> {
        super::session::SignInStore::save(self.0, stored)
    }
    fn end(&self) -> Result<(), String> {
        super::session::SignInStore::end(self.0)
    }
    fn pasted_key(&self) -> Option<String> {
        self.0.pasted_key()
    }
    fn set_pasted_key(&self, key: Option<&str>) -> Result<(), String> {
        self.0.set_pasted_key(key)
    }
}

/// At the app's start: a key the settings hold (`sharplight_access_key`,
/// written by builds before the sign-in) moves into the sign-in file, and the
/// settings' field is emptied once the file holds a key. Nothing is written
/// without one; a failure is only logged and tried again at the next start.
pub fn move_pasted_key_at_start(app: &AppHandle) {
    let ports = app_ports(app);
    let key = ports
        .settings()
        .sharplight_access_key
        .expose()
        .trim()
        .to_string();
    if key.is_empty() {
        return;
    }
    let moved = vault::for_app(app)
        .and_then(|vault| vault.update(|secrets| move_pasted_key(secrets, &key)));
    match moved {
        Ok(true) => {
            let emptied = ports.update_settings(Box::new(|settings| {
                settings.sharplight_access_key = danywhere_core::settings::Secret::default();
                Ok(())
            }));
            match emptied {
                Ok(_) => log::info!("The Sharplight server's key moved from the settings into the sign-in file"),
                Err(error) => log::warn!("The Sharplight server's key is in the sign-in file, but the settings keep a copy: {error}"),
            }
        }
        Ok(false) => {}
        Err(error) => {
            log::warn!("Cannot move the Sharplight server's key into the sign-in file: {error}")
        }
    }
}

/// The app as the sign-in's host.
pub fn host(app: &AppHandle) -> Arc<dyn ServerSignInHost> {
    Arc::new(TauriHost { app: app.clone() })
}

struct TauriHost {
    app: AppHandle,
}

impl ServerSignInHost for TauriHost {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.app
            .opener()
            .open_url(url, None::<String>)
            .map_err(|error| error.to_string())
    }

    fn finished(&self, event: ServerSignInFinished) {
        // Before the event: the onboarding and the page Server, told of it,
        // find the switch due when they ask for the server's model.
        if event.error.is_none() {
            crate::server_model_choice::signed_in(&self.app);
        }
        if let Err(error) = event.emit(&self.app) {
            log::warn!("Failed to send the server sign-in's end: {error}");
        }
    }

    fn bring_to_front(&self) {
        crate::app_ports::main_window::show_main_window(&self.app);
    }

    fn credentials_changed(&self) {
        crate::commands::transcription_settings::apply_server_settings(&self.app);
        // The tray's line, and with it the footer's, says whether the person
        // is signed in or waits for the unlock (`dictation_place`): a
        // sign-in that the server still refuses changes no state of the
        // link, which the tray follows otherwise.
        crate::tray::update_tray_menu(&self.app);
    }
}

/// The sign-in kept in Tauri's state, if [`install`] found the file.
pub fn sign_ins(app: &AppHandle) -> Result<ServerSignIns, String> {
    app.try_state::<ServerSignIns>()
        .map(|state| state.inner().clone())
        .ok_or_else(|| "The sign-in to a server isn't available in this run".to_string())
}
