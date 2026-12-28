//! DanyWhere: the dictation's model in one of two engines: the speech helper
//! `danywhere-live-host` on Sharplight on this computer, or a server set in
//! the settings (`danywhere_core::recognition`). Here the manager loads, runs
//! and lets go:
//!
//! - **One engine holds the model.** A server's goes before the helper
//!   loads, and the helper's before a server takes it.
//! - **What the helper fails is tried another way, in silence** (`rescue`,
//!   by the rule `danywhere_core::helper_rescue`): in a fresh helper, then in
//!   one on the CPU, with the same audio. The model stays where that worked
//!   until the helper's rest is over or it is loaded again. Each step leaves
//!   one line in the log. What fails on the CPU too fails with an error that
//!   says what helps (`danywhere_core::speech_failure`), and the recording
//!   waits in History: no dictation is lost.
//! - **No dictation waits for the GPU's preparation.** Before a model runs on
//!   the GPU for the first time, after a download or an update, what the GPU
//!   runs has to be compiled. The app does that in the background
//!   (`speech_prepare`), and the CPU runs the model until then
//!   (`Preparation::Pending`); its next use after that takes it to the GPU.
//! - **A helper that hangs costs a dictation seconds, not minutes.** A load
//!   of a model the helper is prepared for gets a short limit of its own
//!   (`PREPARED_LOAD_LIMIT`), one on the CPU another (`CPU_LOAD_LIMIT`), and
//!   so does the model's second load in a run that has to start the helper
//!   again. A run gets the limit of
//!   `danywhere_core::helper_rescue::run_limit`.
//! - **A cancel is no failure.** It ends the helper's process, the run
//!   reports that it was cancelled, and nothing runs it again. One that
//!   comes after half of a run's limit says that the run hung: the helper
//!   rests there, and the next dictation's model is loaded elsewhere.
//! - **Whisper gets what it can use.** Its runs in the helper carry the word
//!   lists (the helper makes the model's prompt of them), the wish to
//!   translate where the model does, and a second try at what looks failed.
//!   Only where the helper says it passes these on. And it gets the recording
//!   whole, up to the nine minutes the helper takes in one frame
//!   (`PieceLimits::SHARPLIGHT_WHISPER`), here as on a server: in DanyWhere's
//!   pieces of 30 s it left out a passage.
//! - **A model chosen for this computer never goes to a server**
//!   (`danywhere_core::model_choice`): no server is asked to take it, a run
//!   with it goes to the helper alone (`RunOptions::only_here`), and where it
//!   can't run here it fails as it would without a server.
//! - **A server set in the settings comes first otherwise.** One that offers the model
//!   holds it (`danywhere_core::speech_server`), and this computer loads
//!   nothing. A server that doesn't answer when the model is loaded, or fails
//!   a run, hands the model to this computer, which loads it and runs the
//!   same audio; a server whose link finds it unreachable for a dictation
//!   meanwhile hands it back at once, and this computer loads it while the
//!   person still speaks (`server_away`; a look's ask doesn't); a
//!   notice says so, because the text came from another place than the one
//!   set up. Once the server has a session again, or a Sharplight server's
//!   link reaches it again (`server_reached_again`), a model this computer
//!   holds because the server wasn't reached goes back to it at its next
//!   use; one the server failed a run of stays here until it is loaded
//!   again.
//! - **A server that takes a piece and doesn't answer isn't given up, and
//!   isn't waited for alone** (`here_too`): this computer runs the same
//!   audio beside it, and the first text counts.
//! - **One at a time, in the order they came.** A load, a run and an unload
//!   of the helper never cut into each other: an unload asked for during a
//!   run waits for it instead of ending its process.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread::{self, ThreadId};
use std::time::Duration;

