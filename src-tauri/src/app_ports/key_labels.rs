//! DanyWhere: the keyboard's layout (`danywhere_platform::keyboard_signs`)
//! handed to the core (`key_combo::key_labels::KeyboardNow`), which says what
//! is printed on the keys and tells the windows of a change; the tray's
//! Secure Input warning names keys by it too, and the keys DanyWhere presses
//! itself are found by it.

use std::collections::BTreeMap;
use std::sync::Arc;

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::key_combo::key_labels::{Keyboard, KeyboardNow};
use danywhere_core::key_combo::keys_here::KeysHere;
use danywhere_platform::keyboard_signs;
use tauri::{AppHandle, Manager};

use super::AppSide;

fn heard(app: &AppHandle, keyboard: Option<Keyboard>) {
    app.state::<KeyboardNow>().is(keyboard, &AppSide::of(app));
    if super::secure_input::tray_warning_active(app) {
        danywhere_core::surface::Surface::refresh_tray(&AppSide::of(app));
    }
}

/// Hears of the layout now and at each switch. Called once, on the main
/// thread.
pub fn follow(app: &AppHandle) {
    let app = app.clone();
    keyboard_signs::follow(Arc::new(move |keyboard| heard(&app, keyboard)));
}

/// One of the windows came to the front. On the main thread.
pub fn look_again(app: &AppHandle) {
    keyboard_signs::look_again(&|keyboard| heard(app, keyboard));
}

/// The labels for the library that registers the shortcuts now.
pub fn labels(app: &AppHandle) -> BTreeMap<String, String> {
    let implementation = crate::settings_store::get_settings(app).keyboard_implementation;
    app.state::<KeyboardNow>()
        .labels(KeyPlatform::current(), implementation)
}

/// Which key of the keyboard a combination means for the library that
/// registers the shortcuts now: for the keys DanyWhere presses itself and the
/// shortcuts that hear them.
pub fn keys_here(app: &AppHandle) -> KeysHere {
    let implementation = crate::settings_store::get_settings(app).keyboard_implementation;
    app.state::<KeyboardNow>()
        .keys(KeyPlatform::current(), implementation)
}
