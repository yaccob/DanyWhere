//! DanyWhere: the app as closing its window asks it
//! (`danywhere_core::window_close`): the window, macOS's Dock, and the hint
//! that DanyWhere keeps running, on the overlay or as the system's
//! notification.

use danywhere_core::app_windows::{self, OwnWindow};
use danywhere_core::key_hints::KeyHint;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::settings_access::SettingsAccess;
use danywhere_core::surface::Surface;
use danywhere_core::window_close::{self, Closing, KeepsRunning, ShowInDock};
use log::error;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app_ports::AppSide;

/// The tray icon is switched on, by `settings` and by the command line, and
/// the system didn't refuse it at the start (`tray::at_start`).
pub(crate) fn tray_icon_on(app: &AppHandle, settings: &AppSettings) -> bool {
    let no_tray = app
        .try_state::<crate::cli::CliArgs>()
        .is_some_and(|args| args.no_tray);
    settings.show_tray_icon
        && !no_tray
        && app.try_state::<crate::tray::at_start::NoTray>().is_none()
}

/// The person closed the window `label`, whichever way: the red button, ⌘W,
/// Alt+F4, the title bar's or the taskbar's button all come here.
pub(crate) fn closed(app: &AppHandle, label: &str) {
    window_close::closed(
        &ClosingApp {
            app,
            settings: crate::settings_store::get_settings(app),
        },
        label,
    );
    super::windows::closed(app, label);
    #[cfg(target_os = "macos")]
    super::window_space::closed(app);
}

/// Has the Dock follow the choice as it is stored now. Only macOS has one.
pub(crate) fn follow_choice(app: &AppHandle) {
    let settings = crate::settings_store::get_settings(app);
    let open = app_windows::any_open(&super::main_window::own_windows(app));
    let shown = window_close::in_dock(settings.show_in_dock, tray_icon_on(app, &settings), open);
    show_in_dock(app, shown);
}

/// Shows the app in macOS's Dock, with its menu bar, or takes it out. Not
/// yet while a window of its own shows over another program's full screen
/// (`app_ports::window_space`).
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn show_in_dock(app: &AppHandle, shown: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if shown {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        let handle = app.clone();
        // Decided where the Spaces are followed, in the order asked for.
        let asked = app.run_on_main_thread(move || {
            if shown && super::window_space::dock_waits(&handle) {
                return;
            }
            if let Err(e) = handle.set_activation_policy(policy) {
                error!("Failed to set activation policy: {e}");
            }
        });
        if let Err(e) = asked {
            error!("Failed to set activation policy: {e}");
        }
    }
}

struct ClosingApp<'a> {
    app: &'a AppHandle,
    settings: AppSettings,
}

impl Closing for ClosingApp<'_> {
    fn hide(&self, label: &str) {
        if let Some(window) = self.app.get_webview_window(label) {
            if let Err(e) = window.hide() {
                error!("Failed to hide the window {label}: {e}");
            }
        }
    }

    fn windows(&self) -> Vec<OwnWindow> {
        super::main_window::own_windows(self.app)
    }

    fn show_in_dock(&self) -> ShowInDock {
        self.settings.show_in_dock
    }

    fn tray_icon(&self) -> bool {
        tray_icon_on(self.app, &self.settings)
    }

    fn leave_dock(&self) {
        show_in_dock(self.app, false);
    }

    fn tell_soon(&self) {
        if self.settings.keeps_running_told {
            return;
        }
        let teller = Teller {
            app: self.app.clone(),
            side: AppSide::of(self.app),
        };
        let spawned = std::thread::Builder::new()
            .name("keeps-running".into())
            .spawn(move || window_close::tell_keeps_running(&teller));
        if let Err(e) = spawned {
            error!("No thread to say that DanyWhere keeps running: {e}");
        }
    }
}

struct Teller {
    app: AppHandle,
    side: AppSide,
}

impl SettingsAccess for Teller {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        self.side.settings_file()
    }
}

impl KeepsRunning for Teller {
    fn overlay_shows(&self) -> bool {
        crate::overlay::overlay_shows(&self.app)
    }

    fn overlay_busy(&self) -> bool {
        self.side.overlay_session_showing() || self.side.dictation_in_progress()
    }

    fn tray_icon_shows(&self) -> bool {
        tray_icon_on(&self.app, &crate::settings_store::get_settings(&self.app))
            && danywhere_platform::tray_host::shows_tray_icons()
    }

    fn say_on_overlay(&self, hint: KeyHint) {
        crate::overlay::show_key_hint(&self.app, hint);
    }

    fn notify(&self, hint: KeyHint) -> Result<(), String> {
        let language = crate::settings_store::get_settings(&self.app).app_language;
        let text = window_close::sentence(hint, &language).ok_or("no sentence of this hint")?;
        self.app
            .notification()
            .builder()
            .title("DanyWhere")
            .body(text)
            .show()
            .map_err(|e| e.to_string())
    }
}
