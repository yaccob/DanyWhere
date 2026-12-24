//! DanyWhere: the app's side of what the overlay says when a press of a
//! shortcut comes to nothing (`danywhere_core::key_hints`): the settings
//! that count what was said, the platform's answers about the window in
//! front, and the overlay's line.

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use danywhere_core::key_hints::{
    note_told, tell_too_short, ElevatedFront, FrontWindow, KeyHint, Moment,
};
use danywhere_platform::utils::{
    danywhere_is_elevated, elevated_windows_take_keys, foreground_window_takes_keys,
};
use tauri::{AppHandle, Manager};

use crate::app_surface::SurfaceExt;

/// What the overlay said of programs run as administrator since the start,
/// in the app's state.
#[derive(Default)]
pub struct KeyHints {
    elevated: Mutex<ElevatedFront>,
}

/// The answer of a change that had nothing to count.
const NOT_DUE: &str = "not due";

/// A hold shortcut alone was released too soon (the coordinator's
/// `held_too_short`): the overlay says so the first three times.
///
/// `shows` is whether the overlay showed for the recording's profile before
/// its discard let that look go (`EffectRunner::overlay_shows`).
pub fn held_too_short(app: &AppHandle, shows: bool) {
    let told = crate::settings_store::update_settings(app, |settings| {
        if tell_too_short(settings, shows) {
            Ok(())
        } else {
            Err(NOT_DUE.to_string())
        }
    })
    .is_ok();
    if told {
        log::debug!("A hold shortcut was released too soon to dictate: said so");
        crate::overlay::show_key_hint(app, KeyHint::TooShort);
    }
}

/// The window in front as Windows tells of it.
struct SystemFront;

impl FrontWindow for SystemFront {
    fn takes_keys(&self) -> bool {
        foreground_window_takes_keys()
    }

    fn program(&self) -> Option<String> {
        danywhere_platform::window_capture::other_frontmost_app().map(|(file, _)| file)
    }

    fn danywhere_elevated(&self) -> bool {
        danywhere_is_elevated()
    }
}

/// Another application came to the front (`shortcut::profile_sync`'s
/// observer, which looks anyway): on Windows, a program run as
/// administrator is told of once.
pub fn front_changed(app: &AppHandle) {
    if !elevated_windows_take_keys() {
        return;
    }
    let Some(hints) = app.try_state::<KeyHints>() else {
        return;
    };
    let moment = Moment {
        overlay_shows: crate::overlay::overlay_shows(app),
        overlay_busy: crate::overlay::is_session_showing() || app.dictation_in_progress(),
        now: Instant::now(),
    };
    let told = crate::settings_store::get_settings(app).elevated_programs_told;
    let program = hints
        .elevated
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .front_changed(&SystemFront, &told, moment);
    let Some(program) = program else {
        return;
    };
    let noted = crate::settings_store::update_settings(app, |settings| {
        if note_told(settings, &program) {
            Ok(())
        } else {
            Err(NOT_DUE.to_string())
        }
    });
    if noted.is_ok() {
        log::info!("A program run as administrator came to the front: said once that DanyWhere can't hear the keys there");
        crate::overlay::show_key_hint(app, KeyHint::Elevated);
    }
}
