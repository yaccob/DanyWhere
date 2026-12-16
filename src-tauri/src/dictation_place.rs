//! DanyWhere: where a dictation with the selected speech model is
//! transcribed now (`danywhere_core::dictation_place`), asked with what
//! this app knows: the settings, the link to the server of the kind they
//! choose (`chosen_server`) and what the app asks it with (the key or the
//! sign-in, `chosen_server::credential`), and the model's shown name and
//! whether its files are here, on a computer that runs speech models
//! (`ModelManager`). The tray's line and the main window's footer show it.
//!
//! The tray looks again on every change it follows (the link's state, the
//! model, the settings, a download); each look also tells the main window,
//! with the event `DictationPlaceChanged`, when the place changed since it
//! was last told ([`announce`]), and the overlay, with `ServerSignChanged`,
//! when its sign of a server changed (`danywhere_core::server_sign`,
//! [`look_at_sign`]); a run of audio that begins with an overlay (a
//! dictation's start, its profile changed at its end, a redo for another
//! profile) tells the overlay its sign in any case, one without asks for
//! none ([`begin_sign`]).

use std::sync::{Arc, Mutex, PoisonError};

use danywhere_core::dictation_place::{DictationPlace, SelectedModel};
use danywhere_core::server_dictation::ServerCredential;
use danywhere_core::server_sign::{Holder, ServerSign, SignPort, SignRun, SignTold};
use danywhere_core::settings::AppSettings;
use danywhere_core::speech_server::ServerLink;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;
use log::warn;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::{DictationPlaceChanged, ServerSignChanged};

/// Where a dictation with the model `settings` select is transcribed now;
/// `None` while there is nothing to say.
/// A model this computer keeps back for a while after the server refused it
/// (`TranscriptionManager::kept_back`) is this computer's meanwhile.
pub fn now(app: &AppHandle, settings: &AppSettings) -> Option<DictationPlace> {
    let kept_back = app
        .try_state::<Arc<TranscriptionManager>>()
        .and_then(|transcription| transcription.kept_back());
    ask(app, settings, |link, model, credential| {
        danywhere_core::dictation_place::of_kept(settings, link, model, credential, kept_back)
    })
}

/// Hands `rule` what this app knows of a dictation with the model `settings`
/// select: the link to the server they choose, the model and what the app
/// asks the server with.
fn ask<T>(
    app: &AppHandle,
    settings: &AppSettings,
    rule: impl FnOnce(Option<&dyn ServerLink>, &SelectedModel, ServerCredential) -> T,
) -> T {
    let chosen = crate::chosen_server::ChosenLink::of(app, settings.server_kind);
    let id = settings.selected_model.as_str();
    let models = app.try_state::<Arc<ModelManager>>();
    let name = models
        .as_ref()
        .and_then(|models| models.get_model_info(id))
        .map(|info| info.name);
    // The same test as a dictation's start (`app_ports::dictation_start`).
    let runs_here = app
        .try_state::<Arc<TranscriptionManager>>()
        .is_none_or(|transcription| transcription.speech_runs_here());
    let files_here = runs_here
        && models
            .as_ref()
            .is_some_and(|models| models.get_model_path(id).is_ok());
    rule(
        chosen.as_ref().map(|chosen| chosen.link()),
        &SelectedModel {
            id,
            name: name.as_deref().unwrap_or(id),
            files_here,
        },
        crate::chosen_server::credential(app, settings),
    )
}

/// The overlay's sign of a server: the run of audio it is about (the
/// settings the run is transcribed with, `danywhere_core::server_sign::told`)
/// and what the overlay was last told; one per app.
#[derive(Default)]
pub struct SignShown(SignTold);

/// The sign's port in the app: asked with the link to the server the
/// settings choose, the model's files and who holds it now; told as
/// `ServerSignChanged`.
struct AppSign<'a>(&'a AppHandle);

impl SignPort for AppSign<'_> {
    fn sign_for(&self, settings: &AppSettings) -> Option<ServerSign> {
        let app = self.0;
        let transcription = app.try_state::<Arc<TranscriptionManager>>();
        let holder = transcription
            .as_ref()
            .map_or(Holder::Nobody, |transcription| {
                transcription.dictation_holder()
            });
        let sent = transcription
            .as_ref()
            .and_then(|transcription| transcription.audio_sent());
        ask(app, settings, |link, model, credential| {
            danywhere_core::server_sign::of(
                settings,
                link,
                model,
                credential,
                &holder,
                sent.as_ref(),
            )
        })
    }

    fn tell(&self, sign: &Option<ServerSign>) -> bool {
        let event = ServerSignChanged { sign: sign.clone() };
        if let Err(e) = event.emit(self.0) {
            warn!("Failed to send ServerSignChanged: {e}");
            return false;
        }
        true
    }
}

