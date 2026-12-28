//! DanyWhere: where a dictation with the selected speech model is
//! transcribed now (`danywhere_core::dictation_place`), asked with what
//! this app knows: the settings, the link to the server of the kind they
//! choose (`chosen_server`) and what the app asks it with (the key or the
//! sign-in, `chosen_server::credential`), and the model's shown name and
//! whether its files are here, on a computer that runs speech models
//! (`ModelManager`). The tray's line and the main window's footer show it,
//! with whom a dictation's text goes to (`danywhere_core::words_go`), asked
//! with the same settings and what the server in use offers for
//! post-processing now (`chosen_server::PostProcessServer`).
//!
//! The tray looks again on every change it follows (the link's state, the
//! model, the settings, a download); each look also tells the main window,
//! with the event `DictationPlaceChanged`, when the place changed since it
//! was last told ([`announce`]), and the overlay, with `ServerSignChanged`,
//! when its sign of a server changed (`danywhere_core::server_sign`,
//! [`look_at_sign`]); a run of audio that begins with an overlay (a
//! dictation's start, its profile changed at its end, a redo for another
//! profile) tells the overlay its sign in any case, one without asks for
//! none (`DictationState::dictation_profile`, through [`sign_port`]).

use std::sync::{Arc, Mutex, PoisonError};

use danywhere_core::app_profiles::SeenFrom;
use danywhere_core::dictation_place::{DictationPlace, SelectedModel};
use danywhere_core::server_dictation::ServerCredential;
use danywhere_core::server_sign::{AudioSent, Holder, RedoSign, ServerSign, SignPort, Signs};
use danywhere_core::settings::AppSettings;
use danywhere_core::speech_server::ServerLink;
use danywhere_core::words_go::{Asked, LineRecipient, ServerSide, TextGoes};
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;
use log::warn;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::{DictationPlaceChanged, ServerSignChanged};

/// The one line about a dictation as it would start now: where its speech
/// is transcribed (`None` while there is nothing to say) and whom its text
/// goes to (`danywhere_core::words_go::line_recipients`; empty where it
/// stays here, and while there is nothing to say of the speech).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub place: Option<DictationPlace>,
    pub text_to: Vec<LineRecipient>,
    /// Whom the sentence one sees when pointing at the line adds as
    /// getting the text where the server can't (the way back,
    /// `danywhere_core::words_go::line_fallback`), which the line itself
    /// doesn't name.
    pub text_fallback: Option<LineRecipient>,
    /// The models the server in use writes text with, by their catalog
    /// ids; `None` while no session is open. Not shown by the line: it
    /// makes a change of the server's offer a change the main window hears
    /// (`DictationPlaceChanged`), so that the page Models follows it.
    pub server_offer: Option<Vec<String>>,
}

/// The application whose profile the line follows
/// (`danywhere_core::app_profiles::LastFront`), told by the shortcuts'
/// observer of the application in front (`shortcut::profile_sync::sync_now`),
/// which asks the system once per change of the application in front
/// anyway; the line itself asks the system nothing.
pub struct FrontFollowed(Mutex<danywhere_core::app_profiles::LastFront>);

impl FrontFollowed {
    /// `own_id`: DanyWhere's own among the applications
    /// (`app_ports::own_app::id`).
    pub fn new(own_id: String) -> Self {
        Self(Mutex::new(danywhere_core::app_profiles::LastFront::new(
            own_id,
        )))
    }
}

/// The settings of a dictation as it would start now: the stored ones with
/// the values of the profile the application in front gets
/// ([`FrontFollowed`]), for the tray's line and the pages that ask for the
/// profile in use.
pub fn settings_now(app: &AppHandle) -> AppSettings {
    settings_seen_from(app, SeenFrom::Tray)
}

