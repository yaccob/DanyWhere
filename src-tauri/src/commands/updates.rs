//! DanyWhere: loading and installing an update
//! (`danywhere_core::updates::install`, `app_ports::update_install`).

use danywhere_core::updates::install::{Begun, InstallWhen, UpdateLoad};
use tauri::AppHandle;

use crate::app_ports::update_install;

/// Loads the newest version and installs it `when`; `shown` is the version
/// whose notes the person read, if the ask comes from them. A second ask
/// while one runs only changes `when`. Refused where this copy doesn't
/// install its updates itself (a package manager's, updates switched off
/// from outside, the portable copy).
#[tauri::command]
#[specta::specta]
pub fn load_update(
    app: AppHandle,
    when: InstallWhen,
    shown: Option<String>,
) -> Result<bool, String> {
    if !update_install::way().installs() {
        return Err("This copy doesn't install its updates itself".into());
    }
    let installer = update_install::installer(&app).ok_or("Updates aren't ready yet")?;
    Ok(installer.begin(when, shown) == Begun::Started)
}

/// How far loading and installing are now; `UpdateLoadChanged` tells each
/// change.
#[tauri::command]
#[specta::specta]
pub fn get_update_load(app: AppHandle) -> UpdateLoad {
    update_install::installer(&app).map_or(UpdateLoad::Idle, |installer| installer.now())
}
