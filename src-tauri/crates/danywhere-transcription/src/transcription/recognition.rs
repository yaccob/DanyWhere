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
//! - **What the helper fails is tried another way, in silence** (`rescue`,
//!   by the rule `danywhere_core::helper_rescue`): in a fresh helper, then in
//!   one on the CPU, then in the worker, with the same audio. The model stays
//!   where that worked until the helper's rest is over or it is loaded
//!   again. Each step leaves one line in the log, and no dictation is lost.
//! - **A helper that hangs costs a dictation seconds, not minutes.** The
//!   rule hands the helper only a model it is prepared for, so that load
//!   gets a short limit of its own (`PREPARED_LOAD_LIMIT`), and so does the
//!   model's second load in a run that has to start the helper again. Only a
//!   load that names its engine (`--engine sharplight`) keeps the worker's.
//!   A run gets the limit of `danywhere_core::helper_rescue::run_limit`.
//! - **A cancel is no failure.** It ends the helper's process as it ends the
//!   worker, the run reports that it was cancelled, and nothing runs it again.
//!   One that comes after half of a run's limit says that the run hung: the
//!   helper rests there, and the next dictation's model is loaded elsewhere.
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

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::engine_types::{Decoded, EngineError, LoadSpec, LoadedInfo, RunOptions};
use danywhere_core::decode_policy::{piece_limits, whole_limits, PieceLimits, PieceModel};
use danywhere_core::helper_rescue::run_limit;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{
    Engine, LoadRequest, RunAhead, SharplightRecognition, Switch, Unavailable,
};
use helper::{request_of, MAX_RUN_SAMPLES};
use log::warn;
use rescue::Ended;
use serde::Serialize;
use server::{KeptHere, ServerHeld, ServerRun};
use specta::Type;

use super::TranscriptionManager;
use crate::cancels::CancelMark;
use crate::engine_supervisor::Unloading;

// What the speech helper on Sharplight has of it alone.
mod helper;
// What follows when the helper fails a load or a run
// (`danywhere_core::helper_rescue`).
mod rescue;
// What a DanyWhere server or a Sharplight server has of it alone.
mod server;

/// How long a load may take that nothing says the helper is prepared for:
/// one a run without a window names Sharplight for (`--engine`), which may
/// be the helper's first with the model, and a DanyWhere server's. The
/// worker's own limit for a load; a first start that compiles its kernels
/// stays far below it.
const LOAD_LIMIT: Duration = Duration::from_secs(180);

/// A model in the helper: what it reads as while it is loaded there, and what
/// the worker loads when a run sends it back.
#[derive(Clone)]
struct Held {
    info: LoadedInfo,
    spec: LoadSpec,
    /// What the helper was told to load it with.
    request: LoadRequest,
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
    /// The model isn't where the settings want it because the helper failed
    /// it or rested: it goes back there once the rest is over
    /// ([`TranscriptionManager::helper_is_due`]).
    fell_back: AtomicBool,
    /// The model's own stream in the helper didn't end in time, and why: the
    /// recording's run needn't find out again that the helper hangs.
    stream_hung: Mutex<Option<String>>,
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
            .or_else(|| self.helper_rests_where_chosen(recognition))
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
            .or_else(|| self.helper_rests_where_chosen(recognition))
    }

    /// Says that the helper keeps failing while it rests on the CPU and the
    /// settings chose the CPU: the rule counts it as failing only where it
    /// rests on the GPU too, and the CPU would stand in for that.
    fn helper_rests_where_chosen(
        &self,
        recognition: &SharplightRecognition,
    ) -> Option<Unavailable> {
        (self.helper_on_cpu() && recognition.engine().rests(true)).then_some(Unavailable::Failing)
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
            self.sharplight.fell_back.store(false, Ordering::SeqCst);
            *lock(&self.sharplight.stream_hung) = None;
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
                if let Some(info) = self.load_in_sharplight(model_id, model, &spec, pinned)? {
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
        self.load_in_worker(spec).map(|info| (info, Engine::Worker))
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

    /// The model's own stream in the helper didn't end in time (`reason`):
    /// the recording's run begins with what follows a hang.
    pub(super) fn stream_hung(&self, reason: &str) {
        *lock(&self.sharplight.stream_hung) = Some(reason.to_string());
    }

    /// A recording's stream begins in the helper: that the one before it
    /// hung says nothing of this recording's run.
    pub(super) fn stream_begins(&self) {
        *lock(&self.sharplight.stream_hung) = None;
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
            return self.run_in_worker(mark, pcm, run);
        };
        if lock(&self.sharplight.held).is_none() {
            return self.run_in_worker(mark, pcm, run);
        }
        let _turn = lock(&self.sharplight.turn);
        // Let go of, or given back to the worker, while this run waited.
        let Some(held) = lock(&self.sharplight.held).clone() else {
            return self.run_in_worker(mark, pcm, run);
        };
        if self.cancels.since(mark) {
            return Err(EngineError::Cancelled);
        }
        if pcm.len() > MAX_RUN_SAMPLES {
            let reason = "more audio in one piece than the helper takes";
            return self.give_to_worker(recognition, held, reason, mark, pcm, run);
        }
        let first = match lock(&self.sharplight.stream_hung).take() {
            // The model's own stream of this recording hung already.
            Some(reason) => Err(Ended::timed_out(reason)),
            None => {
                let request = request_of(&held.info, run);
                let limit = run_limit(held.info.on_gpu, pcm.len());
                self.ask_helper(recognition, mark, &pcm, &request, limit)
            }
        };
        match first {
            Ok(decoded) => Ok(decoded),
            Err(Ended::Cancelled) => Err(EngineError::Cancelled),
            Err(Ended::Failed { how, reason }) => {
                self.run_another_way(recognition, held, (how, reason), mark, pcm, run)
            }
        }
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

#[cfg(test)]
mod tests;