/// The settings of a dictation as it would start now, as `seen_from`
/// answers for it (`danywhere_core::app_profiles::SeenFrom`): the tray for
/// the application one worked in before, the main window's footer for a
/// dictation into that window, with the profile DanyWhere is assigned to,
/// else the one in use.
pub fn settings_seen_from(app: &AppHandle, seen_from: SeenFrom) -> AppSettings {
    let stored = crate::settings_store::get_settings(app);
    match app.try_state::<FrontFollowed>() {
        Some(front) => front
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .settings_seen_from(&stored, seen_from),
        None => stored,
    }
}

/// The application `front` came to the front (`None`: none, or one the
/// system doesn't name); the tray and the footer look again where that changes
/// the profile a dictation would start with, and only then.
pub fn front_seen(app: &AppHandle, settings: &AppSettings, front: Option<String>) {
    let Some(followed) = app.try_state::<FrontFollowed>() else {
        return;
    };
    let changed = followed
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .seen(settings, front);
    if changed {
        crate::tray::sync_tray(app);
    }
}

/// The line about a dictation with `settings` as it would start now.
pub fn now(app: &AppHandle, settings: &AppSettings) -> Line {
    let place = place_now(app, settings);
    let (text_to, text_fallback) = place
        .as_ref()
        .map(|place| {
            let text = text_goes_now(app, settings, Some(place));
            (
                danywhere_core::words_go::line_recipients(place, &text),
                danywhere_core::words_go::line_fallback(place, &text),
            )
        })
        .unwrap_or_default();
    Line {
        place,
        text_to,
        text_fallback,
        server_offer: server_offer_now(app, settings),
    }
}

/// The models the server `settings` choose writes text with, by their
/// catalog ids, while a session with it is open.
fn server_offer_now(app: &AppHandle, settings: &AppSettings) -> Option<Vec<String>> {
    let chosen = crate::chosen_server::ChosenLink::of(app, settings.server_kind)?;
    let link = chosen.link();
    link.wanted().then(|| link.offer()).flatten().map(|offer| {
        offer
            .into_iter()
            .filter(|model| model.whole)
            .map(|model| model.id)
            .collect()
    })
}

/// What the page Models shows above and beside its list
/// (`danywhere_core::model_places`): the footer's line for a dictation
/// with `settings`, the server's group and why this computer transcribes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct ModelPlaces {
    /// Where a dictation with the model `settings` select is transcribed
    /// now, as the footer's line says it ([`Line::place`]).
    pub place: Option<DictationPlace>,
    /// Whom the line names as getting the text ([`Line::text_to`]).
    pub text_to: Vec<LineRecipient>,
    /// The server in use, and the models it writes text with; `None`
    /// without a server in use.
    pub server: Option<danywhere_core::model_places::ServerGroup>,
    /// This computer transcribes because the server doesn't offer the
    /// model (`danywhere_core::model_places::not_offered_here`).
    pub not_offered: bool,
    /// The models the app lists only for a server, since it doesn't offer
    /// them for download (`ModelManager::know_for_server`): never "to
    /// download".
    pub server_only: Vec<String>,
}

/// What the page Models shows for a dictation with `settings`. A model of
/// the server's that the app's list doesn't hold yet (one the app doesn't
/// offer for download) is listed from now on without files
/// (`ModelManager::know_for_server`), as choosing it would list it; one
/// the catalog doesn't describe is left out.
pub fn model_places(app: &AppHandle, settings: &AppSettings) -> ModelPlaces {
    let line = now(app, settings);
    let chosen = crate::chosen_server::ChosenLink::of(app, settings.server_kind);
    let link = chosen.as_ref().map(|chosen| chosen.link());
    let mut server = danywhere_core::model_places::server_group(
        settings,
        link,
        crate::chosen_server::credential(app, settings),
    );
    if let (Some(group), Some(models)) = (server.as_mut(), app.try_state::<Arc<ModelManager>>()) {
        if let Some(ids) = group.models.as_mut() {
            ids.retain(|id| models.know_for_server(id).is_some());
        }
    }
    let server_only = app
        .try_state::<Arc<ModelManager>>()
        .map(|models| {
            models
                .get_available_models()
                .into_iter()
                .filter(|model| {
                    !model.is_custom
                        && danywhere_core::catalog::catalog_id(&model.id)
                            .is_some_and(|id| !danywhere_core::model_selection::is_offered(id))
                })
                .map(|model| model.id)
                .collect()
        })
        .unwrap_or_default();
    ModelPlaces {
        server_only,
        not_offered: danywhere_core::model_places::not_offered_here(
            line.place.as_ref(),
            link,
            &settings.selected_model,
        ),
        place: line.place,
        text_to: line.text_to,
        server,
    }
}

