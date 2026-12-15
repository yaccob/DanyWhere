//! DanyWhere: the dictation's model in one of three engines. Every model runs
//! in the transcription worker (transcribe.cpp). With the setting
//! `recognition_through_sharplight` the helper `danywhere-live-host` on
//! Sharplight holds a model the core's rule names instead and runs its
//! recordings (`danywhere_core::recognition`). Here the manager chooses,
//! loads, runs and lets go:
//!
//! - **One engine holds the model.** The worker lets go of its own and has
//!   exited before the helper loads; a helper that still holds a model ends
//!   before the worker loads.
//! - **The way back is silent.** A model the helper doesn't load is loaded by
//!   the worker as it always was. A run the helper fails is run again by the
//!   worker with the same audio, and so is every run after it until the model
//!   is loaded again. Each leaves one line in the log, and no dictation is
//!   lost.
//! - **A helper that hangs costs a dictation seconds, not minutes.** The
//!   rule hands the helper only a model it is prepared for, so that load
//!   gets a short limit of its own (`PREPARED_LOAD_LIMIT`), and so does the
//!   model's second load in a run that has to start the helper again. Only a
//!   load that names its engine (`--engine sharplight`) keeps the worker's.
//! - **A cancel is no failure.** It ends the helper's process as it ends the
//!   worker, the run reports that it was cancelled, and nothing runs it again.
//! - **Whisper keeps what the worker gives it.** Its runs in the helper carry
//!   the word lists (the helper makes the model's prompt of them), the wish
//!   to translate where the model does, and a second try at what looks
//!   failed, as whisper.cpp decodes out of the box. Only where the helper
//!   says it passes these on: an older helper gets a run's language alone.
//!   And as the worker, it gets the recording whole, up to the nine minutes
//!   the helper takes in one frame (`PieceLimits::SHARPLIGHT_WHISPER`), here
//!   as on a server: in DanyWhere's pieces of 30 s it left out a passage.
//! - **A server set in the settings comes first.** A DanyWhere server that
//!   offers the model holds it (`danywhere_core::speech_server`), and this
//!   computer loads nothing. A server that doesn't answer when the model is
//!   loaded, or fails a run, hands the model to this computer, which loads it
//!   as it did before there were servers and runs the same audio; a notice
//!   says so, because the text came from another place than the one set up.
//!   Once the server has a session again, the model goes back to it at its
//!   next use.
//! - **One at a time, in the order they came.** A load, a run and an unload
//!   of the helper never cut into each other, as the worker's queue sees to
//!   for the worker: an unload asked for during a run waits for it instead of
//!   ending its process.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::Duration;

use crate::engine_types::{Accelerator, Capabilities, RunOptions, Task, Transcript};
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use danywhere_core::decode_policy::{piece_limits, whole_limits, PieceLimits, PieceModel};
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::{
    Engine, LoadRequest, Loaded, RunAhead, RunError, RunRequest, SharplightRecognition, Switch,
    Switches, Unavailable, Wish,
};
use danywhere_core::speech_server::ServerRecognition;
use log::{info, warn};
use serde::Serialize;
use specta::Type;

use super::TranscriptionManager;
use crate::engine_supervisor::{
    run_deadline, CancelMark, Decoded, EngineError, EngineSupervisor, LoadSpec, LoadedInfo,
    Unloading,
};

/// How long a load may take that nothing says the helper is prepared for:
/// one a run without a window names Sharplight for (`--engine`), which may
/// be the helper's first with the model, and a DanyWhere server's. The
/// worker's own limit for a load; a first start that compiles its kernels
/// stays far below it.
const LOAD_LIMIT: Duration = Duration::from_secs(180);

/// How long the helper may take to load a model the settings hand it: the
/// rule admits a model only once the helper is prepared for it, so this load
/// compiles nothing. A helper that hangs keeps a dictation waiting this long
/// and no longer before the worker loads the model, and a run that has to
/// start the helper again gives the model the same (`speech_host::whole`).
///
/// Measured on an M1 Pro: a prepared model loads in 0.4 s (Parakeet Ultra)
/// to 2.8 s (Whisper Large v3 Turbo, the computer busy), one the helper
/// isn't prepared for in 8 to 10 s. The limit is seven times the longest of
/// the first and twice the longest of the second, so that a load which has
/// to compile once more still counts as one that worked. No shorter: two
/// loads in a row that miss it leave everything to the worker until the app
/// starts again.
const PREPARED_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// The longest piece the helper is asked to run: nine minutes of 16 kHz
/// audio. It ends its process on a frame of ten minutes or more, header
/// included, so a longer piece would go to the worker without asking. No
/// recording comes as one: whatever the engine that holds the model takes no
/// more of is cut ([`TranscriptionManager::whole_limits`]).
const MAX_RUN_SAMPLES: usize = 16_000 * 60 * 9;

/// The transcription worker's side of a model: what the manager asks of the
/// [`EngineSupervisor`] to load, hold, let go of and run it. A trait so that
/// the way back from Sharplight (the worker loads the model and runs the same
/// audio) is tested without a worker process; the app's is the supervisor
/// itself, each call passed on unchanged.
pub(super) trait WorkerEngine: Send + Sync {
    /// [`EngineSupervisor::load`].
    fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError>;
    /// [`EngineSupervisor::loaded`].
    fn loaded(&self) -> Option<LoadedInfo>;
    /// [`EngineSupervisor::unload`].
    fn unload(&self) -> Unloading;
    /// [`EngineSupervisor::transcribe_since`].
    fn transcribe_since(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: RunOptions,
    ) -> Result<Decoded, EngineError>;
}

impl WorkerEngine for EngineSupervisor {
    fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError> {
        EngineSupervisor::load(self, spec)
    }

    fn loaded(&self) -> Option<LoadedInfo> {
        EngineSupervisor::loaded(self)
    }

    fn unload(&self) -> Unloading {
        EngineSupervisor::unload(self)
    }

    fn transcribe_since(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: RunOptions,
    ) -> Result<Decoded, EngineError> {
        EngineSupervisor::transcribe_since(self, mark, pcm, run)
    }
}

/// A model in the helper: what it reads as while it is loaded there, and what
/// the worker loads when a run sends it back.
#[derive(Clone)]
struct Held {
    info: LoadedInfo,
    spec: LoadSpec,
}

/// A model a DanyWhere server holds: what it reads as meanwhile, and what
/// this computer loads when the server hands it back.
#[derive(Clone)]
struct ServerHeld {
    info: LoadedInfo,
    spec: LoadSpec,
    model_id: String,
    model: ModelInfo,
    /// The server's name when it took the model, for what History says of
    /// the texts it writes.
    name: Option<String>,
    /// DanyWhere: the model's files are on this computer, so it can take
    /// the model back; without them the server alone holds it
    /// (`danywhere_core::server_dictation`).
    files_here: bool,
    /// The server wants the model told the language wherever the app can
    /// tell it (`danywhere_core::recognition::Loaded::needs_language`).
    needs_language: bool,
}

/// How a run that began with the model in a server ended.
enum ServerRun {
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
/// where the reason lasts until the model is loaded again: the load was this
/// computer's by its own words, or the server failed a run, or it wasn't
/// reached for one. History says it
/// of every text written meanwhile ([`TranscriptionManager::server_part_here`]).
#[derive(Clone)]
struct KeptHere {
    part: ServerPart,
    /// The server's name where it was known then (a server that failed a
    /// run may have no session to tell it any more).
    name: Option<String>,
}

/// What Sharplight and a server hold for the manager, and whose turn it is
/// to ask them.
#[derive(Default)]
pub(super) struct SharplightSide {
    /// The model the helper holds; `None` while the worker holds the model,
    /// a server, or nobody.
    held: Mutex<Option<Held>>,
    /// The model a DanyWhere server holds; `None` while this computer holds
    /// it, or nobody.
    server: Mutex<Option<ServerHeld>>,
    /// Why this computer holds the model although a server is set, where
    /// that lasts until the next load; `None` otherwise.
    kept_here: Mutex<Option<KeptHere>>,
    /// The engine one run without a window names for its loads (`--engine`).
    forced: Mutex<Option<Engine>>,
    /// Held for each load, run and unload of the helper: they come one at a
    /// time, in the order they were asked for.
    turn: Mutex<()>,
    /// Counts the loads. An unload that had to wait for its turn leaves the
    /// helper alone when a load came since it was asked for: that load
    /// brought a model of its own.
    loads: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An unload of both engines under way ([`TranscriptionManager::let_go`]).
/// The model reads as unloaded already; dropping this waits for nothing.
pub(super) struct LettingGo {
    worker: Unloading,
    /// The helper's unload, where it had to wait for a load or run.
    helper: Option<thread::JoinHandle<()>>,
}

impl LettingGo {
    /// Waits until the worker has exited and the helper is let go, which
    /// frees all of the model's memory (e.g. before its file is deleted).
    pub(super) fn wait(self) {
        self.worker.wait();
        if let Some(helper) = self.helper {
            let _ = helper.join();
        }
    }
}

/// What the settings say under the switches `recognition_through_sharplight`
/// and `whisper_through_sharplight`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct RecognitionState {
    /// The model it is about: the loaded one, else the selected one.
    pub model_id: String,
    /// Why Sharplight wouldn't take that model now, were the setting
    /// `recognition_through_sharplight` on; `None` when it would.
    pub unavailable: Option<Unavailable>,
    /// The same for the setting `whisper_through_sharplight`: a model that
    /// isn't one of Whisper's is another model there.
    pub whisper_unavailable: Option<Unavailable>,
    /// The engine that holds a model now; `None` while none is loaded.
    pub holding: Option<Engine>,
    /// Whether Sharplight's recognition has run on this kind of computer
    /// (`danywhere_core::recognition::TRIED_ON`); where it hasn't, the rows
    /// say that nobody has tried it there yet.
    pub tried_here: bool,
}

impl TranscriptionManager {
    /// What the settings say under the switches: about the loaded model,
    /// or, while none is loaded, about `selected` (the stored choice).
    pub fn recognition_state(&self, selected: &str) -> RecognitionState {
        let model_id = self
            .get_current_model()
            .unwrap_or_else(|| selected.to_string());
        RecognitionState {
            unavailable: self.sharplight_unavailable(&model_id),
            whisper_unavailable: self.whisper_unavailable(&model_id),
            holding: self.holding_engine(),
            tried_here: self
                .host
                .recognition
                .as_ref()
                .is_some_and(|recognition| recognition.tried_here()),
            model_id,
        }
    }

    /// The loaded model, whichever engine holds it. A snapshot; never waits.
    pub(super) fn loaded_info(&self) -> Option<LoadedInfo> {
        if let Some(held) = lock(&self.sharplight.server).as_ref() {
            return Some(held.info.clone());
        }
        if let Some(held) = lock(&self.sharplight.held).as_ref() {
            return Some(held.info.clone());
        }
        self.worker.loaded()
    }

    /// Names the engine of the loads that follow, whatever the setting and
    /// the rule say, or with `None` leaves it to them again: for one run
    /// without a window that measures an engine (`--engine`). A model loaded
    /// before stays where it is.
    pub fn force_engine(&self, engine: Option<Engine>) {
        *lock(&self.sharplight.forced) = engine;
    }

    /// The engine that holds the model now; `None` while no model is loaded.
    /// After a run Sharplight failed it is the worker.
    pub fn holding_engine(&self) -> Option<Engine> {
        if lock(&self.sharplight.server).is_some() {
            return Some(Engine::Server);
        }
        if lock(&self.sharplight.held).is_some() {
            return Some(Engine::Sharplight);
        }
        self.worker.loaded().map(|_| Engine::Worker)
    }

