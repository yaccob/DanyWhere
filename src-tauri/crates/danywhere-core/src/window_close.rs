//! DanyWhere: closing a window closes the window only (user, 2026-12-22,
//! 634 c and 635 a): dictating goes on, whichever way it was closed (the
//! red button, ⌘W, Alt+F4, the button of the title bar or the taskbar), and
//! quitting stays a way of its own (`crate::quit`).
//!
//! - **The Dock** (macOS, [`in_dock`]): the icon goes with the last open
//!   window, unless the person wants it always ([`ShowInDock`]) or there is
//!   no other way back into the app, without a tray icon.
//! - **The hint** ([`tell_keeps_running`]): the first time no window is
//!   left, a sentence says once that DanyWhere keeps running and where it is
//!   quit; where no tray icon shows (GNOME without its extension), that
//!   starting it again brings the window back. On the overlay, or as the
//!   system's notification where the overlay is off (GNOME's Wayland out of
//!   the box); noted only once it was said (`keeps_running_told`).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_windows::{self, OwnWindow};
use crate::key_hints::KeyHint;
use crate::settings_access::{self, SettingsAccess};

/// Whether macOS's Dock shows DanyWhere while no window is open.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShowInDock {
    /// Only while a window is open.
    #[default]
    WhileWindowOpen,
    /// Always, also after a hidden start.
    Always,
}

/// Whether the Dock shows DanyWhere. `tray_icon`: the tray icon is switched
/// on; without it the Dock is the only way back into the app.
pub fn in_dock(choice: ShowInDock, tray_icon: bool, window_open: bool) -> bool {
    window_open || !tray_icon || choice == ShowInDock::Always
}

/// The app as closing a window needs it.
pub trait Closing {
    /// Takes the window `label` off the screen; its page stays.
    fn hide(&self, label: &str);
    /// The app's windows there are now, shown or not.
    fn windows(&self) -> Vec<OwnWindow>;
    fn show_in_dock(&self) -> ShowInDock;
    /// The tray icon is switched on.
    fn tray_icon(&self) -> bool;
    /// Takes the icon out of the Dock; nothing on other systems.
    fn leave_dock(&self);
    /// Has [`tell_keeps_running`] run soon, off the main thread.
    fn tell_soon(&self);
}

/// The person closed the window `label`.
pub fn closed(app: &impl Closing, label: &str) {
    app.hide(label);
    // The question is whether a window is still open, not which was closed.
    if !app_windows::is_own(label) || app_windows::any_open_beside(&app.windows(), label) {
        return;
    }
    if !in_dock(app.show_in_dock(), app.tray_icon(), false) {
        app.leave_dock();
    }
    app.tell_soon();
}

/// The app as the hint needs it.
pub trait KeepsRunning: SettingsAccess {
    /// The overlay is switched on.
    fn overlay_shows(&self) -> bool;
    /// A recording or a dictation has the overlay.
    fn overlay_busy(&self) -> bool;
    /// The tray icon is there for the person to see; asks the system.
    fn tray_icon_shows(&self) -> bool;
    fn say_on_overlay(&self, hint: KeyHint);
    /// The same sentence as the system's notification.
    fn notify(&self, hint: KeyHint) -> Result<(), String>;
}

/// Says once that DanyWhere keeps running, now that no window is open;
/// whether it was said. While a dictation has the overlay it waits for the
/// next close.
pub fn tell_keeps_running(app: &impl KeepsRunning) -> bool {
    if settings_access::read(app).keeps_running_told || app.overlay_busy() {
        return false;
    }
    let hint = if app.tray_icon_shows() {
        KeyHint::KeepsRunningInTray
    } else {
        KeyHint::KeepsRunning
    };
    if app.overlay_shows() {
        app.say_on_overlay(hint);
    } else if let Err(error) = app.notify(hint) {
        log::warn!(
            "Nobody heard that DanyWhere keeps running: the overlay is off and the system took no notification ({error})"
        );
        return false;
    }
    log::info!("The window was closed: said once that DanyWhere keeps running ({hint:?})");
    let noted = settings_access::update(app, |settings| {
        settings.keeps_running_told = true;
        Ok(())
    });
    if let Err(error) = noted {
        log::warn!("Couldn't note that DanyWhere said it keeps running: {error}");
    }
    true
}

/// The sentence of `hint` in the app's `language`, for the system's
/// notification; the overlay has the same one from the locale files.
/// `None`: `hint` isn't of a window closed.
pub fn sentence(hint: KeyHint, language: &str) -> Option<String> {
    let strings = crate::tray_i18n::get_tray_translations(Some(language.to_string()));
    match hint {
        KeyHint::KeepsRunningInTray => Some(strings.keeps_running_in_tray),
        KeyHint::KeepsRunning => Some(strings.keeps_running),
        KeyHint::TooShort | KeyHint::Elevated => None,
    }
}

#[cfg(test)]
mod tests;
