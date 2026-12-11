//! DanyWhere: the sign-in to a Sharplight server from the app, for the page
//! Server (`crate::server_signin`): what it shows, starting, opening the
//! page again, cancelling, signing out, and the pasted key, which lives in
//! the sign-in file too (212 a).

use tauri::AppHandle;

use crate::post_process_signin::commands::CallbackPage;
use crate::server_signin::app::{host, sign_ins};
use crate::server_signin::commands::{ServerSignInState, SIGN_IN_TIMEOUT};

/// What the page shows of the sign-in for the Sharplight server the
/// settings name (`sharplight_address`): the providers it offers, who is
/// signed in, a sign-in in progress, whether a key is pasted, why the
/// sign-in gives no token now and where the server's console is.
#[tauri::command]
#[specta::specta]
pub async fn get_server_sign_in(app: AppHandle) -> ServerSignInState {
    let address = crate::settings_store::get_settings(&app).sharplight_address;
    match sign_ins(&app) {
        Ok(sign_ins) => sign_ins.state(&address).await,
        Err(_) => ServerSignInState::none(),
    }
}

/// DanyWhere: has the system say once that DanyWhere tells the person by a
/// notification as soon as the server lets them in. The onboarding asks it
/// on "Almost there", so that macOS, which asks whether the app may notify
/// at its first notification and then shows only that question, asks while
/// the person looks, and the notice at the unlock gets through (finding 3
/// of the sidecar's qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md).
#[tauri::command]
#[specta::specta]
pub fn announce_server_notifications(app: AppHandle) {
    crate::server_signin::app::tell_ahead(&app);
}

/// Starts signing in with the server's provider `provider` (`google`,
/// `github`, …) in the browser. `page`: the two short texts the browser
/// shows after the callback, in the app's language. `server-sign-in-finished`
/// says how it ended.
#[tauri::command]
#[specta::specta]
pub async fn start_server_sign_in(
    app: AppHandle,
    provider: String,
    page: CallbackPage,
) -> Result<(), String> {
    let address = crate::settings_store::get_settings(&app).sharplight_address;
    sign_ins(&app)?
        .start(&address, &provider, page, host(&app), SIGN_IN_TIMEOUT)
        .await
        .map(|_| ())
}

/// Opens the page of the sign-in in progress in the browser again.
#[tauri::command]
#[specta::specta]
pub fn reopen_server_sign_in(app: AppHandle) -> Result<(), String> {
    sign_ins(&app)?.reopen(host(&app).as_ref()).map(|_| ())
}

/// Stops waiting for the sign-in in progress.
#[tauri::command]
#[specta::specta]
pub fn cancel_server_sign_in(app: AppHandle) {
    if let Ok(sign_ins) = sign_ins(&app) {
        sign_ins.cancel();
    }
}

/// Signs out of the server: the sign-in is forgotten at once, the provider
/// takes it back where it can.
#[tauri::command]
#[specta::specta]
pub async fn sign_out_of_server(app: AppHandle) -> Result<(), String> {
    sign_ins(&app)?.sign_out(host(&app).as_ref()).await
}

/// DanyWhere: the key the user pasted for the Sharplight server, kept in the
/// sign-in file; empty forgets it. The link asks with what holds now at
/// once: a sign-in for that server before the key.
#[tauri::command]
#[specta::specta]
pub fn set_sharplight_access_key(app: AppHandle, key: String) -> Result<(), String> {
    sign_ins(&app)?.set_pasted_key(&key)?;
    crate::commands::transcription_settings::apply_server_settings(&app);
    Ok(())
}