/// The way of the names' check of a dictation with `settings` as it would
/// start now, where it goes through a server
/// (`words_go::TextGoes::name_check_through_server`).
pub fn name_check_through_server_now(
    app: &AppHandle,
    settings: &AppSettings,
) -> Option<danywhere_core::words_go::TextTo> {
    text_goes_now(app, settings, place_now(app, settings).as_ref())
        .name_check_through_server()
        .cloned()
}

/// Where the text of a dictation with `settings` goes as it would start
/// now, its speech going to `place`, with what the server in use offers
/// for post-processing now: the server gets the audio where `place` is
/// the server's (`words_go::speech_at_server`; not while there is nothing
/// to say of the speech), as the check of the names asks it
/// (`word_list_check::ServerSide`).
pub fn text_goes_now(
    app: &AppHandle,
    settings: &AppSettings,
    place: Option<&DictationPlace>,
) -> TextGoes {
    let server = ServerSide {
        offer: crate::app_ports::word_list_check::server_offer(app, settings),
        heard_there: place.is_some_and(danywhere_core::words_go::speech_at_server),
        shut_out: crate::chosen_server::shut_out(app, settings),
    };
    danywhere_core::words_go::text_goes(
        settings,
        &server,
        Asked::Now {
            // As whoever writes the transcript gives them to the model
            // (`words_go::sign::text_of_run`).
            takes_vocabulary: if server.heard_there {
                server_takes_vocabulary(app, settings)
            } else {
                takes_vocabulary(app, settings)
            },
        },
    )
}

/// Whether the model `settings` select takes the word lists as vocabulary:
/// such a model gets no check of the names. One that isn't known is taken
/// as one that doesn't, so neither the line nor the overlay's ➤ ever leaves
/// the check out where it may run.
fn takes_vocabulary(app: &AppHandle, settings: &AppSettings) -> bool {
    app.try_state::<Arc<ModelManager>>()
        .and_then(|models| models.get_model_info(&settings.selected_model))
        .is_some_and(|info| info.supports_vocabulary)
}

/// Whether the server in use gives the model `settings` select the word
/// lists: a Sharplight server whose map says that the model takes a prompt.
/// One that isn't known is taken as one that doesn't, as in
/// [`takes_vocabulary`].
fn server_takes_vocabulary(app: &AppHandle, settings: &AppSettings) -> bool {
    crate::app_ports::first_terms::server_takes_prompt(app, settings).unwrap_or(false)
}

/// Where a dictation with the model `settings` select is transcribed now;
/// `None` while there is nothing to say.
/// A model this computer keeps back for a while after the server refused it
/// (`TranscriptionManager::kept_back`) is this computer's meanwhile.
pub fn place_now(app: &AppHandle, settings: &AppSettings) -> Option<DictationPlace> {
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
    let files = models
        .as_ref()
        .is_some_and(|models| models.get_model_path(id).is_ok());
    let files_here = runs_here && files;
    rule(
        chosen.as_ref().map(|chosen| chosen.link()),
        &SelectedModel {
            id,
            name: name
                .as_deref()
                .unwrap_or(danywhere_core::model_choice::model_of(id)),
            files_here,
            files_idle: files && !runs_here,
        },
        crate::chosen_server::credential(app, settings),
    )
}