use crate::cancels::CancelMark;
use crate::engine_types::{Decoded, EngineError, LoadSpec, LoadedInfo, RunOptions};
use danywhere_core::decode_policy::{piece_limits, PieceLimits, PieceModel};
use danywhere_core::helper_rescue::run_limit;
use danywhere_core::history_versions::StepServer;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{Engine, LoadRequest, RunAhead};
use danywhere_core::server_sign::Holder;
use helper::{request_of, MAX_RUN_SAMPLES};
use log::warn;
use rescue::Ended;
pub use server::DictationRuns;
use server::{KeptHere, ServerHeld, ServerRun, UnderWay};

use super::TranscriptionManager;

// What the speech helper on Sharplight has of it alone.
mod helper;
// DanyWhere: a piece a server doesn't answer, run here beside it.
mod here_too;
// What follows when the helper fails a load or a run
// (`danywhere_core::helper_rescue`).
mod pause_clock;
mod rescue;
// What a DanyWhere server or a Sharplight server has of it alone.
mod server;

/// How long a load may take that nothing says the helper is prepared for,
/// and a DanyWhere server's (`helper_rescue::LOAD_LIMIT`).
const LOAD_LIMIT: Duration = danywhere_core::helper_rescue::LOAD_LIMIT;

/// A model in the helper: what it reads as while it is loaded there, and
/// what it was loaded from.
#[derive(Clone)]
struct Held {
    /// The model's id, as the app knows it.
    model_id: String,
    info: LoadedInfo,
    spec: LoadSpec,
    /// What the helper was told to load it with.
    request: LoadRequest,
}

/// What the helper and a server hold for the manager, and whose turn it is
/// to ask them.
#[derive(Default)]
pub(super) struct SharplightSide {
    /// The model the helper holds; `None` while a server holds the model, or
    /// nobody.
    held: Mutex<Option<Held>>,
    /// DanyWhere: the backend the helper held the model on last, kept after
    /// the model was let go, for as long as the app runs
    /// ([`TranscriptionManager::last_helper_backend`]).
    last_backend: Mutex<Option<String>>,
    /// The model a DanyWhere server holds; `None` while this computer holds
    /// it, or nobody.
    server: Mutex<Option<ServerHeld>>,
    /// Why this computer holds the model although a server is set, where
    /// that lasts until the next load; `None` otherwise.
    kept_here: Mutex<Option<KeptHere>>,
    /// The model isn't where the settings want it because the helper failed
    /// it, rested, or wasn't prepared for it there: it goes there once the
    /// rest is over and the preparation done
    /// ([`TranscriptionManager::helper_is_due`]).
    fell_back: AtomicBool,
    /// The server answered a piece this computer ran beside it (`here_too`):
    /// what the helper does for that piece ends, and nothing is tried
    /// another way.
    here_too_over: AtomicBool,
    /// The model's own stream in the helper didn't end in time, and why: the
    /// recording's run needn't find out again that the helper hangs.
    stream_hung: Mutex<Option<String>>,
    /// Held for each load, run and unload of the helper: they come one at a
    /// time, in the order they were asked for.
    turn: Mutex<()>,
    /// Counts the loads. An unload that had to wait for its turn leaves the
    /// helper alone when a load came since it was asked for: that load
    /// brought a model of its own.
    loads: AtomicU64,
    /// The dictation under way: its session, what of its audio went to a
    /// server and whether a load due at the next use is its own
    /// (`danywhere_core::server_sign`).
    under_way: Mutex<UnderWay>,
    /// For each thread whose runs are a dictation's now, its session
    /// (`TranscriptionManager::runs_of_dictation`); a thread without an
    /// entry runs for nobody's sign (History's, a file's).
    dictation_runs: Mutex<HashMap<ThreadId, server::ThreadRuns>>,
    /// How long a model this computer took back from a server that refused
    /// its piece, or was busy, stays here before it goes back
    /// ([`server::BACK_AFTER_REFUSAL`]; tests shorten it).
    back_after_refusal: Mutex<Option<Duration>>,
    /// The clock that pause runs on: the computer's, or one a test moves.
    pause_clock: pause_clock::PauseClock,
    /// A thread waits for the end of that pause to give the model back
    /// (`TranscriptionManager::give_back_to_server`).
    back_waits: AtomicBool,
    /// DanyWhere: for each thread that transcribes a dictation's recording
    /// now ([`TranscriptionManager::transcribe_recording`]), what a server
    /// had to do with each of its runs whose audio reached it, so that one
    /// that ends without a text still says the server got the recording
    /// (`danywhere_core::sent_recording`). Only those threads collect.
    audio_at_server: Mutex<HashMap<ThreadId, Vec<StepServer>>>,
    /// Tests: runs on the loading thread once a load let go of its turn,
    /// before the load is told to anybody
    /// ([`TranscriptionManager::after_load_turn`]).
    #[cfg(test)]
    after_load: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SharplightSide {
    /// The helper holds `held` now; its backend is what it last ran on.
    fn hold(&self, held: Held) {
        *lock(&self.last_backend) = Some(held.info.backend.clone());
        *lock(&self.held) = Some(held);
    }
}

impl TranscriptionManager {
    /// DanyWhere: from now on this thread's runs whose audio reaches a
    /// server are kept ([`Self::audio_at_server`]).
    pub(crate) fn collect_audio_at_server(&self) {
        lock(&self.sharplight.audio_at_server).insert(thread::current().id(), Vec::new());
    }