/// A run of audio begins with an overlay that shows its sign where
/// `overlay_shows` (a dictation starts, its profile changes at its end, a
/// redo for another profile starts): the overlay hears the sign of `run`,
/// whatever it heard before. Without an overlay nothing asks for a sign
/// until a run with one begins.
pub fn begin_sign(app: &AppHandle, run: SignRun<'_>, overlay_shows: bool) {
    let Some(shown) = app.try_state::<SignShown>() else {
        return;
    };
    shown.0.begin(run, overlay_shows, &AppSign(app));
}

/// Something the sign follows may have changed (one of the tray's looks:
/// the link, the model's load, the settings, a notice): the overlay hears
/// the sign when it differs from what it was last told.
pub fn look_at_sign(app: &AppHandle) {
    let Some(shown) = app.try_state::<SignShown>() else {
        return;
    };
    shown.0.look(&AppSign(app));
}

/// What the main window was last told, so that it hears only of a change,
/// and the number of the tray's look that told it: `None` before the first.
#[derive(Default)]
pub struct Announced(Mutex<Option<(u64, Option<DictationPlace>)>>);

/// Tells the main window `place`, as the tray's look number `look` found
/// it, when it differs from what it was last told. A look older than the
/// one that told it last tells nothing: looks run on several threads and
/// may end out of order. The window asks `get_dictation_place` itself when
/// it opens.
pub fn announce(app: &AppHandle, look: u64, place: &Option<DictationPlace>) {
    let Some(announced) = app.try_state::<Announced>() else {
        return;
    };
    // Held while sending, so two looks are told in their order.
    let mut last = announced.0.lock().unwrap_or_else(PoisonError::into_inner);
    if !note(&mut last, look, place) {
        return;
    }
    let event = DictationPlaceChanged {
        place: place.clone(),
    };
    if let Err(e) = event.emit(app) {
        warn!("Failed to send DictationPlaceChanged: {e}");
    }
}

/// Whether the tray's look number `look`, which found `place`, is to be told
/// to the main window, after what was told `last`; notes it there. A look
/// older than the newest one seen tells nothing, and neither does a place
/// the window already has.
fn note(
    last: &mut Option<(u64, Option<DictationPlace>)>,
    look: u64,
    place: &Option<DictationPlace>,
) -> bool {
    if let Some((last_look, last_place)) = last.as_mut() {
        if look < *last_look {
            return false;
        }
        if last_place == place {
            // Nothing new; an older look that ends later still tells
            // nothing.
            *last_look = look;
            return false;
        }
    }
    *last = Some((look, place.clone()));
    true
}

#[cfg(test)]
mod tests {
    use super::note;
    use danywhere_core::dictation_place::DictationPlace;

    fn local() -> Option<DictationPlace> {
        Some(DictationPlace::Local {
            model: "Parakeet V3".to_string(),
        })
    }

    fn server() -> Option<DictationPlace> {
        Some(DictationPlace::DanywhereServer)
    }

    #[test]
    fn dictation_place_the_window_hears_the_first_look_and_then_each_change() {
        let mut last = None;
        assert!(note(&mut last, 1, &local()), "the first look");
        assert!(!note(&mut last, 2, &local()), "nothing new");
        assert!(note(&mut last, 3, &server()), "a change");
        assert!(note(&mut last, 4, &None), "nothing to say any more");
        assert!(!note(&mut last, 5, &None));
    }

    #[test]
    fn dictation_place_an_older_look_that_ends_later_tells_nothing() {
        let mut last = None;
        assert!(note(&mut last, 5, &local()));
        assert!(note(&mut last, 7, &server()));
        // Look 6 ran beside 7 and ended after it.
        assert!(!note(&mut last, 6, &local()));
        assert_eq!(last, Some((7, server())));
    }

    #[test]
    fn dictation_place_an_older_look_tells_nothing_after_a_newer_one_found_nothing_new() {
        let mut last = None;
        assert!(note(&mut last, 5, &server()));
        // Look 7 found the same place, look 6 ends after it with an older
        // one.
        assert!(!note(&mut last, 7, &server()));
        assert!(!note(&mut last, 6, &local()));
        assert_eq!(last, Some((7, server())));
    }
}