/// The sign's port in the app: asked with the link to the server the
/// settings choose, the model's files and who holds it now; told as
/// `ServerSignChanged`.
pub struct AppSign<'a>(&'a AppHandle);

/// The overlay's sign of a server as this app asks and tells it, for the
/// dictation state's run of audio (`DictationState::dictation_profile`).
pub fn sign_port(app: &AppHandle) -> AppSign<'_> {
    AppSign(app)
}

impl SignPort for AppSign<'_> {
    fn sign_for(&self, settings: &AppSettings, dictation: bool) -> Option<ServerSign> {
        let app = self.0;
        let transcription = app.try_state::<Arc<TranscriptionManager>>();
        sign_with(
            transcription.as_ref().map(|state| state.inner().as_ref()),
            dictation,
            |holder, sent| {
                ask(app, settings, |link, model, credential| {
                    danywhere_core::server_sign::of(settings, link, model, credential, holder, sent)
                })
            },
        )
    }

    fn text_for(
        &self,
        settings: &AppSettings,
        post_process: bool,
        audio: Option<&ServerSign>,
        without_word_lists: bool,
    ) -> TextGoes {
        let app = self.0;
        danywhere_core::words_go::sign::text_of_run(
            settings,
            crate::app_ports::word_list_check::server_offer(app, settings),
            crate::chosen_server::shut_out(app, settings),
            post_process,
            audio,
            !without_word_lists && takes_vocabulary(app, settings),
            !without_word_lists && server_takes_vocabulary(app, settings),
        )
    }

    fn tell(&self, signs: &Signs) -> bool {
        let event = ServerSignChanged {
            sign: signs.server.clone(),
            text: signs.text.clone(),
        };
        if let Err(e) = event.emit(self.0) {
            warn!("Failed to send ServerSignChanged: {e}");
            return false;
        }
        true
    }

    fn show_profile(&self, profile: Option<&danywhere_core::app_profiles::OverlayProfile>) {
        crate::overlay::show_dictation_profile(self.0, profile.cloned());
    }
}

/// [`AppSign::sign_for`] with the transcription manager the app holds
/// (`None` before it is made): who holds the model, and what of the last
/// dictation went out, which only a dictation's run counts
/// (`server_sign::sent_for_run`), handed to `sign`.
fn sign_with(
    transcription: Option<&TranscriptionManager>,
    dictation: bool,
    sign: impl FnOnce(&Holder, Option<&AudioSent>) -> Option<ServerSign>,
) -> Option<ServerSign> {
    let holder = transcription.map_or(Holder::Nobody, TranscriptionManager::dictation_holder);
    let sent = danywhere_core::server_sign::sent_for_run(dictation, || {
        transcription.and_then(TranscriptionManager::audio_sent)
    });
    sign(&holder, sent.as_ref())
}

/// Something the sign follows may have changed (one of the tray's looks:
/// the link, the model's load, the settings, a notice): the overlay hears
/// the sign when it differs from what it was last told.
pub fn look_at_sign(app: &AppHandle) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .look(&AppSign(app));
}

/// The end of the dictation of recording session `session` decided whether
/// its text is post-processed: its ➤ follows, while its run is on the
/// overlay's board (`SignTold::decide_text`).
pub fn text_decided(app: &AppHandle, session: u64, post_process: bool) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .decide_text(session, post_process, &AppSign(app));
}

/// Whether the check of the names of the dictation of `session` asks
/// somebody, once its transcript said so: ➤ for the check goes where it
/// asks nobody (`SignTold::decide_name_check`).
pub fn name_check_decided(
    app: &AppHandle,
    session: u64,
    asks: bool,
    written: Option<&danywhere_core::history_versions::StepServer>,
) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .decide_name_check(session, asks, written, &AppSign(app));
}

/// The profile's provider takes the post-processing of the dictation of
/// `session` over from the server, now: its ➤ names it
/// (`SignTold::fell_back`).
pub fn fell_back(app: &AppHandle, session: u64) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .fell_back(session, &AppSign(app));
}