    /// DanyWhere: a run of this thread's whose audio reached a server, with
    /// what the server had to do with it.
    pub(super) fn audio_reached_server(&self, part: StepServer) {
        if let Some(runs) = lock(&self.sharplight.audio_at_server).get_mut(&thread::current().id())
        {
            runs.push(part);
        }
    }

    /// DanyWhere: what a server had to do with this thread's runs since
    /// [`Self::collect_audio_at_server`], and the end of that: `None` where
    /// no audio reached one.
    pub(crate) fn audio_at_server(&self) -> Option<StepServer> {
        let runs = lock(&self.sharplight.audio_at_server).remove(&thread::current().id())?;
        StepServer::of_runs(runs.into_iter().map(Some))
    }
}

/// An unload under way ([`TranscriptionManager::let_go`]). The model reads
/// as unloaded already; dropping this waits for nothing.
pub(super) struct LettingGo {
    /// The helper's unload, where it had to wait for a load or run.
    helper: Option<thread::JoinHandle<()>>,
}

impl LettingGo {
    /// Waits until the helper is let go, which frees all of the model's
    /// memory (e.g. before its file is deleted).
    pub(super) fn wait(self) {
        if let Some(helper) = self.helper {
            let _ = helper.join();
        }
    }
}

impl TranscriptionManager {
    /// Tests: what [`SharplightSide::after_load`] holds, in the moment
    /// between a load's turn and the rest of `load_model`.
    #[cfg(test)]
    pub(super) fn after_load_turn(&self) {
        if let Some(happens) = lock(&self.sharplight.after_load).as_mut() {
            happens();
        }
    }

    /// DanyWhere: the backend the helper held a model on last
    /// (`sharplight-<provider>`), also once that model was let go; `None`
    /// while the helper never held one since the app's start. "Report a
    /// problem" says by it what dictations here ran on.
    pub fn last_helper_backend(&self) -> Option<String> {
        lock(&self.sharplight.last_backend).clone()
    }

    /// The loaded model, whichever engine holds it. A snapshot; never waits.
    pub(super) fn loaded_info(&self) -> Option<LoadedInfo> {
        if let Some(held) = lock(&self.sharplight.server).as_ref() {
            return Some(held.info.clone());
        }
        lock(&self.sharplight.held)
            .as_ref()
            .map(|held| held.info.clone())
    }