    /// Why Sharplight wouldn't take the model `model_id` now, were the
    /// setting on; `None` when it would. For the line under the setting.
    pub fn sharplight_unavailable(&self, model_id: &str) -> Option<Unavailable> {
        let Some(recognition) = &self.host.recognition else {
            return Some(Unavailable::NoHelper);
        };
        // A model that isn't downloaded has no file the helper was prepared
        // for.
        let path = self
            .model_manager
            .get_model_path(model_id)
            .unwrap_or_default();
        recognition
            .ready(danywhere_core::catalog::catalog_id(model_id), &path, false)
            .err()
    }

    /// Why Sharplight wouldn't take the model `model_id` now, were the
    /// setting `whisper_through_sharplight` on and no other; `None` when it
    /// would. For the line under that setting.
    pub fn whisper_unavailable(&self, model_id: &str) -> Option<Unavailable> {
        let Some(recognition) = &self.host.recognition else {
            return Some(Unavailable::NoHelper);
        };
        // A model that isn't downloaded has no file the helper was prepared
        // for.
        let path = self
            .model_manager
            .get_model_path(model_id)
            .unwrap_or_default();
        recognition
            .ready_on(
                Switch::Whisper,
                danywhere_core::catalog::catalog_id(model_id),
                &path,
            )
            .err()
    }

    /// How long the pieces of a long recording are for the engine that holds
    /// the model, and for the model it holds there: Whisper in Sharplight
    /// gets a recording of up to nine minutes whole, here as on a server,
    /// which runs it on Sharplight too.
    pub(super) fn piece_limits(&self) -> PieceLimits {
        let server = lock(&self.sharplight.server)
            .as_ref()
            .map(|held| PieceModel::of_arch(&held.info.arch));
        if let Some(model) = server {
            return piece_limits(Engine::Server, model);
        }
        let here = lock(&self.sharplight.held)
            .as_ref()
            .map(|held| PieceModel::of_arch(&held.info.arch));
        match here {
            Some(model) => piece_limits(Engine::Sharplight, model),
            None => piece_limits(Engine::Worker, PieceModel::Other),
        }
    }

    /// How a recording that isn't to be cut is cut all the same because the
    /// engine that holds the model takes no more in one run
    /// (`danywhere_core::decode_policy::whole_limits`).
    pub(super) fn whole_limits(&self) -> Option<PieceLimits> {
        whole_limits(self.holding_engine().unwrap_or(Engine::Worker))
    }

    /// Loads `spec`, the file of the model `model_id`: in a DanyWhere server
    /// that is set and offers it, else in Sharplight where the rule says so
    /// and the helper does it, else in the worker; says which. `pinned`: the
    /// load names its compute device, which only the worker knows.
    /// DanyWhere: without the model's files here (`files_here`), only the
    /// server loads it; where it doesn't, the load fails with
    /// `EngineError::ServerNeeded`, nothing of this computer's holds a model
    /// after it, and nothing is said: the dictation's end says why.
    pub(super) fn load_in_either(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: LoadSpec,
        pinned: bool,
        files_here: bool,
    ) -> Result<(LoadedInfo, Engine), EngineError> {
        {
            let _turn = lock(&self.sharplight.turn);
            self.sharplight.loads.fetch_add(1, Ordering::SeqCst);
            match self.load_in_server(model_id, model, &spec, pinned, files_here) {
                Ok(info) => {
                    *lock(&self.sharplight.kept_here) = None;
                    return Ok((info, Engine::Server));
                }
                Err(kept) => *lock(&self.sharplight.kept_here) = kept,
            }
            if files_here {
                // This computer loads: a server that still holds a model, an
                // older one, lets it go first.
                if lock(&self.sharplight.server).take().is_some() {
                    if let Some(server) = &self.host.server {
                        server.engine().unload();
                    }
                }
                if let Some(info) = self.load_in_sharplight(model_id, model, &spec, pinned) {
                    return Ok((info, Engine::Sharplight));
                }
                // The worker loads: a helper that still holds a model, an
                // older one, lets it go first.
                if lock(&self.sharplight.held).take().is_some() {
                    if let Some(recognition) = &self.host.recognition {
                        recognition.engine().unload();
                    }
                }
            }
        }
        if !files_here {
            warn!(
                "The server didn't take the model '{model_id}', whose files aren't on this \
                 computer; nothing loads it here"
            );
            // An older model of this computer's goes too: nothing reads as
            // loaded that the dictation's settings didn't choose.
            drop(self.let_go());
            return Err(EngineError::ServerNeeded {
                model: model_id.to_string(),
            });
        }
        self.worker.load(spec).map(|info| (info, Engine::Worker))
    }

