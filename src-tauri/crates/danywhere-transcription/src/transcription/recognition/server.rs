//! A server as the engine that holds the dictation's model: asking it to take
//! the model, its runs, the way back to this computer, and what History says
//! of the server's part in a text. The rules are told in `recognition`.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{info, warn};

use super::helper::sharplight_info;
use super::here_too::Asked;
use super::{lock, LOAD_LIMIT};
use crate::cancels::CancelMark;
use crate::engine_types::{Decoded, EngineError, LoadSpec, LoadedInfo, RunOptions, Transcript};
use crate::transcription::TranscriptionManager;
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::{Engine, LoadRequest, Loaded, RunAhead, RunError, RunRequest};
use danywhere_core::server_sign::{AudioSent, Holder};
use danywhere_core::speech_server::{ServerDown, ServerRecognition};

/// A model a DanyWhere server holds: what it reads as meanwhile, and what
/// this computer loads when the server hands it back.
#[derive(Clone)]
pub(super) struct ServerHeld {
    pub(super) info: LoadedInfo,
    pub(super) spec: LoadSpec,
    pub(super) model_id: String,
    pub(super) model: ModelInfo,
    /// The server's name when it took the model, for what History says of
    /// the texts it writes.
    pub(super) name: Option<String>,
    /// DanyWhere: the model runs on this computer too, which can take it
    /// back; where it doesn't (no files here, or no speech models run
    /// here), the server alone holds it
    /// (`danywhere_core::server_dictation`).
    pub(super) runs_here: bool,
    /// The server wants the model told the language wherever the app can
    /// tell it (`danywhere_core::recognition::Loaded::needs_language`).
    pub(super) needs_language: bool,
}

/// How a run that began with the model in a server ended.
pub(super) enum ServerRun {
    /// With its text, a cancel or an error of this computer's own. Boxed:
    /// a run's text with what a server had to do with it is far larger than
    /// the other variant.
    Done(Box<Result<Decoded, EngineError>>),
    /// The server didn't run it and holds the model no more: this computer
    /// has loaded it and runs the same audio. `sent`: the server got the
    /// audio, and failed the run or wasn't reached any more; not so when no
    /// session took the run, or when the model was let go of, or handed
    /// back, while the run waited.
    BackHere { sent: bool },
}

impl ServerRun {
    /// The run ended with `result`.
    fn done(result: Result<Decoded, EngineError>) -> Self {
        Self::Done(Box::new(result))
    }
}

/// Why this computer holds the model although a DanyWhere server is set,
/// where the reason lasts until the model is loaded again: no server knows
/// the model, or the server failed a run, or it wasn't reached for one.
/// History says it of every text written meanwhile ([`TranscriptionManager::server_part_here`]).
#[derive(Clone)]
pub(super) struct KeptHere {
    pub(super) part: ServerPart,
    /// The server was away (not reached, or busy): the model goes back to
    /// it once its link reaches it again
    /// ([`TranscriptionManager::server_reached_again`]). Not where the
    /// server failed a run it took, or doesn't know the model.
    pub(super) back_when_reached: bool,
    /// The server's name where it was known then (a server that failed a
    /// run may have no session to tell it any more).
    pub(super) name: Option<String>,
    /// The server refused the model's piece, or was busy, and why: the
    /// model stays here until this moment even where the link reaches the
    /// server before ([`BACK_AFTER_REFUSAL`]); `None` where nothing holds
    /// it back.
    pub(super) held_back: Option<(ServerDown, Instant)>,
}

impl KeptHere {
    /// No server is asked for the model: it is chosen for this computer, or
    /// a file of the person's own.
    pub(super) fn not_asked() -> Self {
        Self {
            part: ServerPart::NotAsked,
            back_when_reached: false,
            name: None,
            held_back: None,
        }
    }

    /// Why the model is held back here now, while it is.
    fn held_back_now(&self, now: Instant) -> Option<ServerDown> {
        self.held_back
            .filter(|(_, until)| *until > now)
            .map(|(why, _)| why)
    }
}

