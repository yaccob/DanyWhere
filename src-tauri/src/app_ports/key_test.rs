//! DanyWhere: what the first setup's key test asks of the system
//! (`danywhere_core::key_test`): whether the session is Wayland's, and
//! whether macOS Secure Input is on and who probably holds it. The reason
//! itself is the core's.

use tauri::{AppHandle, Manager};

use danywhere_core::key_test::KeyTestFacts;
use danywhere_core::settings::system_platform;
use danywhere_platform::secure_input::SecureInput;

/// The facts beside the keys, with the keyboard implementation in use.
pub fn facts(app: &AppHandle) -> KeyTestFacts {
    let secure_input = app
        .try_state::<SecureInput>()
        .map(|monitor| danywhere_platform::secure_input::status(&monitor))
        .filter(|status| status.enabled)
        .map(|status| status.culprit_name);
    KeyTestFacts {
        platform: system_platform(),
        implementation: crate::settings_store::get_settings(app).keyboard_implementation,
        wayland: wayland(),
        secure_input,
        appimage: appimage(),
    }
}

/// The AppImage's file DanyWhere runs from, which its runtime names in
/// `APPIMAGE`.
#[cfg(target_os = "linux")]
fn appimage() -> Option<String> {
    std::env::var("APPIMAGE")
        .ok()
        .filter(|path| !path.is_empty())
}

#[cfg(not(target_os = "linux"))]
fn appimage() -> Option<String> {
    None
}

/// Whether this Linux session is Wayland's; false elsewhere.
#[cfg(target_os = "linux")]
pub fn wayland() -> bool {
    danywhere_platform::utils::is_wayland()
}

#[cfg(not(target_os = "linux"))]
pub fn wayland() -> bool {
    false
}