    /// The server's part of a load, in its turn: `Err` when no server is
    /// set, the load is this computer's by its own words (a device, an
    /// engine named for measuring), the model is none of the catalog's, or
    /// the server didn't take it. A server that is set and has no session
    /// to take the model in leaves a notice. The error says why this
    /// computer loads where that lasts until the next load ([`KeptHere`]:
    /// the server wasn't asked); `None` where no server is set, or where
    /// what the server says now gives the reason.
    fn load_in_server(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        pinned: bool,
        files_here: bool,
    ) -> Result<LoadedInfo, Option<KeptHere>> {
        let Some(server) = self.host.server.as_ref() else {
            return Err(None);
        };
        if !server.wanted() {
            return Err(None);
        }
        let not_asked = Some(KeptHere {
            part: ServerPart::NotAsked,
            name: None,
        });
        if pinned {
            return Err(not_asked);
        }
        // A run that names an engine of this computer measures that one.
        if matches!(
            *lock(&self.sharplight.forced),
            Some(Engine::Worker | Engine::Sharplight)
        ) {
            return Err(not_asked);
        }
        // A file of the user's is no model a server knows.
        let Some(catalog_id) = danywhere_core::catalog::catalog_id(model_id) else {
            return Err(not_asked);
        };
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only: false,
            live: false,
        };
        match server.engine().load(&request, LOAD_LIMIT) {
            Ok(loaded) => {
                // Only one engine holds a model: this computer's let go.
                self.worker.unload().wait();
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
                    files_here,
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
            // DanyWhere: without the model's files nothing loads it here,
            // so nothing is said to have transcribed here either.
            Err(reason) if !files_here => {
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

    /// DanyWhere: whether a server holds the model loaded now and wants it
    /// told the language wherever the app can tell it
    /// (`danywhere_core::recognition::Loaded::needs_language`): the language
    /// is then planned for as with "Always" (`language_detection::policy`).
    pub(super) fn server_needs_language(&self) -> bool {
        lock(&self.sharplight.server)
            .as_ref()
            .is_some_and(|held| held.needs_language)
    }

    /// DanyWhere: whether the model loaded now is one the server alone
    /// holds, without its files here.
    pub(super) fn held_by_server_alone(&self) -> bool {
        lock(&self.sharplight.server)
            .as_ref()
            .is_some_and(|held| !held.files_here)
    }

    /// DanyWhere: what History says of a text this computer writes: nothing
    /// (`None`) without a DanyWhere server set, else why this computer wrote
    /// it although one is. `sent`: the server got the audio all the same.
    ///
    /// The reason is the one that lasts until the model is loaded again
    /// ([`KeptHere`]), else what the server says now: no session with it, or
    /// a session in which it doesn't offer the model.
    pub(super) fn server_part_here(&self, sent: bool) -> Option<StepServer> {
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
        if !matches!(
            self.holding_engine(),
            Some(Engine::Worker | Engine::Sharplight)
        ) {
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

    /// Says that the server didn't transcribe and this computer did. Not on
    /// the overlay: the dictation it is about goes on there.
    fn raise_server_did_not_transcribe(&self) {
        self.host.notices.raise_without_overlay(Notice::new(
            NoticeCode::ServerDidNotTranscribe,
            NoticeSource::Model,
        ));
    }

    /// A run of a transcription that began at `mark`, while a server holds
    /// the model, in its turn. `ahead`: what it was sent of the audio while
    /// it was spoken.
    fn run_in_server(
        &self,
        server: &ServerRecognition,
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
        if self.engine.cancelled_since(mark) {
            return ServerRun::done(Err(EngineError::Cancelled));
        }
        let seconds = pcm.len() as f64 / 16_000.0;
        // The protocol with a server gives a run its language and nothing
        // else: no word lists, no translating.
        let request = RunRequest {
            language: run.language.clone(),
            ..Default::default()
        };
        // The deadline of a run on a GPU; a connection that is gone ends
        // the run far sooner.
        let limit = run_deadline(true, pcm.len());
        // What the server had to do with a run that gave no text: it had the
        // run and failed it, or it wasn't reached, with or without the audio.
        let (reason, part, sent) = match self.ask_server(server, ahead, pcm, &request, limit) {
            Ok(text) => {
                // A cancel that came too late to stop the run still drops
                // its text.
                if self.engine.cancelled_since(mark) {
                    return ServerRun::done(Err(EngineError::Cancelled));
                }
                return ServerRun::done(Ok(Decoded {
                    transcript: Transcript {
                        text: text.text,
                        language: text.language,
                    },
                    cut_short: None,
                    server: Some(StepServer::ran(held.name.clone())),
                }));
            }
            Err(RunError::Cancelled) => return ServerRun::done(Err(EngineError::Cancelled)),
            Err(RunError::Failed(reason)) => (reason, ServerPart::Failed, true),
            Err(RunError::Unreachable { reason, sent }) => (reason, ServerPart::Unreachable, sent),
        };
        if self.engine.cancelled_since(mark) {
            return ServerRun::done(Err(EngineError::Cancelled));
        }
        // DanyWhere: without the model's files nothing runs the audio here,
        // and nothing says that this computer did: the dictation fails, its
        // recording waits in History, and its end says why. The server
        // lets go, so that the next use asks it again.
        if !held.files_here {
            warn!(
                "The server didn't run {seconds:.1} s of audio ({reason}); the model has no \
                 files on this computer, so nothing runs it here"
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
             this computer loads the model and runs the same audio"
        );
        *lock(&self.sharplight.server) = None;
        // Until the model is loaded again, this computer writes the texts
        // for the reason this run gave: the server failed it, or wasn't
        // reached.
        *lock(&self.sharplight.kept_here) = Some(KeptHere {
            part,
            name: held.name.clone(),
        });
        server.engine().unload();
        self.raise_server_did_not_transcribe();
        // This computer's engines, by the rule they had before there were
        // servers.
        if self
            .load_in_sharplight(&held.model_id, &held.model, &held.spec, false)
            .is_none()
        {
            if let Err(error) = self.worker.load(held.spec) {
                return ServerRun::done(Err(error));
            }
        }
        ServerRun::BackHere { sent }
    }

    /// The helper's part of a load, in its turn: `None` when the rule leaves
    /// the model with the worker or the helper didn't load it.
    fn load_in_sharplight(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        pinned: bool,
    ) -> Option<LoadedInfo> {
        let recognition = self.host.recognition.as_ref()?;
        let (wish, limit) = match *lock(&self.sharplight.forced) {
            // Nothing says the helper is prepared for a model it is named
            // for.
            Some(engine) => (Wish::Forced(engine), LOAD_LIMIT),
            // The rule hands over only a model the helper is prepared for.
            None => (
                Wish::Settings(Switches::stored(&self.stored_settings())),
                PREPARED_LOAD_LIMIT,
            ),
        };
        let catalog_id = danywhere_core::catalog::catalog_id(model_id);
        if recognition.engine_for(wish, catalog_id, &spec.path, pinned) != Engine::Sharplight {
            return None;
        }
        // Only one engine holds a model: the worker's has gone before the
        // helper loads.
        self.worker.unload().wait();
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only: spec.backend == Accelerator::Cpu,
            // DanyWhere: a model whose own stream writes the text streams
            // here too, so its live path is warmed up with it.
            live: danywhere_core::recognition::streams_in_helper(catalog_id),
        };
        match recognition.engine().load(&request, limit) {
            Ok(loaded) => {
                let info = sharplight_info(catalog_id, &spec.path, model, &loaded);
                *lock(&self.sharplight.held) = Some(Held {
                    info: info.clone(),
                    spec: spec.clone(),
                });
                Some(info)
            }
            Err(reason) => {
                warn!(
                    "Sharplight didn't load the model '{model_id}' ({reason}); \
                     the transcription worker loads it"
                );
                None
            }
        }
    }

    /// One run of a transcription that began at `mark`, by the engine that
    /// holds the model. A run Sharplight fails is the worker's from then on:
    /// it loads the model and runs the same audio. `ahead`: what a server
    /// was sent of the audio while it was spoken (`ahead`).
    pub(super) fn run_piece(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        ahead: Option<Box<dyn RunAhead>>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        // DanyWhere: whether a server got this audio and didn't run it.
        let mut sent = false;
        if let Some(server) = &self.host.server {
            if lock(&self.sharplight.server).is_some() {
                match self.run_in_server(server, mark, &pcm, ahead, run) {
                    ServerRun::Done(result) => return *result,
                    // This computer holds the model now, and runs the same
                    // audio.
                    ServerRun::BackHere { sent: got } => sent = got,
                }
            }
        }
        let mut decoded = self.run_piece_here(mark, pcm, run)?;
        decoded.server = self.server_part_here(sent);
        Ok(decoded)
    }

    /// [`run_piece`](Self::run_piece) by this computer's engines: the helper
    /// where it holds the model, else the worker.
    fn run_piece_here(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        let Some(recognition) = &self.host.recognition else {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        };
        if lock(&self.sharplight.held).is_none() {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        }
        let _turn = lock(&self.sharplight.turn);
        // Let go of, or given back to the worker, while this run waited.
        let Some(held) = lock(&self.sharplight.held).clone() else {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        };
        if self.engine.cancelled_since(mark) {
            return Err(EngineError::Cancelled);
        }
        let seconds = pcm.len() as f64 / 16_000.0;
        let reason = if pcm.len() > MAX_RUN_SAMPLES {
            "more audio in one piece than the helper takes".to_string()
        } else {
            let request = RunRequest {
                language: run.language.clone(),
                // Empty unless the model reads as taking them, and
                // translating only where it reads as doing that
                // (`sharplight_info`): the run was set up from what it reads
                // as.
                vocabulary: run.vocabulary.clone(),
                translate: matches!(run.task, Task::Translate),
                // Whisper answers audio without speech with a loop of one
                // word now and then; whisper.cpp decodes such a window
                // again out of the box, Sharplight only when asked.
                retry_failed: held.info.arch == WHISPER,
            };
            let limit = run_deadline(held.info.on_gpu, pcm.len());
            match recognition.engine().run(&pcm, &request, limit) {
                Ok(text) => {
                    // A cancel that came too late to stop the run still
                    // drops its text, as it stops the runs after it.
                    if self.engine.cancelled_since(mark) {
                        return Err(EngineError::Cancelled);
                    }
                    return Ok(Decoded {
                        transcript: Transcript {
                            text: text.text,
                            language: text.language,
                        },
                        cut_short: None,
                        // What a server had to do with it says `run_piece`.
                        server: None,
                    });
                }
                Err(RunError::Cancelled) => return Err(EngineError::Cancelled),
                Err(RunError::Failed(reason) | RunError::Unreachable { reason, .. }) => reason,
            }
        };
        if self.engine.cancelled_since(mark) {
            return Err(EngineError::Cancelled);
        }
        warn!(
            "Sharplight didn't run {seconds:.1} s of audio ({reason}); \
             the transcription worker takes the model and runs the same audio"
        );
        *lock(&self.sharplight.held) = None;
        recognition.engine().unload();
        self.worker.load(held.spec)?;
        self.worker.transcribe_since(mark, pcm, run.clone())
    }

    /// The engines' part of an unload: the model reads as unloaded at once,
    /// in whichever engine it was. Never waits.
    pub(super) fn let_go(&self) -> LettingGo {
        // A server holds its models itself: there is nothing to wait for.
        if lock(&self.sharplight.server).take().is_some() {
            if let Some(server) = &self.host.server {
                server.engine().unload();
            }
        }
        let worker = self.worker.unload();
        let held = lock(&self.sharplight.held).take().is_some();
        let helper = self
            .host
            .recognition
            .as_ref()
            .and_then(|recognition| self.let_helper_go(recognition, held));
        LettingGo { worker, helper }
    }

    /// Lets the helper go of its model now, or, while a load or run of it is
    /// under way, once that is done (`held`: it held the model when the
    /// unload was asked for).
    fn let_helper_go(
        &self,
        recognition: &Arc<SharplightRecognition>,
        held: bool,
    ) -> Option<thread::JoinHandle<()>> {
        let turn = match self.sharplight.turn.try_lock() {
            Ok(turn) => Some(turn),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        let Some(_turn) = turn else {
            let recognition = Arc::clone(recognition);
            let side = Arc::clone(&self.sharplight);
            let asked_at = side.loads.load(Ordering::SeqCst);
            return Some(thread::spawn(move || {
                let _turn = lock(&side.turn);
                // A load asked for after this unload brought its own model;
                // one that was under way has its model let go.
                if side.loads.load(Ordering::SeqCst) == asked_at {
                    *lock(&side.held) = None;
                    recognition.engine().unload();
                }
            }));
        };
        // Nothing of the helper's is under way.
        if held {
            recognition.engine().unload();
        }
        None
    }

    /// The helper's part of a cancel: ends its process if a run waits for
    /// it, which then reports that it was cancelled.
    pub(super) fn cancel_helper(&self) {
        if let Some(recognition) = &self.host.recognition {
            recognition.engine().cancel();
        }
        // A server's run ends its wait and is dropped there; no engine of
        // the server's stops for it.
        if let Some(server) = &self.host.server {
            server.engine().cancel();
        }
    }
}

/// The catalog's family of the models Sharplight decodes with a prompt (the
/// word lists) and, as whisper.cpp does out of the box, with a second try
/// at what looks failed.
const WHISPER: &str = "whisper";

/// What a model reads as while a DanyWhere server holds it: as while
/// Sharplight holds it ([`sharplight_info`]), which runs it there, with the
/// server's name as its device. Never as taking a word list or translating,
/// whatever the server says of its load: the protocol with a server gives a
/// run its language and nothing else.
fn server_info(catalog_id: &str, file: &Path, model: &ModelInfo, loaded: &Loaded) -> LoadedInfo {
    let mut info = sharplight_info(Some(catalog_id), file, model, loaded);
    info.backend = "server".to_string();
    info.supports_vocabulary = false;
    info.capabilities.supports_translate = false;
    // DanyWhere: a server's streams show words only; its text is a run's.
    info.capabilities.supports_streaming = false;
    info
}

/// The family of the model in `file`, as the worker reports it for a loaded
/// one: the catalog's for a model of the catalog's, else what the file's
/// header names (the person's own file, another quantization); empty where
/// neither says.
fn family_of(catalog_id: Option<&str>, file: &Path) -> String {
    catalog_id
        .and_then(danywhere_core::catalog::architecture)
        .map(str::to_string)
        .or_else(|| GgufHeaderProber.probe_file(file).architecture)
        .unwrap_or_default()
}

/// What a model reads as while the helper holds it: what the models'
/// registry says of it (`model`), on what the helper loaded it (`loaded`).
///
/// As streaming only where the registry says the model streams and its own
/// stream runs in the helper too
/// (`danywhere_core::recognition::streams_in_helper`): the dictation's stream
/// then goes to the helper (`live.rs`); any other stream would go to the
/// worker, which holds nothing. As taking the word lists only where the
/// helper says it passes them on and the model is one that decodes with a
/// prompt ([`WHISPER`]); as translating only where the registry says the
/// model translates and the helper says so too. The registry and the helper
/// have to agree: a helper from before it said either gets neither, and one
/// that says too much gives a model nothing the app doesn't know of it.
fn sharplight_info(
    catalog_id: Option<&str>,
    file: &Path,
    model: &ModelInfo,
    loaded: &Loaded,
) -> LoadedInfo {
    // Its family as the architecture ([`family_of`]), and the catalog's id
    // as the variant. The worker reads the variant from the file and may
    // name it otherwise (Parakeet Ultra: `tdt-0.6b-ultra`); only a log line
    // shows it.
    let arch = family_of(catalog_id, file);
    let supports_vocabulary = loaded.takes_vocabulary && arch == WHISPER;
    LoadedInfo {
        arch,
        variant: catalog_id.unwrap_or_default().to_string(),
        backend: format!("sharplight-{}", loaded.provider),
        device: loaded.device.clone(),
        on_gpu: loaded.provider != "cpu",
        capabilities: Capabilities {
            languages: model.supported_languages.clone(),
            supports_language_detect: model.supports_language_detection,
            supports_translate: model.supports_translation && loaded.translates,
            supports_streaming: model.supports_streaming
                && danywhere_core::recognition::streams_in_helper(catalog_id),
        },
        supports_initial_prompt: false,
        // Long audio is cut at pauses into pieces the helper takes whole.
        supports_long_form: false,
        supports_vocabulary,
    }
}

#[cfg(test)]
mod tests {
    // DanyWhere: a model without files on this computer, which only a
    // server holds (`danywhere_core::server_dictation`).
    mod without_files;
    // DanyWhere: a model a server holds that is to be told the language
    // (`danywhere_core::recognition::Loaded::needs_language`).
    mod needs_language;
    // DanyWhere: the own stream of a model the helper holds
    // (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`).
    mod own_stream;
    // DanyWhere: Whisper in Sharplight gets a recording of up to nine
    // minutes whole (`decode_policy::PieceLimits::SHARPLIGHT_WHISPER`).
    mod whisper_pieces;
    // DanyWhere: the piece being spoken, sent to the server before the
    // recording ends (`super::super::ahead`).
    mod ahead;
    // DanyWhere: a recording that isn't to be cut and is longer than the
    // helper takes in one frame (`decode_policy::whole_limits`).
    mod long_whole;
    // DanyWhere: a model file that is none of the catalog's default files
    // (`family_of`).
    mod own_files;

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use crate::engine_types::{Capabilities, RunOptions, Transcript};
    use danywhere_core::catalog::CATALOG;
    use danywhere_core::decode_policy::PieceLimits;
    use danywhere_core::notice_board::testing::{NoticeCall, RecordingNotices};
    use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
    use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
    use danywhere_core::recognition::{
        Engine, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
        SharplightRecognition, Unavailable,
    };
    use danywhere_core::settings::{AppSettings, VadBackend};
    use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink};
    use danywhere_core::speech_server::testing::{offered, FakeLink};
    use danywhere_core::speech_server::ServerRecognition;
    use tempfile::TempDir;

    use super::super::testing::{manager, manager_with_recognition, manager_with_server, Fakes};
    use super::super::TranscriptionManager;
    use super::{
        lock, RecognitionState, WorkerEngine, LOAD_LIMIT, MAX_RUN_SAMPLES, PREPARED_LOAD_LIMIT,
    };
    use crate::engine_supervisor::{
        CancelMark, Decoded, EngineError, LoadSpec, LoadedInfo, Unloading,
    };

    /// A model of the rule's rows.
    const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
    /// Another model of the rule's rows.
    const CANARY: &str = "handy-computer/canary-1b-v2-gguf/";
    /// Nemotron 3.5: a model of the rule's rows on Apple silicon, whose own
    /// stream writes the text and runs in the helper too.
    const NEMOTRON: &str = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/";
    /// Parakeet Unified: the other model of the rule's rows on Apple silicon
    /// whose own stream writes the text and runs in the helper too, at an
    /// update interval of its own.
    const UNIFIED: &str = "handy-computer/parakeet-unified-en-0.6b-gguf/";
    /// A model without a row that isn't Whisper: Parakeet TDT 0.6B v3, which
    /// runs whole recordings only. Every model DanyWhere offers for download
    /// has a row on Apple silicon or Whisper's switch, so this one isn't on
    /// offer; [`Setup::other`] lists it.
    const OTHER: &str = "handy-computer/parakeet-tdt-0.6b-v3-gguf/";
    /// The catalog's models the tests use that DanyWhere doesn't offer, by
    /// their prefix and their catalog id.
    const NOT_OFFERED: [(&str, &str); 1] = [(OTHER, "parakeet-tdt-0.6b-v3")];
    /// Whisper, which takes the word lists when it decodes.
    const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf/";
    /// The smaller Whisper, which also translates into English.
    const SMALL: &str = "handy-computer/whisper-small-gguf/";
    /// What the fake worker answers every run with.
    const WORKER_TEXT: &str = "from the worker";
    /// One second of audio.
    const SECOND: usize = 16_000;

    /// What both engines did, in the order they did it.
    type Journal = Arc<Mutex<Vec<&'static str>>>;

    #[derive(Default)]
    struct WorkerSeen {
        loads: Vec<LoadSpec>,
        /// The samples and the language of every run.
        runs: Vec<(usize, Option<String>)>,
        unloads: usize,
        loaded: Option<LoadedInfo>,
    }

    /// The transcription worker without a process: keeps what it was asked,
    /// loads whatever it is given and answers every run with
    /// [`WORKER_TEXT`].
    #[derive(Clone, Default)]
    struct FakeWorker {
        seen: Arc<Mutex<WorkerSeen>>,
        journal: Journal,
    }

    impl FakeWorker {
        fn loads(&self) -> Vec<PathBuf> {
            lock(&self.seen)
                .loads
                .iter()
                .map(|spec| spec.path.clone())
                .collect()
        }

        fn runs(&self) -> Vec<(usize, Option<String>)> {
            lock(&self.seen).runs.clone()
        }
    }

    impl WorkerEngine for FakeWorker {
        fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError> {
            lock(&self.journal).push("the worker loads");
            let info = LoadedInfo {
                arch: "test".to_string(),
                variant: "test".to_string(),
                backend: "worker".to_string(),
                device: "a test".to_string(),
                on_gpu: false,
                capabilities: Capabilities {
                    languages: vec!["de".to_string(), "en".to_string()],
                    supports_language_detect: true,
                    supports_translate: false,
                    supports_streaming: false,
                },
                supports_initial_prompt: false,
                supports_long_form: false,
                supports_vocabulary: false,
            };
            let mut seen = lock(&self.seen);
            seen.loads.push(spec);
            seen.loaded = Some(info.clone());
            Ok(info)
        }

        fn loaded(&self) -> Option<LoadedInfo> {
            lock(&self.seen).loaded.clone()
        }

        fn unload(&self) -> Unloading {
            lock(&self.journal).push("the worker lets go");
            let mut seen = lock(&self.seen);
            seen.unloads += 1;
            seen.loaded = None;
            Unloading::finished()
        }

        fn transcribe_since(
            &self,
            _mark: CancelMark,
            pcm: Vec<f32>,
            run: RunOptions,
        ) -> Result<Decoded, EngineError> {
            lock(&self.journal).push("the worker runs");
            let mut seen = lock(&self.seen);
            if seen.loaded.is_none() {
                return Err(EngineError::Failed("no model is loaded".to_string()));
            }
            seen.runs.push((pcm.len(), run.language));
            Ok(Decoded {
                transcript: Transcript {
                    text: WORKER_TEXT.to_string(),
                    ..Default::default()
                },
                cut_short: None,
                server: None,
            })
        }
    }

    /// The core's recording engine as the helper, with a note of every call
    /// in the journal it shares with the worker, something that happens in
    /// the middle of a run, and the limit of every load.
    #[derive(Default)]
    struct Helper {
        runs: RecordingRuns,
        journal: Journal,
        during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
        /// The limit each load was given, in order.
        load_limits: Mutex<Vec<Duration>>,
        /// A test said so: every load hangs.
        hangs_on_load: AtomicBool,
        /// How long the loads that hung kept their callers waiting, had the
        /// time passed: each all of its limit.
        waited: Mutex<Duration>,
    }

    impl Helper {
        /// The limit each load was given, in order.
        fn load_limits(&self) -> Vec<Duration> {
            lock(&self.load_limits).clone()
        }

        /// From now on every load hangs, as a helper that never answers:
        /// it takes all the time it is given and fails then. No time passes
        /// in a test; [`Self::waited`] adds it up.
        fn hang_on_load(&self) {
            self.hangs_on_load.store(true, Ordering::SeqCst);
        }

        /// How long the loads that hung kept their callers waiting.
        fn waited(&self) -> Duration {
            *lock(&self.waited)
        }
    }

    impl RunEngine for Helper {
        fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
            lock(&self.journal).push("Sharplight loads");
            lock(&self.load_limits).push(limit);
            if self.hangs_on_load.load(Ordering::SeqCst) {
                *lock(&self.waited) += limit;
                // What the engine says of a load that passed its limit.
                self.runs
                    .answer_load(Err("the helper took too long to load the model".to_string()));
            }
            self.runs.load(request, limit)
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
            lock(&self.journal).push("Sharplight runs");
            if let Some(happens) = lock(&self.during_run).as_mut() {
                happens();
            }
            self.runs.run(pcm, request, limit)
        }

        fn cancel(&self) {
            lock(&self.journal).push("Sharplight is cancelled");
            self.runs.cancel();
        }

        fn unload(&self) {
            lock(&self.journal).push("Sharplight lets go");
            self.runs.unload();
        }

        fn failing(&self) -> bool {
            self.runs.failing()
        }

        fn begin_stream(
            &self,
            request: &StreamRequest,
            updates: StreamSink,
        ) -> Option<Box<dyn SpeechStream>> {
            self.runs.begin_stream(request, updates)
        }
    }

    /// A manager whose models are on disk, with both engines as fakes.
    struct Setup {
        manager: TranscriptionManager,
        /// What the helper was asked, and what it answers.
        runs: RecordingRuns,
        helper: Arc<Helper>,
        host: FakeHost,
        worker: FakeWorker,
        journal: Journal,
        settings: AppSettings,
        data: TempDir,
    }

    impl Setup {
        fn journal(&self) -> Vec<&'static str> {
            lock(&self.journal).clone()
        }

        /// The file of the catalog's model whose id begins with `prefix`.
        fn file(&self, prefix: &str) -> PathBuf {
            self.data.path().join("models").join(filename(prefix))
        }

        /// Transcribes `seconds` of audio with the stored settings.
        fn dictate(&self, seconds: usize) -> anyhow::Result<String> {
            self.manager
                .transcribe(vec![0.0; seconds * SECOND], &self.settings)
        }

        /// [`OTHER`], which DanyWhere doesn't offer for download, listed as
        /// the models' list knows a model it doesn't offer, with its file
        /// here; its id.
        fn other(&self) -> String {
            let other = id(OTHER);
            self.manager
                .model_manager
                .know_for_server(&other)
                .expect("the catalog's model");
            std::fs::write(self.file(OTHER), b"a model file").unwrap();
            // Finds the file: the list counts it as downloaded.
            self.manager.model_manager.rescan_local_models().unwrap();
            other
        }
    }

    /// The app's id of the catalog's model whose id begins with `prefix`.
    fn id(prefix: &str) -> String {
        descriptor(prefix).id
    }

    fn filename(prefix: &str) -> String {
        descriptor(prefix)
            .default_file()
            .expect("a default file")
            .filename
            .clone()
    }

    /// The catalog's model whose id begins with `prefix`: one it offers, or
    /// one of [`NOT_OFFERED`].
    fn descriptor(prefix: &str) -> danywhere_core::model_spec::ModelDescriptor {
        CATALOG
            .iter()
            .find(|descriptor| descriptor.id.starts_with(prefix))
            .cloned()
            .or_else(|| {
                let (_, catalog_id) = NOT_OFFERED.iter().find(|(known, _)| *known == prefix)?;
                danywhere_core::catalog::descriptor_of(danywhere_core::catalog::app_model_id(
                    catalog_id,
                )?)
            })
            .unwrap_or_else(|| panic!("the catalog has {prefix}"))
    }

    /// German dictations with Parakeet Ultra, the setting of the table's
    /// models as `switch` says and Whisper's off: both said here, because
    /// what they are as the settings come depends on the computer the
    /// tests run on.
    fn settings(switch: bool) -> AppSettings {
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.selected_model = id(ULTRA);
        settings.selected_language = "de".to_string();
        settings.long_form_chunking = true;
        // Scores audio without a model file.
        settings.vad_backend = VadBackend::Earshot;
        settings.recognition_through_sharplight = switch;
        settings.whisper_through_sharplight = false;
        settings
    }

    /// [`setup_with`] German dictations with Parakeet Ultra and the setting
    /// as `switch` says.
    fn setup(switch: bool) -> Setup {
        setup_with(settings(switch))
    }

    /// Three models on disk, a computer and an app with everything
    /// Sharplight's recognition needs, and `settings` stored.
    fn setup_with(settings: AppSettings) -> Setup {
        setup_on(settings, None, Journal::default()).0
    }

    /// [`setup_with`], with `server` as a DanyWhere server's recognition if
    /// there is one and `journal` as what the engines of this computer write
    /// their calls to; also what the manager was given, to look at.
    fn setup_on(
        settings: AppSettings,
        server: Option<Arc<ServerRecognition>>,
        journal: Journal,
    ) -> (Setup, Fakes) {
        setup_on_missing(settings, server, journal, &[])
    }

    /// [`setup_on`], without the files of the models whose ids begin with
    /// one of `missing`.
    fn setup_on_missing(
        settings: AppSettings,
        server: Option<Arc<ServerRecognition>>,
        journal: Journal,
        missing: &[&str],
    ) -> (Setup, Fakes) {
        let data = tempfile::tempdir().unwrap();
        let models = data.path().join("models");
        std::fs::create_dir_all(&models).unwrap();
        for prefix in [ULTRA, CANARY, NEMOTRON, UNIFIED, TURBO, SMALL] {
            if missing.contains(&prefix) {
                continue;
            }
            std::fs::write(models.join(filename(prefix)), b"a model file").unwrap();
        }
        let runs = RecordingRuns::default();
        let helper = Arc::new(Helper {
            runs: runs.clone(),
            journal: journal.clone(),
            ..Default::default()
        });
        let host = FakeHost::default();
        let recognition = Arc::new(SharplightRecognition::new(
            helper.clone(),
            Arc::new(host.clone()),
        ));
        let (mut manager, fakes) = match server {
            Some(server) => manager_with_server(data.path(), &settings, recognition, server),
            None => manager_with_recognition(data.path(), &settings, recognition),
        };
        let worker = FakeWorker {
            seen: Arc::default(),
            journal: journal.clone(),
        };
        manager.worker = Arc::new(worker.clone());
        let setup = Setup {
            manager,
            runs,
            helper,
            host,
            worker,
            journal,
            settings,
            data,
        };
        (setup, fakes)
    }

    /// The core's recording engine as a DanyWhere server, with a note of
    /// every call in the journal the engines of this computer write too, and
    /// something that happens in the middle of a run.
    struct Remote {
        runs: RecordingRuns,
        journal: Journal,
        during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
    }

    impl RunEngine for Remote {
        fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
            lock(&self.journal).push("the server is asked");
            self.runs.load(request, limit)
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
            lock(&self.journal).push("the server runs");
            if let Some(happens) = lock(&self.during_run).as_mut() {
                happens();
            }
            self.runs.run(pcm, request, limit)
        }

        fn cancel(&self) {
            self.runs.cancel();
        }

        fn unload(&self) {
            lock(&self.journal).push("the server lets go");
            self.runs.unload();
        }

        fn failing(&self) -> bool {
            self.runs.failing()
        }

        fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
            self.runs.begin_run(longest)
        }
    }

    /// A [`Setup`] whose manager also has a DanyWhere server.
    struct WithServer {
        test: Setup,
        /// What the server was asked, and what it answers.
        remote: RecordingRuns,
        engine: Arc<Remote>,
        /// What the app knows of the server: none is set until a test says
        /// so.
        link: FakeLink,
        notices: Arc<RecordingNotices>,
    }

    impl WithServer {
        /// The notices about the server raised since the last look.
        fn server_notices(&self) -> Vec<NoticeCall> {
            self.notices
                .take()
                .into_iter()
                .filter(|call| match call {
                    NoticeCall::Raise(notice) | NoticeCall::RaiseWithoutOverlay(notice) => {
                        notice.code == NoticeCode::ServerDidNotTranscribe
                    }
                    NoticeCall::Clear(_, code) => *code == Some(NoticeCode::ServerDidNotTranscribe),
                })
                .collect()
        }

        /// A session is open with a server that writes text with Parakeet
        /// Ultra.
        fn server_is_there(&self) {
            self.link
                .connected(vec![offered("parakeet-ultra", false, true)]);
        }
    }

    /// The notice that the server didn't transcribe, as the manager raises
    /// it: beside the overlay, which shows the dictation it is about.
    fn said_so() -> NoticeCall {
        NoticeCall::RaiseWithoutOverlay(Notice::new(
            NoticeCode::ServerDidNotTranscribe,
            NoticeSource::Model,
        ))
    }

    /// [`setup`] with a DanyWhere server's recognition; no server is set
    /// yet.
    fn with_server(switch: bool) -> WithServer {
        with_server_and(settings(switch))
    }

    /// [`setup_with`] `settings` and a DanyWhere server's recognition; no
    /// server is set yet.
    fn with_server_and(settings: AppSettings) -> WithServer {
        with_server_missing(settings, &[])
    }

    /// [`with_server_and`], without the files of the models whose ids begin
    /// with one of `missing`.
    fn with_server_missing(settings: AppSettings, missing: &[&str]) -> WithServer {
        let journal = Journal::default();
        let remote = RecordingRuns::default();
        let engine = Arc::new(Remote {
            runs: remote.clone(),
            journal: journal.clone(),
            during_run: Mutex::new(None),
        });
        let link = FakeLink::default();
        let server = Arc::new(ServerRecognition::new(
            engine.clone(),
            Arc::new(link.clone()),
        ));
        // One journal for all three engines: the server's calls go where
        // this computer's do.
        let (test, fakes) = setup_on_missing(settings, Some(server), journal, missing);
        WithServer {
            test,
            remote,
            engine,
            link,
            notices: fakes.notices,
        }
    }

    /// Waits until `done`, two seconds at most; whether it came.
    fn wait_until(done: impl Fn() -> bool) -> bool {
        let limit = Instant::now() + Duration::from_secs(2);
        while !done() {
            if Instant::now() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    fn cancelled(result: &anyhow::Result<String>) -> bool {
        matches!(
            result
                .as_ref()
                .err()
                .and_then(|e| e.downcast_ref::<EngineError>()),
            Some(EngineError::Cancelled)
        )
    }

    #[test]
    fn with_the_setting_sharplight_holds_the_model_and_runs_the_dictation() {
        let test = setup(true);
        assert_eq!(test.manager.holding_engine(), None);

        test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(ULTRA),
                cpu_only: false,
                live: false
            }]
        );
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert!(test.manager.is_model_loaded());
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(
            test.manager.current_backend().as_deref(),
            Some("sharplight-fake")
        );

        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
        assert_eq!(
            test.runs.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    ..Default::default()
                }
            )]
        );
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    }

    #[test]
    fn the_worker_has_let_go_of_its_model_before_sharplight_loads() {
        let test = setup(true);
        test.manager.force_engine(Some(Engine::Worker));
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        lock(&test.journal).clear();

        // The next load is Sharplight's.
        test.manager.force_engine(None);
        test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            test.journal(),
            vec!["the worker lets go", "Sharplight loads"]
        );
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert!(test.worker.loaded().is_none());
    }

    #[test]
    fn without_the_setting_the_worker_does_everything_and_sharplight_nothing() {
        let test = setup(false);

        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);

        assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
        assert_eq!(
            test.worker.runs(),
            vec![(2 * SECOND, Some("de".to_string()))]
        );
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(test.manager.current_backend().as_deref(), Some("worker"));
        assert_eq!(test.journal(), vec!["the worker loads", "the worker runs"]);
    }

    #[test]
    fn a_model_sharplight_does_not_load_is_loaded_by_the_worker() {
        let test = setup(true);
        test.runs
            .answer_load(Err("it refused the model".to_string()));

        test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(test.runs.loads().len(), 1);
        assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);
        assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
    }

    #[test]
    fn a_load_by_the_settings_gives_the_helper_the_short_limit_and_a_named_one_the_long() {
        // By the settings: the rule admitted the model, so the helper is
        // prepared for it and compiles nothing.
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(test.helper.load_limits(), vec![PREPARED_LOAD_LIMIT]);

        // Named by a run without a window, for a model without a row the
        // helper was never prepared for: its first load there compiles.
        let test = setup(false);
        test.host.not_prepared();
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&test.other()).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(test.helper.load_limits(), vec![LOAD_LIMIT]);

        // And the short one again, once no engine is named.
        let test = setup(true);
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&id(ULTRA)).unwrap();
        test.manager.force_engine(None);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(
            test.helper.load_limits(),
            vec![LOAD_LIMIT, PREPARED_LOAD_LIMIT]
        );
    }

    #[test]
    fn a_load_the_helper_hangs_on_costs_a_dictation_the_short_limit_and_the_worker_writes_it() {
        let test = setup(true);
        test.helper.hang_on_load();

        // The dictation's model, loaded as its recording starts: the helper
        // hangs until its limit, then the worker loads the model.
        test.manager.load_model(&id(ULTRA)).unwrap();
        // The same dictation gets its text, from the worker.
        assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);

        assert_eq!(
            test.helper.waited(),
            PREPARED_LOAD_LIMIT,
            "what the dictation waited for the helper"
        );
        assert_eq!(
            test.journal(),
            vec![
                "the worker lets go",
                "Sharplight loads",
                "the worker loads",
                "the worker runs"
            ]
        );
        assert_eq!(
            test.worker.runs(),
            vec![(2 * SECOND, Some("de".to_string()))]
        );
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
    }

    #[test]
    fn a_run_sharplight_fails_is_run_by_the_worker_with_the_same_audio_and_so_are_the_next() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        test.runs
            .answer_run(Err(RunError::Failed("the helper ended".to_string())));

        // The dictation gets its text all the same, from the worker.
        assert_eq!(test.dictate(3).unwrap(), WORKER_TEXT);

        assert_eq!(test.runs.runs().len(), 1);
        assert_eq!(test.runs.unloads(), 1);
        assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
        assert_eq!(
            test.worker.runs(),
            vec![(3 * SECOND, Some("de".to_string()))]
        );
        assert_eq!(
            test.journal(),
            vec![
                "the worker lets go",
                "Sharplight loads",
                "Sharplight runs",
                "Sharplight lets go",
                "the worker loads",
                "the worker runs"
            ]
        );
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert!(test.manager.is_model_loaded());

        // Until the model is loaded again, Sharplight is not asked.
        assert_eq!(test.dictate(1).unwrap(), WORKER_TEXT);
        assert_eq!(test.runs.runs().len(), 1);
        assert_eq!(test.worker.runs().len(), 2);
    }

    #[test]
    fn a_cancelled_run_is_cancelled_and_nobody_runs_it_again() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        test.runs.answer_run(Err(RunError::Cancelled));

        let result = test.dictate(2);

        assert!(cancelled(&result), "{result:?}");
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        // The model stays Sharplight's: the next dictation runs there.
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    }

    #[test]
    fn a_cancel_ends_sharplights_run_too() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();

        test.manager.cancel_transcription();

        assert_eq!(test.runs.cancels(), 1);
    }

    #[test]
    fn a_cancel_is_seen_from_a_mark_taken_before_it() {
        let test = setup(false);
        let before = test.manager.engine.cancel_mark();
        assert!(!test.manager.engine.cancelled_since(before));

        test.manager.cancel_transcription();

        assert!(test.manager.engine.cancelled_since(before));
        let after = test.manager.engine.cancel_mark();
        assert!(!test.manager.engine.cancelled_since(after));
    }

    #[test]
    fn a_cancel_before_a_run_stops_it_and_one_during_it_drops_its_text() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        let run = RunOptions::default();

        // Before: Sharplight is not even asked.
        let mark = test.manager.engine.cancel_mark();
        test.manager.cancel_transcription();
        let stopped = test
            .manager
            .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
        assert!(
            matches!(stopped, Err(EngineError::Cancelled)),
            "{stopped:?}"
        );
        assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());

        // During, too late to stop it: its text is dropped, as the worker's.
        let manager = test.manager.clone();
        *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
        let mark = test.manager.engine.cancel_mark();
        let dropped = test
            .manager
            .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
        assert!(
            matches!(dropped, Err(EngineError::Cancelled)),
            "{dropped:?}"
        );
        assert_eq!(test.runs.runs().len(), 1);
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    }

    #[test]
    fn a_failure_after_a_cancel_is_a_cancel_and_the_worker_is_not_asked() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        let manager = test.manager.clone();
        *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
        test.runs
            .answer_run(Err(RunError::Failed("the helper ended".to_string())));

        let result = test.dictate(2);

        assert!(cancelled(&result), "{result:?}");
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    }

    #[test]
    fn unloading_lets_sharplight_go_of_the_model() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();

        test.manager.unload_model().unwrap();

        assert_eq!(test.runs.unloads(), 1);
        assert!(!test.manager.is_model_loaded());
        assert_eq!(test.manager.holding_engine(), None);
        assert_eq!(test.manager.piece_limits(), PieceLimits::WORKER);
    }

    #[test]
    fn unloading_a_model_the_worker_holds_leaves_sharplight_alone() {
        let test = setup(false);
        test.manager.load_model(&id(ULTRA)).unwrap();

        test.manager.unload_model().unwrap();

        assert_eq!(test.runs.unloads(), 0);
        assert_eq!(test.manager.holding_engine(), None);
    }

    #[test]
    fn an_unload_during_a_run_waits_for_the_run() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        let manager = test.manager.clone();
        *lock(&test.helper.during_run) = Some(Box::new(move || manager.request_unload()));

        // The run keeps its process and its text.
        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);

        assert!(
            wait_until(|| test.runs.unloads() == 1),
            "{:?}",
            test.journal()
        );
        assert_eq!(
            test.journal(),
            vec![
                "the worker lets go",
                "Sharplight loads",
                "Sharplight runs",
                // The unload, asked for in the middle of the run: the worker
                // at once, the helper after the run.
                "the worker lets go",
                "Sharplight lets go"
            ]
        );
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert!(!test.manager.is_model_loaded());
    }

    #[test]
    fn a_long_recording_reaches_sharplight_in_pieces_it_takes_whole() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

        test.dictate(100).unwrap();

        let pieces: Vec<usize> = test.runs.runs().iter().map(|(len, _)| *len).collect();
        assert!(pieces.len() >= 4, "{pieces:?}");
        assert!(pieces.iter().all(|len| *len <= 480_000), "{pieces:?}");
        assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
    }

    #[test]
    fn the_workers_pieces_of_a_long_recording_are_what_they_were() {
        let test = setup(false);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.piece_limits(), PieceLimits::WORKER);

        test.dictate(100).unwrap();

        let pieces: Vec<usize> = test.worker.runs().iter().map(|(len, _)| *len).collect();
        assert!(pieces.iter().all(|len| *len <= 640_000), "{pieces:?}");
        assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
        assert!(test.runs.runs().is_empty());
    }

    #[test]
    fn a_piece_longer_than_the_helper_takes_goes_to_the_worker_unasked() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        let mark = test.manager.engine.cancel_mark();

        let decoded = test
            .manager
            .run_batch(
                mark,
                vec![0.0; MAX_RUN_SAMPLES + 1],
                &RunOptions::default(),
                &id(ULTRA),
            )
            .unwrap();

        assert_eq!(decoded.transcript.text, WORKER_TEXT);
        assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
        assert_eq!(test.worker.runs(), vec![(MAX_RUN_SAMPLES + 1, None)]);
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    }

    #[test]
    fn a_run_that_names_its_engine_gets_it_whatever_the_setting_and_the_rule_say() {
        // Sharplight, without the setting, for a model without a row that
        // was never prepared.
        let test = setup(false);
        test.host.not_prepared();
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&test.other()).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(OTHER),
                cpu_only: false,
                // DanyWhere: no stream of its own (`tests/own_stream.rs`
                // has the models whose stream runs in the helper).
                live: false
            }]
        );

        // The worker, with the setting, for the model of the rule.
        let test = setup(true);
        test.manager.force_engine(Some(Engine::Worker));
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());

        // And the setting and the rule again, once no engine is named.
        test.manager.force_engine(None);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    }

    #[test]
    fn a_load_that_names_its_device_and_a_model_without_a_row_stay_with_the_worker() {
        let test = setup(true);

        test.manager
            .load_model_with_device(&id(ULTRA), Some(0))
            .unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

        test.manager.load_model(&test.other()).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

        assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
        assert_eq!(
            test.worker.loads(),
            vec![test.file(ULTRA), test.file(OTHER)]
        );
    }

    #[test]
    fn the_cpu_chosen_for_speech_recognition_is_sharplights_too() {
        let mut settings = settings(true);
        settings.transcribe_accelerator =
            danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
        let test = setup_with(settings);

        test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(ULTRA),
                cpu_only: true,
                live: false
            }]
        );
    }

    #[test]
    fn the_worker_loading_another_model_ends_the_helper_that_held_one() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));

        test.manager.load_model(&test.other()).unwrap();

        assert_eq!(test.runs.unloads(), 1);
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(
            test.journal()[2..],
            ["Sharplight lets go", "the worker loads"]
        );
    }

    // DanyWhere: since its own stream runs in the helper too
    // (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`), Parakeet
    // Unified reads as streaming there; a model that doesn't stream there
    // never does (`tests/own_stream.rs`).
    #[test]
    fn a_model_sharplight_holds_reads_as_streaming_where_its_own_stream_runs_there() {
        let test = setup(false);
        let unified = id(UNIFIED);
        let streams = |manager: &TranscriptionManager| {
            manager
                .model_manager
                .get_model_info(&unified)
                .unwrap()
                .supports_streaming
        };
        assert!(streams(&test.manager), "the catalog says it streams");

        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&unified).unwrap();

        let info = test.manager.loaded_info().unwrap();
        assert!(info.capabilities.supports_streaming);
        assert!(!info.supports_long_form && !info.supports_vocabulary);
        assert_eq!(
            (info.arch.as_str(), info.variant.as_str()),
            ("parakeet", "parakeet-unified-en-0.6b")
        );
        assert_eq!(info.backend, "sharplight-fake");
        assert!(info.on_gpu, "anything but the CPU counts as a GPU");
        // The models' list keeps what the catalog says of the model.
        assert!(streams(&test.manager));
    }

    /// The words of the user's word list.
    fn words() -> Vec<String> {
        vec!["Okonkwo".to_string(), "Brehmer".to_string()]
    }

    /// German dictations with the model whose id begins with `prefix`, the
    /// user's word list and no setting on.
    fn settings_with_words(prefix: &str) -> AppSettings {
        let mut settings = settings(false);
        settings.selected_model = id(prefix);
        settings.custom_words = words();
        settings
    }

    /// What today's helper answers a load with: it passes a run's word
    /// lists on, and says whether the model translates.
    fn loaded_by_todays_helper(translates: bool) -> Loaded {
        Loaded {
            provider: "fake".to_string(),
            device: "a test".to_string(),
            takes_vocabulary: true,
            translates,
            needs_language: false,
        }
    }

    #[test]
    fn a_whisper_model_sharplight_holds_takes_the_word_lists_and_its_runs_carry_them() {
        let test = setup_with(settings_with_words(TURBO));
        test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&id(TURBO)).unwrap();

        let info = test.manager.loaded_info().unwrap();
        assert_eq!(
            (info.arch.as_str(), info.variant.as_str()),
            ("whisper", "whisper-large-v3-turbo")
        );
        assert!(info.supports_vocabulary, "the word lists go along");
        assert!(!info.capabilities.supports_translate);

        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
        assert_eq!(
            test.runs.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    vocabulary: words(),
                    translate: false,
                    // As whisper.cpp does out of the box: what looks
                    // failed is decoded again.
                    retry_failed: true,
                }
            )]
        );
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    }

    #[test]
    fn whisper_translates_through_sharplight_only_where_the_app_and_the_helper_both_say_so() {
        // The user asked for English. What a run is sent, for the model
        // whose id begins with `prefix` and a helper that says the model
        // translates or doesn't; and what the model reads as.
        let asked = |prefix: &str, helper_says: bool| {
            let mut settings = settings_with_words(prefix);
            settings.translate_to_english = true;
            let test = setup_with(settings);
            test.runs
                .answer_load(Ok(loaded_by_todays_helper(helper_says)));
            test.manager.force_engine(Some(Engine::Sharplight));
            test.manager.load_model(&id(prefix)).unwrap();
            let reads_as = test
                .manager
                .loaded_info()
                .unwrap()
                .capabilities
                .supports_translate;
            test.dictate(2).unwrap();
            let runs = test.runs.runs();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].1.language.as_deref(), Some("de"));
            (reads_as, runs[0].1.translate)
        };

        // Whisper small translates, by the app's list of models and by the
        // helper.
        assert_eq!(asked(SMALL, true), (true, true));
        // A helper that doesn't pass the wish on isn't asked.
        assert_eq!(asked(SMALL, false), (false, false));
        // Whisper large-v3-turbo doesn't translate, by the app's list: the
        // wish stays here as with the worker, even if a helper wrongly says
        // the model does. Sharplight would refuse such a run.
        assert_eq!(asked(TURBO, false), (false, false));
        assert_eq!(asked(TURBO, true), (false, false));
    }

    #[test]
    fn the_tables_model_gets_no_word_lists_whatever_the_helper_says() {
        // Parakeet takes no prompt and doesn't translate: its runs stay what
        // they were, although today's helper says of every load that it
        // passes word lists on, and even if a helper wrongly said that the
        // model translates.
        let mut settings = settings_with_words(ULTRA);
        settings.recognition_through_sharplight = true;
        settings.translate_to_english = true;
        let test = setup_with(settings);
        test.runs.answer_load(Ok(loaded_by_todays_helper(true)));
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));

        let info = test.manager.loaded_info().unwrap();
        assert!(!info.supports_vocabulary);
        assert!(!info.capabilities.supports_translate);
        test.dictate(2).unwrap();
        assert_eq!(
            test.runs.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    ..Default::default()
                }
            )]
        );
    }

    #[test]
    fn a_helper_that_says_nothing_of_word_lists_gets_none() {
        // An older helper, or another program behind the same protocol: it
        // would drop the words without a word, so they stay here, where the
        // correction after decoding still uses them.
        let test = setup_with(settings_with_words(TURBO));
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&id(TURBO)).unwrap();

        let info = test.manager.loaded_info().unwrap();
        assert!(!info.supports_vocabulary);
        assert!(!info.capabilities.supports_translate);
        test.dictate(2).unwrap();
        let runs = test.runs.runs();
        assert_eq!(runs.len(), 1);
        assert!(runs[0].1.vocabulary.is_empty(), "{:?}", runs[0].1);
        assert!(!runs[0].1.translate);
    }

    #[test]
    fn word_lists_sharplight_reads_back_instead_of_speech_are_dropped() {
        // Whisper answers audio without speech with its prompt now and
        // then, through either engine.
        let test = setup_with(settings_with_words(TURBO));
        test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
        test.manager.force_engine(Some(Engine::Sharplight));
        test.manager.load_model(&id(TURBO)).unwrap();
        test.runs.answer_run(Ok(RunText {
            text: " Okonkwo, Brehmer".to_string(),
            language: None,
        }));
        assert_eq!(test.dictate(2).unwrap(), "");
        // Speech with one of the words in it stays.
        test.runs.answer_run(Ok(RunText {
            text: "Herr Okonkwo kommt morgen.".to_string(),
            language: None,
        }));
        assert_eq!(test.dictate(2).unwrap(), "Herr Okonkwo kommt morgen.");
    }

    #[test]
    fn a_server_gets_no_word_lists_whatever_it_says() {
        // The protocol with a server gives a run its language and nothing
        // else.
        let mut settings = settings_with_words(SMALL);
        settings.translate_to_english = true;
        let with = with_server_and(settings);
        with.link
            .connected(vec![offered("whisper-small", false, true)]);
        with.remote.answer_load(Ok(loaded_by_todays_helper(true)));
        with.test.manager.load_model(&id(SMALL)).unwrap();
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

        let info = with.test.manager.loaded_info().unwrap();
        assert!(!info.supports_vocabulary);
        assert!(!info.capabilities.supports_translate);
        with.test.dictate(2).unwrap();
        assert_eq!(
            with.remote.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    ..Default::default()
                }
            )]
        );
    }

    #[test]
    fn the_settings_line_is_told_why_sharplight_would_not_take_a_model() {
        let test = setup(true);
        assert_eq!(test.manager.sharplight_unavailable(&id(ULTRA)), None);
        assert_eq!(
            test.manager.sharplight_unavailable(&id(OTHER)),
            Some(Unavailable::OtherModel)
        );
        test.host.not_prepared();
        assert_eq!(
            test.manager.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::NotPrepared)
        );
        test.host.prepared_now();
        test.runs.fail();
        assert_eq!(
            test.manager.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::Failing)
        );

        // An app without the helper's recognition has no helper.
        let data = tempfile::tempdir().unwrap();
        let (without, _fakes) = manager(data.path());
        assert_eq!(
            without.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::NoHelper)
        );
        assert_eq!(without.holding_engine(), None);
    }

    #[test]
    fn the_settings_line_is_about_the_loaded_model_or_else_the_selected_one() {
        let test = setup(true);
        assert_eq!(
            test.manager.recognition_state(&id(OTHER)),
            RecognitionState {
                model_id: id(OTHER),
                unavailable: Some(Unavailable::OtherModel),
                whisper_unavailable: Some(Unavailable::OtherModel),
                holding: None,
                // The tests' computer is a Mac with Apple silicon.
                tried_here: true,
            }
        );

        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(
            test.manager.recognition_state(&id(OTHER)),
            RecognitionState {
                model_id: id(ULTRA),
                unavailable: None,
                // The table's model waits for the other switch.
                whisper_unavailable: Some(Unavailable::OtherModel),
                holding: Some(Engine::Sharplight),
                tried_here: true,
            }
        );

        // The frontend reads the names in snake case.
        assert_eq!(
            serde_json::to_value(test.manager.recognition_state(&id(OTHER))).unwrap(),
            serde_json::json!({
                "model_id": id(ULTRA),
                "unavailable": null,
                "whisper_unavailable": "other_model",
                "holding": "sharplight",
                "tried_here": true,
            })
        );

        // About Whisper, selected and not loaded, each row says its own.
        let test = setup(false);
        assert_eq!(
            test.manager.recognition_state(&id(TURBO)),
            RecognitionState {
                model_id: id(TURBO),
                unavailable: Some(Unavailable::OtherModel),
                whisper_unavailable: None,
                holding: None,
                tried_here: true,
            }
        );
    }

    #[test]
    fn the_settings_lines_are_told_whether_sharplight_has_run_on_this_kind_of_computer() {
        let test = setup(true);
        assert!(test.manager.recognition_state(&id(ULTRA)).tried_here);
        // DanyWhere: tried on Windows and Linux, on x64 and ARM64, too
        // (357 c); elsewhere
        // nobody has tried it yet, whatever the settings say.
        for (os, arch, tried) in [
            ("macos", "x86_64", false),
            ("windows", "x86_64", true),
            ("windows", "aarch64", true),
            ("linux", "x86_64", true),
            ("linux", "aarch64", true),
        ] {
            test.host.on(os, arch);
            assert_eq!(
                test.manager.recognition_state(&id(TURBO)).tried_here,
                tried,
                "{os} {arch}"
            );
        }

        // An app without the helper's recognition has tried nothing.
        let data = tempfile::tempdir().unwrap();
        let (without, _fakes) = manager(data.path());
        assert!(!without.recognition_state(&id(ULTRA)).tried_here);
    }

    /// German dictations with the model whose id begins with `prefix`, the
    /// user's word list and the two settings as said.
    fn settings_with_switches(prefix: &str, measured: bool, whisper: bool) -> AppSettings {
        let mut settings = settings_with_words(prefix);
        settings.recognition_through_sharplight = measured;
        settings.whisper_through_sharplight = whisper;
        settings
    }

    #[test]
    fn with_whispers_setting_sharplight_holds_whisper_and_its_runs_carry_the_word_lists() {
        let test = setup_with(settings_with_switches(TURBO, false, true));
        test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
        test.manager.load_model(&id(TURBO)).unwrap();

        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(TURBO),
                cpu_only: false,
                live: false
            }]
        );
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());

        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
        assert_eq!(
            test.runs.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    vocabulary: words(),
                    translate: false,
                    retry_failed: true,
                }
            )]
        );
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    }

    #[test]
    fn each_setting_hands_over_its_own_models_and_no_others() {
        // What holds the model whose id begins with `prefix` once it is
        // loaded with the two settings as said.
        let holder = |prefix: &str, measured: bool, whisper: bool| {
            let test = setup_with(settings_with_switches(prefix, measured, whisper));
            if prefix == OTHER {
                test.other();
            }
            test.manager.load_model(&id(prefix)).unwrap();
            test.manager.holding_engine()
        };
        // Whisper's setting alone: Whisper, and not the table's model.
        assert_eq!(holder(SMALL, false, true), Some(Engine::Sharplight));
        assert_eq!(holder(ULTRA, false, true), Some(Engine::Worker));
        assert_eq!(holder(UNIFIED, false, true), Some(Engine::Worker));
        // The other setting alone leaves Whisper where it was.
        assert_eq!(holder(TURBO, true, false), Some(Engine::Worker));
        assert_eq!(holder(ULTRA, true, false), Some(Engine::Sharplight));
        assert_eq!(holder(CANARY, true, false), Some(Engine::Sharplight));
        assert_eq!(holder(UNIFIED, true, false), Some(Engine::Sharplight));
        // Both: each model by its own setting; a model of neither stays.
        assert_eq!(holder(TURBO, true, true), Some(Engine::Sharplight));
        assert_eq!(holder(ULTRA, true, true), Some(Engine::Sharplight));
        assert_eq!(holder(OTHER, true, true), Some(Engine::Worker));
        // Neither: everything as it always was.
        assert_eq!(holder(TURBO, false, false), Some(Engine::Worker));
    }

    #[test]
    fn whispers_line_is_told_why_sharplight_would_not_take_a_model() {
        let test = setup(false);
        assert_eq!(test.manager.whisper_unavailable(&id(TURBO)), None);
        assert_eq!(test.manager.whisper_unavailable(&id(SMALL)), None);
        for other in [ULTRA, NEMOTRON, UNIFIED, OTHER] {
            assert_eq!(
                test.manager.whisper_unavailable(&id(other)),
                Some(Unavailable::OtherModel),
                "{other}"
            );
        }
        test.host.not_prepared();
        assert_eq!(
            test.manager.whisper_unavailable(&id(TURBO)),
            Some(Unavailable::NotPrepared)
        );
        test.host.prepared_now();
        test.runs.fail();
        assert_eq!(
            test.manager.whisper_unavailable(&id(TURBO)),
            Some(Unavailable::Failing)
        );

        // An app without the helper's recognition has no helper.
        let data = tempfile::tempdir().unwrap();
        let (without, _fakes) = manager(data.path());
        assert_eq!(
            without.whisper_unavailable(&id(TURBO)),
            Some(Unavailable::NoHelper)
        );
    }

    // A DanyWhere server as the model's third holder.

    #[test]
    fn a_server_that_offers_the_model_holds_it_and_this_computer_loads_nothing() {
        // Whatever the setting for Sharplight says: the server comes first.
        let with = with_server(true);
        with.server_is_there();

        with.test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            with.remote.loads(),
            vec![LoadRequest {
                model: with.test.file(ULTRA),
                cpu_only: false,
                live: false
            }]
        );
        let test = &with.test;
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
        assert!(test.manager.is_model_loaded());
        assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
        assert_eq!(test.manager.current_backend().as_deref(), Some("server"));
        // The server runs its pieces with Sharplight.
        assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
        assert_eq!(
            with.remote.runs(),
            vec![(
                2 * SECOND,
                RunRequest {
                    language: Some("de".to_string()),
                    ..Default::default()
                }
            )]
        );
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
        assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
        assert_eq!(
            test.journal(),
            vec![
                "the server is asked",
                "the worker lets go",
                "the server runs"
            ]
        );
        // Nothing failed: the only word about the server is that an older
        // notice of it, if there was one, has ended.
        assert_eq!(
            with.server_notices(),
            vec![NoticeCall::Clear(
                NoticeSource::Model,
                Some(NoticeCode::ServerDidNotTranscribe)
            )]
        );
    }

    #[test]
    fn without_a_server_set_the_server_is_asked_nothing() {
        let with = with_server(false);

        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(with.test.dictate(2).unwrap(), WORKER_TEXT);

        assert!(with.remote.loads().is_empty(), "{:?}", with.remote.loads());
        assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(
            with.test.journal(),
            vec!["the worker loads", "the worker runs"]
        );
        assert_eq!(with.server_notices(), Vec::new());
    }

    #[test]
    fn a_server_that_is_there_and_does_not_take_the_model_leaves_it_here_without_a_word() {
        let with = with_server(false);
        with.link
            .connected(vec![offered("another-model", false, true)]);
        with.remote
            .answer_load(Err("the server doesn't offer the model".to_string()));

        with.test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(with.remote.loads().len(), 1);
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(with.test.dictate(2).unwrap(), WORKER_TEXT);
        assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
        // Nothing failed, so nothing is said.
        assert_eq!(with.server_notices(), Vec::new());
    }

    #[test]
    fn a_server_without_a_session_when_the_model_loads_leaves_it_here_and_a_notice_says_so() {
        let with = with_server(false);
        with.link.set();
        with.remote
            .answer_load(Err("no session with the server".to_string()));

        with.test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(with.test.dictate(2).unwrap(), WORKER_TEXT);
        assert_eq!(with.server_notices(), vec![said_so()]);
    }

    #[test]
    fn a_run_the_server_fails_is_run_here_with_the_same_audio_and_a_notice_says_so() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.server_notices();
        with.remote.answer_run(Err(RunError::Failed(
            "the connection to the server was lost".to_string(),
        )));

        // The dictation gets its text all the same, from this computer.
        assert_eq!(with.test.dictate(3).unwrap(), WORKER_TEXT);

        let test = &with.test;
        assert_eq!(with.remote.runs().len(), 1);
        assert_eq!(with.remote.unloads(), 1);
        assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
        assert_eq!(
            test.worker.runs(),
            vec![(3 * SECOND, Some("de".to_string()))]
        );
        assert_eq!(
            test.journal(),
            vec![
                "the server is asked",
                "the worker lets go",
                "the server runs",
                "the server lets go",
                "the worker loads",
                "the worker runs"
            ]
        );
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert!(test.manager.is_model_loaded());
        assert_eq!(with.server_notices(), vec![said_so()]);

        // Until the model is loaded again, the server is not asked, and
        // nothing more is said.
        assert_eq!(test.dictate(1).unwrap(), WORKER_TEXT);
        assert_eq!(with.remote.runs().len(), 1);
        assert_eq!(with.server_notices(), Vec::new());
    }

    #[test]
    fn with_the_setting_a_run_the_server_fails_is_sharplights() {
        let with = with_server(true);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.remote
            .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

        assert_eq!(with.test.dictate(3).unwrap(), RecordingRuns::TEXT);

        // This computer takes the model by the rule it had before there
        // were servers.
        assert_eq!(
            with.test.journal(),
            vec![
                "the server is asked",
                "the worker lets go",
                "the server runs",
                "the server lets go",
                "the worker lets go",
                "Sharplight loads",
                "Sharplight runs"
            ]
        );
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(with.test.runs.runs().len(), 1);
    }

    #[test]
    fn a_cancelled_run_stays_cancelled_and_the_model_stays_the_servers() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.server_notices();
        with.remote.answer_run(Err(RunError::Cancelled));

        let result = with.test.dictate(2);

        assert!(cancelled(&result), "{result:?}");
        let test = &with.test;
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
        assert_eq!(with.server_notices(), Vec::new());
        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    }

    #[test]
    fn a_cancel_reaches_the_servers_run() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        with.test.manager.cancel_transcription();

        assert_eq!(with.remote.cancels(), 1);
    }

    #[test]
    fn a_failure_after_a_cancel_is_a_cancel_and_this_computer_is_not_asked() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.server_notices();
        let manager = with.test.manager.clone();
        *lock(&with.engine.during_run) = Some(Box::new(move || manager.cancel_transcription()));
        with.remote
            .answer_run(Err(RunError::Failed("the wait was ended".to_string())));

        let result = with.test.dictate(2);

        assert!(cancelled(&result), "{result:?}");
        let test = &with.test;
        assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
        assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
        assert_eq!(with.server_notices(), Vec::new());
    }

    #[test]
    fn unloading_lets_the_server_go_of_the_model() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        with.test.manager.unload_model().unwrap();

        assert_eq!(with.remote.unloads(), 1);
        assert!(!with.test.manager.is_model_loaded());
        assert_eq!(with.test.manager.holding_engine(), None);
        assert_eq!(with.test.manager.piece_limits(), PieceLimits::WORKER);
    }

    #[test]
    fn a_load_this_computer_takes_ends_what_the_server_held() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

        // Nemotron is none of the server's models.
        with.remote
            .answer_load(Err("the server doesn't offer the model".to_string()));
        with.test.manager.load_model(&id(NEMOTRON)).unwrap();

        assert_eq!(with.remote.unloads(), 1);
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(with.test.worker.loads(), vec![with.test.file(NEMOTRON)]);
    }

    #[test]
    fn a_load_that_names_its_device_or_an_engine_of_this_computer_is_none_of_the_servers() {
        let with = with_server(true);
        with.server_is_there();
        let manager = &with.test.manager;

        manager.load_model_with_device(&id(ULTRA), Some(0)).unwrap();
        assert_eq!(manager.holding_engine(), Some(Engine::Worker));

        manager.force_engine(Some(Engine::Worker));
        manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(manager.holding_engine(), Some(Engine::Worker));

        manager.force_engine(Some(Engine::Sharplight));
        manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));
        assert!(with.remote.loads().is_empty(), "{:?}", with.remote.loads());

        // An engine named as the server gets the model like one named by
        // nobody.
        manager.force_engine(Some(Engine::Server));
        manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(manager.holding_engine(), Some(Engine::Server));
    }

    #[test]
    fn once_the_server_has_a_session_again_the_model_goes_back_to_it_at_its_next_use() {
        let with = with_server(false);
        with.link.set();
        with.remote
            .answer_load(Err("no session with the server".to_string()));
        let manager = &with.test.manager;
        manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(with.server_notices(), vec![said_so()]);
        // Nothing is due while the server is away.
        assert!(!manager.initiate_model_load(&id(ULTRA), true));

        // The link has its session, and the app says so.
        with.server_is_there();
        manager.server_session_opened();

        // The next dictation's start loads the model again, in the server.
        assert!(manager.initiate_model_load(&id(ULTRA), true));
        assert!(wait_until(
            || manager.holding_engine() == Some(Engine::Server)
        ));
        assert!(with.test.worker.loaded().is_none());
        assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);
        // The notice has ended.
        assert_eq!(
            with.server_notices(),
            vec![NoticeCall::Clear(
                NoticeSource::Model,
                Some(NoticeCode::ServerDidNotTranscribe)
            )]
        );
    }

    #[test]
    fn a_session_that_opens_changes_nothing_for_a_model_the_server_does_not_take() {
        let with = with_server(false);
        let manager = &with.test.manager;
        // No server is set.
        manager.load_model(&id(ULTRA)).unwrap();
        manager.server_session_opened();
        assert!(!manager.initiate_model_load(&id(ULTRA), true));

        // A server is there, with other models.
        with.link
            .connected(vec![offered("another-model", false, true)]);
        manager.server_session_opened();
        assert!(!manager.initiate_model_load(&id(ULTRA), true));

        // And one that holds the model already has nothing to take back.
        with.server_is_there();
        manager.server_session_opened();
        assert!(manager.initiate_model_load(&id(ULTRA), true));
        assert!(wait_until(
            || manager.holding_engine() == Some(Engine::Server)
        ));
        manager.server_session_opened();
        assert!(!manager.initiate_model_load(&id(ULTRA), true));
    }

    #[test]
    fn the_settings_line_names_the_server_as_the_engine_that_holds_the_model() {
        let with = with_server(true);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(
            serde_json::to_value(with.test.manager.recognition_state(&id(ULTRA))).unwrap()
                ["holding"],
            "server"
        );
    }

    // DanyWhere: what History says of a text a DanyWhere server had to do
    // with (`danywhere_core::history_versions::VersionStep::server`).

    use danywhere_core::history_versions::{ServerPart, StepServer};
    use danywhere_core::speech_server::testing::SERVER_NAME;

    /// What the transcription of `seconds` of audio says of the server.
    fn servers_part(test: &Setup, seconds: usize) -> Option<StepServer> {
        test.manager
            .transcribe_batch(vec![0.0; seconds * SECOND], &test.settings)
            .unwrap()
            .server
    }

    /// The name the server of the tests gives while a session is open.
    fn named() -> Option<String> {
        Some(SERVER_NAME.to_string())
    }

    #[test]
    fn a_text_the_server_wrote_says_so_with_the_servers_name() {
        let with = with_server(true);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(servers_part(&with.test, 2), Some(StepServer::ran(named())));
        // A long recording whose every piece the server ran says the same.
        assert_eq!(
            servers_part(&with.test, 100),
            Some(StepServer::ran(named()))
        );
        assert!(with.remote.runs().len() >= 5, "{:?}", with.remote.runs());
    }

    #[test]
    fn without_a_server_set_a_text_says_nothing_of_one() {
        // A server's recognition that no settings name.
        let with = with_server(false);
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(servers_part(&with.test, 2), None);
        // And an app that has none.
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(servers_part(&test, 2), None);
    }

    #[test]
    fn a_text_written_here_for_lack_of_a_session_says_the_server_was_not_reached() {
        let with = with_server(false);
        with.link.set();
        with.remote
            .answer_load(Err("no session with the server".to_string()));
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        // No session ever told the server's name.
        assert_eq!(
            servers_part(&with.test, 2),
            Some(StepServer::here(None, ServerPart::Unreachable, false))
        );
    }

    #[test]
    fn a_text_written_here_because_the_server_does_not_offer_the_model_says_so() {
        let with = with_server(false);
        with.link
            .connected(vec![offered("another-model", false, true)]);
        with.remote
            .answer_load(Err("the server doesn't offer the model".to_string()));
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            servers_part(&with.test, 2),
            Some(StepServer::here(named(), ServerPart::NotOffered, false))
        );
    }

    #[test]
    fn a_run_the_server_fails_says_so_and_that_the_server_got_the_audio() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        // The server had the run and gave no text for it.
        with.remote.answer_run(Err(RunError::Failed(
            "the server ran nothing (EngineFailed)".to_string(),
        )));
        // The session went after it: the name is the one the server gave
        // when it took the model.
        with.link.gone();

        assert_eq!(
            servers_part(&with.test, 3),
            Some(StepServer::here(named(), ServerPart::Failed, true))
        );
        // Until the model is loaded again this computer writes for that
        // reason, and the server gets nothing.
        assert_eq!(
            servers_part(&with.test, 1),
            Some(StepServer::here(named(), ServerPart::Failed, false))
        );
        assert_eq!(with.remote.runs().len(), 1);
    }

    // Found in Dev on 2026-12-08: the session went after the server had
    // taken the model, the next dictation found none within three seconds,
    // and History said "the server couldn't do it" and "sent to the
    // server" of audio that never left this computer.
    #[test]
    fn a_run_that_finds_no_session_says_the_server_was_not_reached_and_got_nothing() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.server_notices();
        // The session is gone, and the run waited for a new one in vain.
        with.link.gone();
        with.remote.answer_run(Err(RunError::Unreachable {
            reason: "no session with the server within three seconds".to_string(),
            sent: false,
        }));

        // The name is the one the server gave when it took the model.
        assert_eq!(
            servers_part(&with.test, 3),
            Some(StepServer::here(named(), ServerPart::Unreachable, false))
        );
        // This computer wrote the text, and the notice says so.
        assert_eq!(
            with.test.worker.runs(),
            vec![(3 * SECOND, Some("de".to_string()))]
        );
        assert_eq!(with.server_notices(), vec![said_so()]);
        // Until the model is loaded again this computer writes for that
        // reason, and the server gets nothing.
        assert_eq!(
            servers_part(&with.test, 1),
            Some(StepServer::here(named(), ServerPart::Unreachable, false))
        );
        assert_eq!(with.remote.runs().len(), 1);
    }

    #[test]
    fn a_run_whose_connection_went_after_its_audio_says_not_reached_and_sent() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        // The audio went out, then the connection went, and no new session
        // answered in time.
        with.remote.answer_run(Err(RunError::Unreachable {
            reason: "no answer within three seconds after the connection to the server was lost"
                .to_string(),
            sent: true,
        }));
        with.link.gone();

        assert_eq!(
            servers_part(&with.test, 3),
            Some(StepServer::here(named(), ServerPart::Unreachable, true))
        );
        // The text after it never left this computer.
        assert_eq!(
            servers_part(&with.test, 1),
            Some(StepServer::here(named(), ServerPart::Unreachable, false))
        );
        assert_eq!(with.remote.runs().len(), 1);
    }

    #[test]
    fn a_long_recording_the_server_fails_midway_says_it_failed_and_got_audio() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        // The first piece is the server's; it fails the second.
        with.remote.answer_run(Ok(RunText {
            text: "the first piece".to_string(),
            language: None,
        }));
        with.remote
            .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

        assert_eq!(
            servers_part(&with.test, 100),
            Some(StepServer::here(named(), ServerPart::Failed, true))
        );
        assert_eq!(with.remote.runs().len(), 2);
        assert!(with.test.worker.runs().len() >= 3);
    }

    #[test]
    fn a_load_that_is_this_computers_by_its_own_words_says_the_server_was_not_asked() {
        let with = with_server(false);
        with.server_is_there();
        with.test
            .manager
            .load_model_with_device(&id(ULTRA), Some(0))
            .unwrap();

        assert_eq!(
            servers_part(&with.test, 2),
            Some(StepServer::here(named(), ServerPart::NotAsked, false))
        );
        assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
    }

    #[test]
    fn a_server_set_or_taken_away_after_the_load_counts_as_it_is_now() {
        let with = with_server(false);
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(servers_part(&with.test, 1), None);

        // Set since, and not reached.
        with.link.set();
        assert_eq!(
            servers_part(&with.test, 1),
            Some(StepServer::here(None, ServerPart::Unreachable, false))
        );
        // Reached, with other models.
        with.link
            .connected(vec![offered("another-model", false, true)]);
        assert_eq!(
            servers_part(&with.test, 1),
            Some(StepServer::here(named(), ServerPart::NotOffered, false))
        );
        // Taken away again: nothing is said, as before there were servers.
        with.link.off();
        assert_eq!(servers_part(&with.test, 1), None);
    }

    #[test]
    fn a_server_taken_away_after_it_failed_a_run_is_said_nothing_of_any_more() {
        let with = with_server(false);
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.remote
            .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
        assert_eq!(
            servers_part(&with.test, 2),
            Some(StepServer::here(named(), ServerPart::Failed, true))
        );

        with.link.off();
        assert_eq!(servers_part(&with.test, 2), None);
    }
}