/// The flow or the paste thread of the dictation of `session` holds its
/// run on the overlay's board until [`sign_let_go`] (`SignTold::hold`).
pub fn sign_held(app: &AppHandle, session: u64) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .hold(session);
}

/// Lets go of what [`sign_held`] held: once neither the flow nor the paste
/// thread holds the dictation's run, its signs are over
/// (`SignTold::release`).
pub fn sign_let_go(app: &AppHandle, session: u64) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .release(session, &AppSign(app));
}

/// No dictation is under way any more: the signs of every dictation that
/// no flow or paste thread still holds are over, also those of a recording
/// cancelled before its flow held them (`SignTold::dictations_over`).
pub fn dictations_over(app: &AppHandle) {
    crate::app_ports::dictation_state(app)
        .server_sign()
        .dictations_over(&AppSign(app));
}

/// The profile's provider takes the post-processing of the redo `redo`
/// says over from the server, now: its ➤ names it, while its run is on the
/// overlay's board (`DictationState::redo_fell_back`).
pub fn redo_fell_back(app: &AppHandle, redo: RedoSign) {
    crate::app_ports::dictation_state(app).redo_fell_back(redo, &AppSign(app));
}

/// Whether the check of the names of the redo `redo` says asks somebody,
/// once its new transcript said so (`DictationState::redo_name_check`).
pub fn redo_name_check(
    app: &AppHandle,
    redo: RedoSign,
    asks: bool,
    written: Option<&danywhere_core::history_versions::StepServer>,
) {
    crate::app_ports::dictation_state(app).redo_name_check(redo, asks, written, &AppSign(app));
}

/// What the main window was last told, so that it hears only of a change,
/// and the number of the tray's look that told it: `None` before the first.
#[derive(Default)]
pub struct Announced(Mutex<Option<(u64, Line)>>);

/// Tells the main window `line`, as the tray's look number `look` found
/// it, when it differs from what it was last told. A look older than the
/// one that told it last tells nothing: looks run on several threads and
/// may end out of order. The window asks `get_dictation_place` itself when
/// it opens.
pub fn announce(app: &AppHandle, look: u64, line: &Line) {
    let Some(announced) = app.try_state::<Announced>() else {
        return;
    };
    // Held while sending, so two looks are told in their order.
    let mut last = announced.0.lock().unwrap_or_else(PoisonError::into_inner);
    if !note(&mut last, look, line) {
        return;
    }
    let event = DictationPlaceChanged {
        place: line.place.clone(),
        text_to: line.text_to.clone(),
        text_fallback: line.text_fallback.clone(),
    };
    if let Err(e) = event.emit(app) {
        warn!("Failed to send DictationPlaceChanged: {e}");
    }
}