impl TranscriptionManager {
    /// The server's part of a load, in its turn: `Err` when no server is
    /// set, the model is none of the catalog's, or the server didn't take it. A server that is set and has no session
    /// to take the model in leaves a notice. The error says why this
    /// computer loads where that lasts until the next load ([`KeptHere`]:
    /// the server wasn't asked); `None` where no server is set, or where
    /// what the server says now gives the reason.
    pub(super) fn load_in_server(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        runs_here: bool,
    ) -> Result<LoadedInfo, Option<KeptHere>> {
        let Some(server) = self.host.server.as_ref() else {
            return Err(None);
        };
        if !server.wanted() {
            return Err(None);
        }
        // A model chosen for this computer isn't the server's to take
        // (`danywhere_core::model_choice`), and a file of the user's is none
        // a server knows.
        let Some(catalog_id) = danywhere_core::catalog::catalog_id(model_id) else {
            return Err(Some(KeptHere::not_asked()));
        };
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only: false,
            live: false,
        };
        self.load_step(LOAD_LIMIT);
        match server.engine().load(&request, LOAD_LIMIT) {
            Ok(loaded) => {
                // Only one engine holds a model: this computer's let go.
                if lock(&self.sharplight.held).take().is_some() {
                    if let Some(recognition) = &self.host.recognition {
                        recognition.engine().unload();
                    }
                }
                let info = server_info(catalog_id, &spec.path, model, &loaded);
                *lock(&self.sharplight.server) = Some(ServerHeld {
                    info: info.clone(),
                    spec: spec.clone(),
                    model_id: model_id.to_string(),
                    model: model.clone(),
                    name: server.name(),
                    runs_here,
                    needs_language: loaded.needs_language,
                });
                // The server transcribes again: what was said of it ends.
                self.host.notices.clear_matching(
                    NoticeSource::Model,
                    Some(NoticeCode::ServerDidNotTranscribe),
                );
                Ok(info)
            }
            Err(reason) if server.reachable() => {
                // It is there and doesn't offer this model: nothing failed.
                info!(
                    "The DanyWhere server doesn't take the model '{model_id}' ({reason}); \
                     this computer loads it"
                );
                Err(None)
            }
            // DanyWhere: where the model doesn't run here, nothing is said to
            // have transcribed here either.
            Err(reason) if !runs_here => {
                warn!("The server didn't take the model '{model_id}' ({reason})");
                Err(None)
            }
            Err(reason) => {
                warn!(
                    "The DanyWhere server didn't take the model '{model_id}' ({reason}); \
                     this computer loads it"
                );
                self.raise_server_did_not_transcribe();
                Err(None)
            }
        }
    }

    /// DanyWhere: whether a transcription on `model_id` is told its
    /// language because the server that runs it wants it told wherever the
    /// app can tell it (`danywhere_core::recognition::Loaded::needs_language`):
    /// the language is then planned for as with "Always"
    /// (`language_detection::policy`). The one answer for the run's plan and
    /// for what the language picker and the tray show
    /// ([`language_status`](Self::language_status)).
    ///
    /// A server that holds the model says it as its load said it, and this
    /// computer holding it tells nothing. `next_use`: asked for a
    /// transcription still to come, where the model isn't held, or is due
    /// to be loaded again: the server's map says it where the server takes
    /// the model now, as its load would then say it
    /// (`ServerRecognition::needs_language`).
    pub(in crate::transcription) fn server_tells_language(
        &self,
        model_id: &str,
        next_use: bool,
    ) -> bool {
        if let Some(held) = lock(&self.sharplight.server)
            .as_ref()
            .filter(|held| held.model_id == model_id)
        {
            return held.needs_language;
        }
        let held_here = lock(&self.sharplight.held)
            .as_ref()
            .is_some_and(|held| held.model_id == model_id);
        let load_due = self.reload_model_on_next_use.load(Ordering::Acquire);
        if !next_use || (held_here && !load_due) {
            return false;
        }
        self.host.server.as_ref().is_some_and(|server| {
            server.wanted() && server.needs_language(danywhere_core::catalog::catalog_id(model_id))
        })
    }

    /// DanyWhere: whether the model loaded now is one the server alone
    /// holds, which doesn't run here.
    pub(in crate::transcription) fn held_by_server_alone(&self) -> bool {
        lock(&self.sharplight.server)
            .as_ref()
            .is_some_and(|held| !held.runs_here)
    }

    /// DanyWhere: what History says of a text this computer writes: nothing
    /// (`None`) without a DanyWhere server set, else why this computer wrote
    /// it although one is. `sent`: the server got the audio all the same.
    ///
    /// The reason is the one that lasts until the model is loaded again
    /// ([`KeptHere`]), else what the server says now: no session with it, or
    /// a session in which it doesn't offer the model.
    pub(in crate::transcription) fn server_part_here(&self, sent: bool) -> Option<StepServer> {
        let server = self.host.server.as_ref()?;
        if !server.wanted() {
            return None;
        }
        if let Some(kept) = lock(&self.sharplight.kept_here).clone() {
            let name = kept.name.or_else(|| server.name());
            return Some(StepServer::here(name, kept.part, sent));
        }
        let part = if !server.reachable() {
            ServerPart::Unreachable
        } else {
            let current = self.get_current_model();
            let catalog_id = current
                .as_deref()
                .and_then(danywhere_core::catalog::catalog_id);
            if server.takes(catalog_id) {
                // It would take the model and wasn't asked for this text:
                // the model goes to it at its next load.
                ServerPart::NotAsked
            } else {
                ServerPart::NotOffered
            }
        };
        Some(StepServer::here(server.name(), part, sent))
    }

    /// The server has a session (again): a model this computer holds only
    /// because the server didn't take it goes back to the server at its next
    /// use. The app calls it whenever a session opens.
    pub fn server_session_opened(&self) {
        let Some(server) = &self.host.server else {
            return;
        };
        if self.holding_engine() != Some(Engine::Sharplight) {
            return;
        }
        let current = self.get_current_model();
        let catalog_id = current
            .as_deref()
            .and_then(danywhere_core::catalog::catalog_id);
        if server.takes(catalog_id) {
            info!("The DanyWhere server is there again: it takes the model at its next use");
            self.reload_model_on_next_use();
        }
    }

    /// The server's link reached it again (a Sharplight server's, whose
    /// link has no session to open): a model this computer holds only
    /// because the server wasn't reached goes back to the server at its next
    /// use: one taken back while a dictation's start found the server away
    /// ([`server_away`](Self::server_away)), one a run handed
    /// back that didn't reach the server or found it busy, and one loaded
    /// here while the server wasn't reached. A model the server failed a
    /// run of stays.
    /// Returns at once; the look runs on a thread of its own, in the
    /// manager's turn, after a load or a run that holds it: a load names
    /// its model in that turn, so a look right after it finds the model.
    pub fn server_reached_again(&self) {
        let manager = self.clone();
        let spawned = std::thread::Builder::new()
            .name("danywhere-server-back".to_string())
            .spawn(move || manager.give_back_to_server());
        if let Err(error) = spawned {
            warn!("The model can't go back to the server ({error})");
        }
    }

    /// [`server_reached_again`](Self::server_reached_again) in the
    /// manager's turn.
    pub(super) fn give_back_to_server(&self) {
        let Some(server) = self.host.server.as_ref() else {
            return;
        };
        // A server that refused the model a moment ago gets it back once
        // the pause after that is over, and only if the link still reaches
        // it then: under load, a model that went back after every
        // dictation would have each one wait and send its audio twice.
        loop {
            let until = lock(&self.sharplight.kept_here)
                .as_ref()
                .and_then(|kept| kept.held_back)
                .map(|(_, until)| until);
            match until {
                Some(until) if until > self.sharplight.pause_clock.now() => {
                    // One waits for all the news that comes meanwhile.
                    if self.sharplight.back_waits.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    self.sharplight.pause_clock.sleep_until(until);
                    self.sharplight.back_waits.store(false, Ordering::SeqCst);
                }
                _ => break,
            }
        }
        let _turn = lock(&self.sharplight.turn);
        if self.holding_engine() != Some(Engine::Sharplight) {
            return;
        }
        let back = lock(&self.sharplight.kept_here)
            .as_ref()
            .is_none_or(|kept| {
                kept.back_when_reached
                    && kept
                        .held_back_now(self.sharplight.pause_clock.now())
                        .is_none()
            });
        if !back || server.link().last_down().is_some() {
            return;
        }
        let current = self.get_current_model();
        let catalog_id = current
            .as_deref()
            .and_then(danywhere_core::catalog::catalog_id);
        if server.takes(catalog_id) {
            info!("The server is reached again: it takes the model at its next use");
            self.reload_model_on_next_use();
            self.holder_changed();
        }
    }

    /// The server's link found it unreachable or busy: a model the server
    /// holds that runs here comes back to this computer at once and is
    /// loaded while the person still speaks, so the dictation's end doesn't
    /// wait for the server; it goes back once the link reaches the server
    /// again ([`server_reached_again`](Self::server_reached_again)). Returns at once; the load runs on a thread of its
    /// own.
    pub fn server_away(&self) {
        let holds = lock(&self.sharplight.server)
            .as_ref()
            .is_some_and(|held| held.runs_here);
        if !holds {
            return;
        }
        let manager = self.clone();
        let spawned = std::thread::Builder::new()
            .name("danywhere-server-away".to_string())
            .spawn(move || manager.take_back_from_server());
        if let Err(error) = spawned {
            warn!("The model can't be taken back from the server ({error})");
        }
    }

    /// [`server_away`](Self::server_away) in the manager's
    /// turn: after a run that waits for the server, which ends at the same
    /// news and brings the model back itself.
    fn take_back_from_server(&self) {
        let Some(server) = self.host.server.as_ref() else {
            return;
        };
        let _turn = lock(&self.sharplight.turn);
        // The server came back meanwhile, or another kind is chosen.
        let away = server.link().last_down();
        if !matches!(away, Some(ServerDown::Unreachable | ServerDown::Busy)) {
            return;
        }
        let held = {
            let mut slot = lock(&self.sharplight.server);
            match slot.as_ref() {
                Some(held) if held.runs_here => slot.take(),
                _ => None,
            }
        };
        let Some(held) = held else {
            return;
        };
        warn!(
            "The server isn't reached or is busy; this computer takes the model '{}' back and \
             loads it now",
            held.model_id
        );
        // Until the model is loaded again, this computer writes the texts
        // because the server wasn't reached.
        *lock(&self.sharplight.kept_here) = Some(KeptHere {
            part: ServerPart::Unreachable,
            back_when_reached: true,
            name: held.name.clone(),
            held_back: (away == Some(ServerDown::Busy)).then(|| {
                (
                    ServerDown::Busy,
                    self.sharplight.pause_clock.now() + self.back_after_refusal(),
                )
            }),
        });
        server.engine().unload();
        self.raise_server_did_not_transcribe();
        if let Err(error) = self.load_in_helper(&held.model_id, &held.model, &held.spec) {
            warn!(
                "This computer didn't load the model '{}' it took back from the server ({error})",
                held.model_id
            );
        }
        self.holder_changed();
    }

    /// Why this computer holds the dictation's model for now although the
    /// server would take it: the server refused it a moment ago (it was
    /// busy, say), and the model goes back once [`BACK_AFTER_REFUSAL`] has
    /// passed and the link reaches the server; `None` otherwise. The tray's
    /// and the footer's line say so (`danywhere_core::dictation_place::of_kept`).
    pub fn kept_back(&self) -> Option<ServerDown> {
        if self.holding_engine() != Some(Engine::Sharplight) {
            return None;
        }
        lock(&self.sharplight.kept_here)
            .as_ref()
            .and_then(|kept| kept.held_back_now(self.sharplight.pause_clock.now()))
    }

    /// How long a model taken back from a server that refused it stays here.
    fn back_after_refusal(&self) -> Duration {
        lock(&self.sharplight.back_after_refusal).unwrap_or(BACK_AFTER_REFUSAL)
    }

    /// Tests: a model taken back from a server that refused it stays here
    /// for `pause`.
    #[cfg(test)]
    pub(in crate::transcription) fn pause_after_refusal(&self, pause: Duration) {
        *lock(&self.sharplight.back_after_refusal) = Some(pause);
    }

    /// Tests: the pause after a refusal runs on a clock the test moves
    /// through what this gives back, and lasts `pause` of it.
    #[cfg(test)]
    pub(in crate::transcription) fn pause_after_refusal_moved(
        &self,
        pause: Duration,
    ) -> std::sync::Arc<super::pause_clock::MovedPause> {
        self.pause_after_refusal(pause);
        self.sharplight.pause_clock.move_by_hand()
    }

    /// A dictation starts: nothing of its audio has gone to a server yet,
    /// its profile alone says whether it may end on this computer until
    /// another comes to the front ([`profile_in_front`](Self::profile_in_front)),
    /// and a load due at the model's next use is its own, since its start
    /// loads the model. The app calls it before the dictation's load and
    /// its live preview begin; [`dictation_named`](Self::dictation_named)
    /// follows once its recording session began.
    pub fn dictation_begins(&self) {
        *lock(&self.sharplight.under_way) = UnderWay::default();
        self.router.may_end_here.store(false, Ordering::Release);
    }

    /// The dictation under way is the recording session `session`
    /// (`danywhere_core::dictation_state::RecordingSessions`): from now on
    /// only its own runs and its live preview say that its audio went out
    /// ([`runs_of_dictation`](Self::runs_of_dictation)). The app calls it
    /// once the session began, before the live preview starts.
    pub fn dictation_named(&self, session: u64) {
        let mut under_way = lock(&self.sharplight.under_way);
        under_way.session = Some(session);
        under_way.sent = None;
    }

    /// The runs this thread asks for until the guard is dropped are the
    /// dictation `session`'s (its end's, its text section's, its spoken
    /// instruction's, its redo's for the profile of the application in
    /// front): what of their audio reaches a server counts for that
    /// dictation's sign, and only while it is the one under way. A run on a
    /// thread that names no dictation (History's "Transcribe Again", a
    /// file) counts for none.
    pub fn runs_of_dictation(&self, session: u64) -> DictationRuns<'_> {
        self.runs_for(Some(session))
    }

    /// [`runs_of_dictation`](Self::runs_of_dictation) for a redo of the
    /// last dictation for the application it is inserted into ("Paste Last
    /// Transcript", the "Insert Last Dictation" service), whose entry the
    /// dictation of recording session `session` made: its audio counts for
    /// that dictation, whose sign the overlay still shows after its end
    /// while it is the newest, and for no dictation that runs meanwhile.
    /// `None` (the entry's dictation isn't known, after a restart, say):
    /// it counts for no dictation, as History's runs.
    ///
    /// Its steps are no step of that dictation, which may still type its
    /// text, and tell nothing ([`work_step`](Self::work_step)).
    pub fn runs_of_redone(&self, session: Option<u64>) -> Option<DictationRuns<'_>> {
        session.map(|session| {
            self.runs_marked(ThreadRuns {
                owner: Some(session),
                steps: false,
            })
        })
    }

    /// [`runs_of_dictation`](Self::runs_of_dictation) for `owner`, the
    /// dictation's session; `None` for a dictation begun and not named yet.
    pub(in crate::transcription) fn runs_for(&self, owner: Option<u64>) -> DictationRuns<'_> {
        self.runs_marked(ThreadRuns { owner, steps: true })
    }

    pub(super) fn runs_marked(&self, runs: ThreadRuns) -> DictationRuns<'_> {
        let thread = std::thread::current().id();
        let before = lock(&self.sharplight.dictation_runs).insert(thread, runs);
        DictationRuns {
            manager: self,
            before,
        }
    }

    /// The dictation under way, as its runs and its live preview name it:
    /// its session, or `None` while it isn't named yet.
    pub(in crate::transcription) fn dictation_under_way(&self) -> Option<u64> {
        lock(&self.sharplight.under_way).session
    }

    /// A load is due at the model's next use from now on
    /// ([`reload_model_on_next_use`](Self::reload_model_on_next_use)): the
    /// dictation under way, whose start loaded the model already, keeps
    /// what it holds unless it loads again at its end; the next one loads.
    pub(in crate::transcription) fn load_due_for_the_next(&self) {
        lock(&self.sharplight.under_way).due_is_next = true;
    }

    /// Who holds the model as the sign of the dictation under way asks it
    /// (`danywhere_core::server_sign`): [`holder`](Self::holder), but a
    /// load due at the model's next use counts only where it was due
    /// before the dictation began, since a later one is the next
    /// dictation's (the server was reached again while this one was
    /// computed here, say). A load under way counts in any case: the
    /// dictation's own, at its end, may take the model to the server
    /// after all.
    pub fn dictation_holder(&self) -> Holder {
        let due = self.reload_model_on_next_use.load(Ordering::Acquire)
            && !lock(&self.sharplight.under_way).due_is_next;
        self.holder_or_loading(due)
    }

    /// Whether audio of the dictation under way went to a server, and to
    /// which: the overlay says so until the dictation ends, also once this
    /// computer took it over (`danywhere_core::server_sign`). Only its own
    /// runs and live preview count.
    pub fn audio_sent(&self) -> Option<AudioSent> {
        lock(&self.sharplight.under_way).sent.clone()
    }

    /// Tests without a server: audio of the dictation under way went to the
    /// server named `name`, as a run or its live preview notes it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn note_audio_sent(&self, name: Option<String>) {
        let owner = self.dictation_under_way();
        self.audio_went_out(owner, false, name);
    }

    /// Audio of the dictation under way went to the server, or goes there
    /// from now on (its preview): the first time, the overlay's sign looks
    /// again where `look`. A run's end doesn't: one with a text leaves the
    /// server's cloud as it is, and one without looks again once this
    /// computer holds the model, so nothing is added to the way of a text.
    /// `held_by`: the name of the server that held the model, which a run
    /// knows after the connection went, when the link names none.
    /// `owner`: the dictation whose audio it is (its session, `None` for
    /// one not named yet); nothing is noted unless it is the one under way.
    pub(in crate::transcription) fn audio_went_out(
        &self,
        owner: Option<u64>,
        look: bool,
        held_by: Option<String>,
    ) {
        let name = self
            .host
            .server
            .as_ref()
            .and_then(|server| server.name())
            .or(held_by);
        {
            let mut under_way = lock(&self.sharplight.under_way);
            if under_way.session != owner || under_way.sent.is_some() {
                return;
            }
            under_way.sent = Some(AudioSent { name });
        }
        if look {
            self.holder_changed();
        }
    }

    /// The model went from the server to this computer: the tray's line and
    /// the overlay's sign (`danywhere_core::server_sign`) look again. No
    /// load event says so, as this load is none the frontend waits for.
    fn holder_changed(&self) {
        self.host.surface.refresh_tray();
    }

    /// Says that the server didn't transcribe and this computer did, and
    /// why: the reason a dictation without the model's files names
    /// (`ServerRecognition::reason`), as its id in the notice's detail. Once
    /// the link's ask that the failure started has answered, so that the
    /// reason is the one the tray's and the footer's line name; nothing
    /// waits for it. Not on the overlay: the dictation it is about goes on
    /// there.
    fn raise_server_did_not_transcribe(&self) {
        let Some(server) = self.host.server.clone() else {
            return;
        };
        let notices = self.host.notices.clone();
        let link = server.clone();
        link.link().once_settled(Box::new(move || {
            notices.raise_without_overlay(
                Notice::new(NoticeCode::ServerDidNotTranscribe, NoticeSource::Model)
                    .with_detail(server.reason().id().to_string()),
            );
        }));
    }

    /// A run of a transcription that began at `mark`, while a server holds
    /// the model, in its turn. `ahead`: what it was sent of the audio while
    /// it was spoken.
    pub(super) fn run_in_server(
        &self,
        server: &Arc<ServerRecognition>,
        mark: CancelMark,
        pcm: &[f32],
        ahead: Option<Box<dyn RunAhead>>,
        run: &RunOptions,
    ) -> ServerRun {
        let _turn = lock(&self.sharplight.turn);
        // Let go of, or handed back, while this run waited.
        let Some(held) = lock(&self.sharplight.server).clone() else {
            return ServerRun::BackHere { sent: false };
        };
        if self.cancels.since(mark) {
            return ServerRun::done(Err(EngineError::Cancelled));
        }
        let seconds = pcm.len() as f64 / 16_000.0;
        // The word lists go along where the server gives them to the model
        // ([`server_info`]), and never to one that doesn't, even if the run
        // was set up while this computer held the model. No translating.
        let request = RunRequest {
            language: run.language.clone(),
            vocabulary: if held.info.supports_vocabulary {
                run.vocabulary.clone()
            } else {
                Vec::new()
            },
            only_there: !held.runs_here,
            ..Default::default()
        };
        // A connection that is gone ends the run far sooner.
        let limit = danywhere_core::helper_rescue::server_run_limit(pcm.len());
        // What the server had to do with a run that gave no text: it had the
        // run and failed it, or it wasn't reached, with or without the audio.
        // `here`: what this computer gave that ran the piece beside a server
        // that didn't answer it; `unanswered`: the server still hadn't then.
        let (asked, here, unanswered) = match self
            .ask_server_then_here_too(server, &held, mark, ahead, pcm, &request, limit, run)
        {
            Asked::There(answer) => (answer, None, false),
            Asked::Here { decoded, there } => {
                let unanswered = there.is_none();
                // As for a run that ended at its limit: a server that hangs
                // can't be told from one the audio reached.
                let there = there.unwrap_or_else(|| RunError::Unreachable {
                    reason: "it hadn't answered when this computer had".to_string(),
                    sent: true,
                });
                (Err(there), Some(decoded), unanswered)
            }
        };
        if matches!(
            asked,
            Ok(_)
                | Err(RunError::Failed(_) | RunError::TimedOut(_))
                | Err(RunError::Unreachable { sent: true, .. })
        ) {
            // Only a dictation's run counts for its sign; History's
            // doesn't.
            if let Some(owner) = self.dictation_of_this_thread() {
                self.audio_went_out(owner, false, held.name.clone());
            }
        }
        let (reason, part, sent) = match asked {
            Ok(text) => {
                // DanyWhere: the server had the audio, whatever follows.
                self.audio_reached_server(StepServer::ran(held.name.clone()));
                // A cancel that came too late to stop the run still drops
                // its text.
                if self.cancels.since(mark) {
                    return ServerRun::done(Err(EngineError::Cancelled));
                }
                return ServerRun::done(Ok(Decoded {
                    transcript: Transcript {
                        text: text.text,
                        language: text.language,
                    },
                    server: Some(StepServer::ran(held.name.clone())),
                    last: text.last,
                }));
            }
            Err(RunError::Cancelled) => return ServerRun::done(Err(EngineError::Cancelled)),
            Err(RunError::Failed(reason) | RunError::TimedOut(reason)) => {
                (reason, ServerPart::Failed, true)
            }
            Err(RunError::Unreachable { reason, sent }) => (reason, ServerPart::Unreachable, sent),
        };
        // DanyWhere: a server that got the audio and gave no text got the
        // recording all the same (`danywhere_core::sent_recording`).
        if sent {
            self.audio_reached_server(StepServer::here(held.name.clone(), part, true));
        }
        // Where this computer ran the piece already, it holds the model from
        // here on, also when a cancel drops the text only now.
        if here.is_none() && self.cancels.since(mark) {
            return ServerRun::done(Err(EngineError::Cancelled));
        }
        // DanyWhere: where the model doesn't run here, nothing runs the audio
        // here, and nothing says that this computer did: the dictation fails, its
        // recording waits in History, and its end says why. The server
        // lets go, so that the next use asks it again.
        if !held.runs_here {
            warn!(
                "The server didn't run {seconds:.1} s of audio ({reason}); the model doesn't \
                 run on this computer"
            );
            *lock(&self.sharplight.server) = None;
            server.engine().unload();
            self.forget_model_if_engine_dropped(&held.model_id, &reason);
            return ServerRun::done(Err(EngineError::ServerNeeded {
                model: held.model_id,
            }));
        }
        warn!(
            "The DanyWhere server didn't run {seconds:.1} s of audio ({reason}); \
             this computer holds the model now and runs the same audio"
        );
        *lock(&self.sharplight.server) = None;
        // Until the model is loaded again, this computer writes the texts
        // for the reason this run gave: the server failed it, or wasn't
        // reached. A server that wasn't reached, refused the piece (busy,
        // a page in between, a token refused) or was found away meanwhile
        // (the start's ask that found it busy while the piece was on its
        // way) gets the model back once its link reaches it again; one that
        // took the piece and failed it doesn't. A refusal, or a busy
        // server, holds the model here for a while first; so does one that
        // left the piece unanswered while its link still answers, which
        // reads as busy.
        let link = server.link();
        let refused = link.refused_piece();
        let down = link.last_down();
        let back_when_reached =
            part == ServerPart::Unreachable || refused.is_some() || down.is_some();
        let held_back = refused
            .or(down.filter(|down| *down == ServerDown::Busy))
            .or((unanswered && down.is_none()).then_some(ServerDown::Busy))
            .map(|why| {
                (
                    why,
                    self.sharplight.pause_clock.now() + self.back_after_refusal(),
                )
            });
        *lock(&self.sharplight.kept_here) = Some(KeptHere {
            part,
            back_when_reached,
            name: held.name.clone(),
            held_back,
        });
        server.engine().unload();
        self.raise_server_did_not_transcribe();
        if let Some(decoded) = here {
            self.holder_changed();
            if unanswered {
                // The link may never lose this server, so no news of it
                // gives the model back: the end of the pause does.
                self.server_reached_again();
            }
            if self.cancels.since(mark) {
                return ServerRun::done(Err(EngineError::Cancelled));
            }
            return ServerRun::done(decoded.map(|decoded| Decoded {
                server: self.server_part_here(sent),
                ..decoded
            }));
        }
        let loaded = self.load_in_helper(&held.model_id, &held.model, &held.spec);
        self.holder_changed();
        if let Err(error) = loaded {
            return ServerRun::done(Err(error));
        }
        ServerRun::BackHere { sent }
    }
}