    /// Whether the helper loads a model or runs one now, on whichever device:
    /// what else it could do on this computer, such as preparing the GPU for
    /// a model, would slow a dictation's text down. Never waits.
    pub fn helper_at_work(&self) -> bool {
        // Each load, run and unload holds its turn.
        matches!(
            self.sharplight.turn.try_lock(),
            Err(TryLockError::WouldBlock)
        )
    }

    /// The engine that holds the model now; `None` while no model is loaded.
    pub fn holding_engine(&self) -> Option<Engine> {
        if lock(&self.sharplight.server).is_some() {
            return Some(Engine::Server);
        }
        lock(&self.sharplight.held)
            .as_ref()
            .map(|_| Engine::Sharplight)
    }

    /// Who holds which model now, for the next use: `Holder::Loading` while
    /// a load is under way or due at the model's next use, as after the
    /// server was reached again, since that load decides where the model
    /// goes. The overlay's sign asks
    /// [`dictation_holder`](Self::dictation_holder), which is the dictation
    /// under way's. A snapshot; waits for nothing but a flag's lock.
    pub fn holder(&self) -> Holder {
        self.holder_or_loading(self.reload_model_on_next_use.load(Ordering::Acquire))
    }

    /// Who holds which model now; `Holder::Loading` while a load is under
    /// way, or where `due`.
    fn holder_or_loading(&self, due: bool) -> Holder {
        let loading = *self
            .is_loading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if loading || due {
            return Holder::Loading;
        }
        if let Some(held) = lock(&self.sharplight.server).as_ref() {
            return Holder::Server {
                model_id: held.model_id.clone(),
                name: held.name.clone(),
                runs_here: held.runs_here,
            };
        }
        lock(&self.sharplight.held)
            .as_ref()
            .map_or(Holder::Nobody, |held| Holder::Here {
                model_id: held.model_id.clone(),
            })
    }

    /// How long the pieces of a long recording are for the model held now:
    /// Whisper gets a recording of up to nine minutes whole, here as on a
    /// server, which runs it on Sharplight too.
    pub(super) fn piece_limits(&self) -> PieceLimits {
        piece_limits(
            self.loaded_info()
                .map_or(PieceModel::Other, |info| PieceModel::of_arch(&info.arch)),
        )
    }

    /// The model `model_id` is loaded: it is the current model from now on.
    /// Called in the turn of the load, so that whatever looks at the model
    /// in its own turn after that load (`give_back_to_server`) finds it,
    /// and never only once the load let go of its turn.
    fn name_loaded(&self, model_id: &str) {
        *self
            .current_model_id
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(model_id.to_string());
    }

    /// DanyWhere: `model` is chosen for this computer and the helper holds
    /// that very model already, loaded as the server's line because the
    /// server wasn't there: it is this computer's from now on, and no
    /// dictation waits for a load of the same file.
    pub(super) fn take_as_here(&self, model: &str) {
        let plain = danywhere_core::model_choice::model_of(model);
        if plain == model || lock(&self.sharplight.server).is_some() {
            return;
        }
        if let Some(held) = lock(&self.sharplight.held)
            .as_mut()
            .filter(|held| held.model_id == plain)
        {
            held.model_id = model.to_string();
            *lock(&self.sharplight.kept_here) = Some(KeptHere::not_asked());
            self.name_loaded(model);
        }
    }

