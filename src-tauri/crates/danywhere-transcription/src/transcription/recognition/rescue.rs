//! What follows when the speech helper fails a load or a run: the same in a
//! fresh process, then on the CPU, then in the transcription worker, by the
//! rule `danywhere_core::helper_rescue`. The worker is the last step alone
//! ([`TranscriptionManager::give_to_worker`] and, for a load, the caller):
//! without it what fails on the CPU fails with an error, and a dictation's
//! recording waits in History.

use std::sync::atomic::Ordering;
use std::time::Duration;

use log::{info, warn};

use super::helper::{placed, request_of};
use super::{lock, Held};
use crate::engine_supervisor::{CancelMark, Decoded, EngineError};
use crate::engine_types::{RunOptions, Transcript};
use crate::transcription::TranscriptionManager;
use danywhere_core::helper_rescue::{next, retry_limit, Failure, Next, Tried};
use danywhere_core::recognition::{
    LoadError, LoadRequest, Loaded, RunEngine, RunError, RunRequest, SharplightRecognition,
};

/// How something asked of the helper ended without a result.
pub(super) enum Ended {
    /// A cancel stopped it: nothing runs it again.
    Cancelled,
    /// The helper failed it.
    Failed { how: Failure, reason: String },
}

impl Ended {
    /// The helper didn't answer in time.
    pub(super) fn timed_out(reason: String) -> Self {
        Self::Failed {
            how: Failure::TimedOut,
            reason,
        }
    }
}

impl From<LoadError> for Ended {
    fn from(LoadError { how, reason }: LoadError) -> Self {
        Self::Failed { how, reason }
    }
}

impl From<RunError> for Ended {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Cancelled => Self::Cancelled,
            RunError::TimedOut(reason) => Self::timed_out(reason),
            RunError::Failed(reason) | RunError::Unreachable { reason, .. } => Self::Failed {
                how: Failure::Broke,
                reason,
            },
        }
    }
}

impl TranscriptionManager {
    /// Tries with the helper what follows the failure `failed` of a load
    /// with `request` or of a run on it, until `attempt` gives a result or
    /// only the worker is left. `attempt` gets what to load the model with
    /// and whether something follows it; `on_cpu`: it was on the CPU that
    /// the helper failed. `Err` is the last failure.
    fn try_again<T>(
        &self,
        engine: &dyn RunEngine,
        mut request: LoadRequest,
        on_cpu: bool,
        mut failed: (Failure, String),
        mut attempt: impl FnMut(&LoadRequest, bool) -> Result<T, Ended>,
    ) -> Result<T, Ended> {
        let worker = self.worker_takes_over(&request.model);
        let mut tried = Tried {
            on_cpu,
            retry: false,
        };
        loop {
            let (how, reason) = failed;
            let step = next(how, tried, engine.rests(request.cpu_only), worker);
            let way = match step {
                Some(Next::Again) => "a fresh helper tries it again",
                Some(Next::OnCpu) => "a fresh helper tries it on the CPU",
                Some(Next::Worker) | None => return Err(Ended::Failed { how, reason }),
            };
            warn!("Sharplight failed ({reason}); {way}");
            tried.retry = true;
            if step == Some(Next::OnCpu) {
                tried.on_cpu = true;
                request.cpu_only = true;
                // Back to the GPU once the helper has rested there.
                self.sharplight.fell_back.store(true, Ordering::SeqCst);
            }
            match attempt(&request, worker || !tried.on_cpu) {
                Err(Ended::Failed { how, reason }) => failed = (how, reason),
                ended => return ended,
            }
        }
    }

    /// Loads the model another way after the helper failed `request` as
    /// `failed`, each try given `limit`: what it is loaded on and with; or
    /// the last failure, after which the worker loads it.
    pub(super) fn load_another_way(
        &self,
        recognition: &SharplightRecognition,
        request: LoadRequest,
        failed: LoadError,
        limit: Duration,
    ) -> Result<(Loaded, LoadRequest), LoadError> {
        let engine = recognition.engine();
        let on_cpu = request.cpu_only;
        let failed = (failed.how, failed.reason);
        let loaded = self.try_again(engine, request, on_cpu, failed, |request, _| {
            Ok((engine.load(request, limit)?, request.clone()))
        });
        loaded.map_err(|ended| match ended {
            Ended::Failed { how, reason } => LoadError { how, reason },
            // No load is cancelled.
            Ended::Cancelled => LoadError::new(Failure::Broke, "it was cancelled"),
        })
    }