/// Whether the tray's look number `look`, which found `place`, is to be told
/// to the main window, after what was told `last`; notes it there. A look
/// older than the newest one seen tells nothing, and neither does a place
/// the window already has.
fn note<T: PartialEq + Clone>(last: &mut Option<(u64, T)>, look: u64, place: &T) -> bool {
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
    use super::{note, sign_with, Line};
    use std::sync::Arc;

    use danywhere_core::app_paths::{AppPaths, SystemDirs};
    use danywhere_core::dictation_place::DictationPlace;
    use danywhere_core::dictation_place::SelectedModel;
    use danywhere_core::server_dictation::ServerCredential;
    use danywhere_core::server_sign::{AudioSent, ServerSign};
    use danywhere_core::settings::testing::MemoryFile;
    use danywhere_transcription::model::ModelManager;
    use danywhere_transcription::transcription::{TranscriptionHost, TranscriptionManager};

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

    /// The page Models follows the server's offer through the same event:
    /// a model added to it, or the server gone, is a change of the line
    /// the window hears, though the place itself stays.
    #[test]
    fn dictation_place_the_window_hears_a_change_of_the_servers_offer() {
        let line = |offer: Option<&[&str]>| Line {
            place: server(),
            server_offer: offer.map(|ids| ids.iter().map(|id| id.to_string()).collect()),
            ..Line::default()
        };
        let mut last = None;
        assert!(note(&mut last, 1, &line(Some(&["parakeet-ultra"]))));
        assert!(!note(&mut last, 2, &line(Some(&["parakeet-ultra"]))));
        assert!(
            note(
                &mut last,
                3,
                &line(Some(&["parakeet-ultra", "Qwen3-ASR-1.7B"]))
            ),
            "a model added"
        );
        assert!(note(&mut last, 4, &line(None)), "the server gone");
        assert!(note(&mut last, 5, &line(Some(&["parakeet-ultra"]))), "back");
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

    /// A transcription manager as the app holds it, without a speech helper
    /// or a server, in a data folder of its own.
    fn manager(data: &std::path::Path) -> TranscriptionManager {
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let settings = Arc::new(MemoryFile::default());
        let events = Arc::new(danywhere_core::events::testing::RecordingSink::default());
        let models = Arc::new(
            ModelManager::new(&paths, events.clone(), settings.clone())
                .expect("models in a folder of their own"),
        );
        TranscriptionManager::new(
            models,
            events,
            TranscriptionHost {
                settings,
                surface: Arc::new(danywhere_core::surface::testing::RecordingSurface::default()),
                notices: Arc::new(
                    danywhere_core::notice_board::testing::RecordingNotices::default(),
                ),
                is_recording: Arc::new(|| false),
                preview: None,
                recognition: None,
                server: None,
                language: None,
            },
        )
        .expect("a transcription manager without the app")
    }

    /// The sign the app's port gives with `transcription`, for a model whose
    /// files are here and no server: the rule of the core, with what
    /// `sign_with` hands it.
    fn sign(transcription: &TranscriptionManager, dictation: bool) -> Option<ServerSign> {
        let settings = danywhere_core::settings::get_default_settings();
        sign_with(Some(transcription), dictation, |holder, sent| {
            danywhere_core::server_sign::of(
                &settings,
                None,
                &SelectedModel {
                    id: "parakeet-tdt-0.6b-v3",
                    name: "Parakeet V3",
                    files_here: true,
                    files_idle: false,
                },
                ServerCredential::Nothing,
                holder,
                sent,
            )
        })
    }

    #[test]
    fn app_sign_a_run_outside_a_dictation_counts_none_of_the_last_dictations_audio() {
        let data = tempfile::tempdir().expect("a data folder");
        let transcription = manager(data.path());
        transcription.dictation_begins();
        transcription.dictation_named(7);
        transcription.note_audio_sent(Some("Our server".to_string()));
        assert_eq!(
            transcription.audio_sent(),
            Some(AudioSent {
                name: Some("Our server".to_string())
            }),
            "the last dictation's audio went to the server"
        );

        let mut handed = Vec::new();
        sign_with(Some(&transcription), false, |_, sent| {
            handed.push(sent.cloned());
            None
        });
        sign_with(Some(&transcription), true, |_, sent| {
            handed.push(sent.cloned());
            None
        });
        assert_eq!(
            handed,
            vec![
                None,
                Some(AudioSent {
                    name: Some("Our server".to_string())
                })
            ],
            "only a dictation's run counts what of the dictation went out"
        );

        assert_eq!(
            sign(&transcription, false),
            None,
            "a redo that runs here alone shows no cloud with an arrow"
        );
        assert!(
            matches!(
                sign(&transcription, true),
                Some(ServerSign::PartlySent { .. })
            ),
            "the dictation itself keeps saying that a part went out"
        );
    }

    #[test]
    fn app_sign_without_a_transcription_manager_nobody_holds_and_nothing_went_out() {
        let mut handed = None;
        sign_with(None, true, |holder, sent| {
            handed = Some((
                matches!(holder, danywhere_core::server_sign::Holder::Nobody),
                sent.cloned(),
            ));
            None
        });
        assert_eq!(handed, Some((true, None)));
    }
}