/// How long a model this computer took back from a server that refused a
/// piece of it, or was found busy, stays here before it goes back: under
/// load, a model that went back after every dictation would have each one
/// wait for the busy server, send its audio twice and load the model here
/// again.
pub(super) const BACK_AFTER_REFUSAL: Duration = Duration::from_secs(60);

/// What a model reads as while a server holds it: as while Sharplight holds
/// it ([`sharplight_info`]), which runs it there, with the server's name as
/// its device. As taking the word lists where the server's link says of the
/// load that a run's go along: a Sharplight server's does for the models its
/// map says take a prompt (Whisper), a DanyWhere server's never, since its
/// protocol gives a run its language and nothing else. Never as translating.
fn server_info(catalog_id: &str, file: &Path, model: &ModelInfo, loaded: &Loaded) -> LoadedInfo {
    let mut info = sharplight_info(Some(catalog_id), file, model, loaded);
    info.backend = "server".to_string();
    info.supports_vocabulary = loaded.takes_vocabulary;
    info.capabilities.supports_translate = false;
    // DanyWhere: a server's streams show words only; its text is a run's.
    info.capabilities.supports_streaming = false;
    info
}

/// The dictation under way, as the overlay's sign asks about it
/// (`danywhere_core::server_sign`): one at a time, the newest started.
#[derive(Default)]
pub(super) struct UnderWay {
    /// Its recording session; `None` from its start until it is named
    /// ([`TranscriptionManager::dictation_named`]).
    pub(super) session: Option<u64>,
    /// Audio of it went to a server: its preview ran there, or a run of its
    /// own reached it. `None` until then.
    pub(super) sent: Option<AudioSent>,
    /// A load due at the model's next use was marked after it began: the
    /// next dictation's, not its own.
    pub(super) due_is_next: bool,
}