    /// Asks the helper, which holds the model, to run `pcm`, `limit` at
    /// most. A cancel that came too late to stop the run still drops its
    /// text, as it stops the runs after it.
    pub(super) fn ask_helper(
        &self,
        recognition: &SharplightRecognition,
        mark: CancelMark,
        pcm: &[f32],
        request: &RunRequest,
        limit: Duration,
    ) -> Result<Decoded, Ended> {
        let text = recognition.engine().run(pcm, request, limit);
        if self.engine.cancelled_since(mark) {
            return Err(Ended::Cancelled);
        }
        let text = text?;
        Ok(Decoded {
            transcript: Transcript {
                text: text.text,
                language: text.language,
            },
            cut_short: None,
            // What a server had to do with it says `run_piece`.
            server: None,
        })
    }

    /// Runs `pcm` another way after the helper, which held the model as
    /// `held`, failed it as `failed`. The model stays where the run worked.
    pub(super) fn run_another_way(
        &self,
        recognition: &SharplightRecognition,
        held: Held,
        failed: (Failure, String),
        mark: CancelMark,
        pcm: Vec<f32>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        let engine = recognition.engine();
        let on_cpu = !held.info.on_gpu;
        let request = request_of(&held.info, run);
        let load_limit = self.helper_load_limit(&held.spec.path);
        let tried = self.try_again(
            engine,
            held.request.clone(),
            on_cpu,
            failed,
            |load, followed| {
                let loaded = engine.load(load, load_limit)?;
                let info = placed(&held.info, &loaded);
                let limit = retry_limit(info.on_gpu, followed, pcm.len());
                // The model is there now, also when a cancel ends it here.
                *lock(&self.sharplight.held) = Some(Held {
                    info,
                    spec: held.spec.clone(),
                    request: load.clone(),
                });
                if self.engine.cancelled_since(mark) {
                    return Err(Ended::Cancelled);
                }
                self.ask_helper(recognition, mark, &pcm, &request, limit)
            },
        );
        match tried {
            Ok(decoded) => {
                info!("Sharplight ran it another way after a failure");
                Ok(decoded)
            }
            Err(Ended::Cancelled) => Err(EngineError::Cancelled),
            Err(Ended::Failed { reason, .. }) if self.worker_takes_over(&held.spec.path) => {
                self.give_to_worker(recognition, held, &reason, mark, pcm, run)
            }
            Err(Ended::Failed { reason, .. }) => {
                warn!("Sharplight failed on the CPU too ({reason}); nothing else runs the audio");
                *lock(&self.sharplight.held) = None;
                engine.unload();
                Err(EngineError::Failed(reason))
            }
        }
    }

    /// The last step: the worker takes the model the helper held as `held`
    /// and runs the same audio.
    pub(super) fn give_to_worker(
        &self,
        recognition: &SharplightRecognition,
        held: Held,
        reason: &str,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        warn!(
            "Sharplight didn't run {:.1} s of audio ({reason}); \
             the transcription worker takes the model and runs the same audio",
            pcm.len() as f64 / 16_000.0
        );
        *lock(&self.sharplight.held) = None;
        recognition.engine().unload();
        self.sharplight.fell_back.store(true, Ordering::SeqCst);
        self.load_in_worker(held.spec)?;
        self.run_in_worker(mark, pcm, run)
    }

    /// Whether the model fell back because the helper failed or rested, and
    /// the rest is over where the settings want the model: its next use
    /// loads it there again.
    pub(in crate::transcription) fn helper_is_due(&self) -> bool {
        self.sharplight.fell_back.load(Ordering::SeqCst)
            && self
                .host
                .recognition
                .as_ref()
                .is_some_and(|recognition| !recognition.engine().rests(self.helper_on_cpu()))
    }

    /// Whether the helper holds the model on a device it rests on since: a
    /// run or the model's own stream hung there, and a cancel came before
    /// another try, which moves the model otherwise. Its next use loads it
    /// where it runs, from the GPU on the CPU and from there in the worker,
    /// instead of waiting for the same hang. A model the worker doesn't run
    /// stays on the CPU: there is no other place.
    pub(in crate::transcription) fn helper_rests_where_it_holds(&self) -> bool {
        let held = lock(&self.sharplight.held)
            .as_ref()
            .map(|held| held.request.clone());
        let (Some(held), Some(recognition)) = (held, &self.host.recognition) else {
            return false;
        };
        recognition.engine().rests(held.cpu_only)
            && (!held.cpu_only || self.worker_takes_over(&held.model))
    }
}