    /// Loads `spec`, the file of the model `model_id`: in a DanyWhere server
    /// that is set and offers it, else in this computer's speech helper; says
    /// which. DanyWhere: where the model doesn't run here (`runs_here`: its
    /// files are missing, or the computer runs no speech models), only the
    /// server loads it; where it doesn't, the load fails with
    /// `EngineError::ServerNeeded`, nothing of this computer's holds a model
    /// after it, and nothing is said: the dictation's end says why.
    pub(super) fn load_in_either(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: LoadSpec,
        runs_here: bool,
    ) -> Result<(LoadedInfo, Engine), EngineError> {
        {
            let _turn = lock(&self.sharplight.turn);
            self.sharplight.loads.fetch_add(1, Ordering::SeqCst);
            self.sharplight.fell_back.store(false, Ordering::SeqCst);
            *lock(&self.sharplight.stream_hung) = None;
            match self.load_in_server(model_id, model, &spec, runs_here) {
                Ok(info) => {
                    *lock(&self.sharplight.kept_here) = None;
                    self.name_loaded(model_id);
                    return Ok((info, Engine::Server));
                }
                Err(kept) => *lock(&self.sharplight.kept_here) = kept,
            }
            if runs_here {
                // This computer loads: a server that still holds a model, an
                // older one, lets it go first.
                if lock(&self.sharplight.server).take().is_some() {
                    if let Some(server) = &self.host.server {
                        server.engine().unload();
                    }
                }
                let info = self.load_in_helper(model_id, model, &spec)?;
                self.name_loaded(model_id);
                return Ok((info, Engine::Sharplight));
            }
        }
        let named = danywhere_core::model_choice::for_log(model_id);
        warn!(
            "The server didn't take the model '{named}', which doesn't run on this computer; \
             nothing loads it here"
        );
        // An older model of this computer's goes too: nothing reads as
        // loaded that the dictation's settings didn't choose.
        drop(self.let_go());
        Err(EngineError::ServerNeeded {
            model: model_id.to_string(),
        })
    }

    /// One run of a transcription that began at `mark`, by the engine that
    /// holds the model. `ahead`: what a server was sent of the audio while it
    /// was spoken (`ahead`).
    pub(super) fn run_piece(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        ahead: Option<Box<dyn RunAhead>>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        // DanyWhere: whether a server got this audio and didn't run it.
        let mut sent = false;
        // DanyWhere: a run that is to stay here never goes there, whoever
        // holds a model by now.
        if let Some(server) = self.host.server.as_ref().filter(|_| !run.only_here) {
            if lock(&self.sharplight.server).is_some() {
                match self.run_in_server(server, mark, &pcm, ahead, run) {
                    ServerRun::Done(result) => return *result,
                    // This computer holds the model now, and runs the same
                    // audio.
                    ServerRun::BackHere { sent: got } => sent = got,
                }
            }
        }
        let mut decoded = {
            let _turn = lock(&self.sharplight.turn);
            self.run_in_helper(mark, &pcm, run)?
        };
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

    /// [`run_piece`](Self::run_piece) by this computer's speech helper, in
    /// the manager's turn.
    fn run_in_helper(
        &self,
        mark: CancelMark,
        pcm: &[f32],
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        // None: let go of while this run waited.
        let held = lock(&self.sharplight.held).clone();
        let (Some(recognition), Some(held)) = (&self.host.recognition, held) else {
            return Err(EngineError::Failed(
                "no transcription model is loaded".to_string(),
            ));
        };
        if self.cancels.since(mark) {
            return Err(EngineError::Cancelled);
        }
        // Every recording is cut into pieces the helper takes.
        if pcm.len() > MAX_RUN_SAMPLES {
            return Err(EngineError::Failed(
                "more audio in one piece than the speech helper takes".to_string(),
            ));
        }
        let first = match lock(&self.sharplight.stream_hung).take() {
            // The model's own stream of this recording hung already.
            Some(reason) => Err(Ended::timed_out(reason)),
            None => {
                let request = request_of(&held.info, run);
                let limit = run_limit(held.info.on_gpu, pcm.len());
                self.ask_helper(recognition, mark, pcm, &request, limit)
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
        let held = lock(&self.sharplight.held).take().is_some();
        let helper = self
            .host
            .recognition
            .as_ref()
            .and_then(|recognition| self.let_helper_go(recognition, held));
        LettingGo { helper }
    }

    /// The engines' part of a cancel: ends the helper's process if a run
    /// waits for it, which then reports that it was cancelled.
    pub(super) fn cancel_engines(&self) {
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