/// Whose a thread's runs are ([`TranscriptionManager::runs_of_dictation`]).
#[derive(Debug, Clone, Copy)]
pub(in crate::transcription) struct ThreadRuns {
    /// The dictation whose sign they count for; `None` for one begun and
    /// not named yet.
    pub owner: Option<u64>,
    /// Whether their steps are that dictation's steps
    /// ([`TranscriptionManager::work_step`]): not for a redo of the last
    /// dictation outside it ([`TranscriptionManager::runs_of_redone`]).
    pub steps: bool,
}

/// The runs of this thread are a dictation's while this lives
/// ([`TranscriptionManager::runs_of_dictation`]).
pub struct DictationRuns<'a> {
    manager: &'a TranscriptionManager,
    /// What the thread's runs were before, put back at the end.
    before: Option<ThreadRuns>,
}

impl Drop for DictationRuns<'_> {
    fn drop(&mut self) {
        let thread = std::thread::current().id();
        let mut runs = lock(&self.manager.sharplight.dictation_runs);
        match self.before.take() {
            Some(owner) => {
                runs.insert(thread, owner);
            }
            None => {
                runs.remove(&thread);
            }
        }
    }
}

impl TranscriptionManager {
    /// The dictation this thread's runs are; `None` where they are no
    /// dictation's ([`TranscriptionManager::runs_of_dictation`]).
    pub(in crate::transcription) fn dictation_of_this_thread(&self) -> Option<Option<u64>> {
        self.runs_of_this_thread().map(|runs| runs.owner)
    }

    /// The dictation whose steps this thread's are; `None` where they are
    /// no dictation's, a redo's of the last one outside it included.
    pub(in crate::transcription) fn steps_of_this_thread(&self) -> Option<Option<u64>> {
        self.runs_of_this_thread()
            .filter(|runs| runs.steps)
            .map(|runs| runs.owner)
    }

    pub(super) fn runs_of_this_thread(&self) -> Option<ThreadRuns> {
        lock(&self.sharplight.dictation_runs)
            .get(&std::thread::current().id())
            .copied()
    }
}
