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
    run_deadline, CancelMark, Decoded, EngineError, LoadSpec, LoadedInfo, Unloading,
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
mod tests;
