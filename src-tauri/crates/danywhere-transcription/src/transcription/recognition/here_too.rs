//! DanyWhere: a piece a server took and doesn't answer runs on this computer
//! too, beside the server's run, and the first text of the two counts.
//!
//! A server whose link answers and whose run doesn't can't be told from one
//! that still computes: a long recording, a model it loads first and a queue
//! all look like that, for as long as they take. Until 0.12 the dictation
//! waited for the run's whole limit (`helper_rescue::server_run_limit`, a
//! minute at least) before this computer took over: 65 s for a short one
//! (measured 2026-12-27). So after a wait nobody decides which of the two it
//! is. The server's run goes on with its whole limit, and this computer loads
//! the model and runs the same audio beside it:
//!
//! - The server answers first: its text counts, it keeps the model, this
//!   computer lets go of what it began, and nobody is told anything.
//! - This computer is first: its text counts, the server's run is ended, and
//!   the model stays here for the pause a busy server gets
//!   (`server::BACK_AFTER_REFUSAL`), so the next pieces don't each wait.
//! - One of them fails: the other is waited for.
//!
//! Exactly one answer is given back, and what lost is ended before that. The
//! audio goes nowhere it didn't go before. A model that doesn't run here has
//! the server alone, with the run's whole limit, as before.

use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use log::{info, warn};

use super::server::ServerHeld;
use super::{lock, LOAD_LIMIT};
use crate::cancels::CancelMark;
use crate::engine_types::{Decoded, EngineError, RunOptions};
use crate::transcription::ahead::answer_within;
use crate::transcription::TranscriptionManager;
use danywhere_core::helper_rescue::run_limit;
use danywhere_core::recognition::{RunAhead, RunError, RunRequest, RunText};
use danywhere_core::speech_server::ServerRecognition;

/// How long the run that lost is waited for once it was told to end.
const STOP_WITHIN: Duration = Duration::from_secs(2);

/// Whose answer a piece got.
pub(super) enum Asked {
    /// The server's, or its failure before this computer was asked too.
    There(Result<RunText, RunError>),
    /// This computer's. `there`: how the server's run failed; `None` where
    /// it was still unanswered.
    Here {
        decoded: Result<Decoded, EngineError>,
        there: Option<RunError>,
    },
}

/// What one of the two runs gave.
enum Answer {
    There(Result<RunText, RunError>),
    Here(Result<Decoded, EngineError>),
}

impl TranscriptionManager {
    /// Runs `pcm` in `server`, which holds the model as `held`, and here too
    /// once the server gave no answer within [`answer_within`]. In the
    /// manager's turn.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_server_then_here_too(
        &self,
        server: &Arc<ServerRecognition>,
        held: &ServerHeld,
        mark: CancelMark,
        ahead: Option<Box<dyn RunAhead>>,
        pcm: &[f32],
        request: &RunRequest,
        limit: Duration,
        run: &RunOptions,
    ) -> Asked {
        if !held.runs_here {
            return Asked::There(self.ask_server(server, ahead, pcm, request, limit));
        }
        let (tell, told) = mpsc::channel();
        let shared: Arc<[f32]> = pcm.into();
        {
            let (manager, server, tell) = (self.clone(), Arc::clone(server), tell.clone());
            let (pcm, request) = (Arc::clone(&shared), request.clone());
            let runs = self.runs_of_this_thread();
            thread::spawn(move || {
                // Its steps are the dictation's that waits for it.
                let _runs = runs.map(|runs| manager.runs_marked(runs));
                let answer = manager.ask_server(&server, ahead, &pcm, &request, limit);
                let _ = tell.send(Answer::There(answer));
            });
        }
        let wait = limit.min(answer_within(pcm.len()));
        if let Ok(Answer::There(answer)) = told.recv_timeout(wait) {
            return Asked::There(answer);
        }
        info!(
            "The server gave no answer to {:.1} s of audio within {} ms; it goes on, and this \
             computer runs them as well: the first text counts",
            pcm.len() as f64 / 16_000.0,
            wait.as_millis()
        );
        let fell_back = self.sharplight.fell_back.load(Ordering::SeqCst);
        {
            let (manager, held, run) = (self.clone(), held.clone(), run.clone());
            thread::spawn(move || {
                let decoded = manager
                    .load_in_helper(&held.model_id, &held.model, &held.spec)
                    .and_then(|_| manager.run_in_helper(mark, &shared, &run));
                let _ = tell.send(Answer::Here(decoded));
            });
        }
        let mut there = None;
        let mut here = None;
        loop {
            match told.recv() {
                Ok(Answer::There(answer @ (Ok(_) | Err(RunError::Cancelled)))) => {
                    if here.is_none() {
                        self.stop_here(&told);
                    }
                    // The model never was this computer's.
                    self.sharplight.fell_back.store(fell_back, Ordering::SeqCst);
                    return Asked::There(answer);
                }
                Ok(Answer::There(Err(error))) => {
                    if let Some(failed) = here {
                        return Asked::Here {
                            decoded: Err(failed),
                            there: Some(error),
                        };
                    }
                    // This computer's run told no step while the server's
                    // stood for both.
                    self.work_step(LOAD_LIMIT + run_limit(false, pcm.len()));
                    there = Some(error);
                }
                Ok(Answer::Here(Err(error)))
                    if there.is_none() && !matches!(error, EngineError::Cancelled) =>
                {
                    warn!(
                        "This computer didn't run what the server hasn't answered ({error}); the \
                         server is waited for"
                    );
                    here = Some(error);
                }
                Ok(Answer::Here(decoded)) => {
                    if there.is_none() {
                        stop(&told, || server.engine().cancel());
                    }
                    if self.cancels.since(mark) {
                        // Nobody gets a text, and the server keeps the
                        // model, as after every cancel: this computer
                        // doesn't hold it as well.
                        self.nothing_here();
                        self.sharplight.fell_back.store(fell_back, Ordering::SeqCst);
                        return Asked::There(Err(there.unwrap_or(RunError::Cancelled)));
                    }
                    return Asked::Here { decoded, there };
                }
                // Neither run is there any more.
                Err(_) => {
                    return Asked::There(Err(there.unwrap_or_else(|| {
                        RunError::Failed("no run of the piece gave an answer".to_string())
                    })))
                }
            }
        }
    }

    /// Ends what this computer began of a piece the server answered first,
    /// its load included, and lets the helper go of the model: the server
    /// holds it.
    fn stop_here(&self, told: &mpsc::Receiver<Answer>) {
        let Some(recognition) = &self.host.recognition else {
            return;
        };
        let engine = recognition.engine();
        self.sharplight.here_too_over.store(true, Ordering::SeqCst);
        stop(told, || {
            engine.cancel();
            engine.unload();
        });
        self.sharplight.here_too_over.store(false, Ordering::SeqCst);
        // It may have loaded or run to its end a moment before.
        self.nothing_here();
    }

    /// Lets this computer go of the model it took for a piece the server
    /// keeps the model of.
    fn nothing_here(&self) {
        *lock(&self.sharplight.held) = None;
        if let Some(recognition) = &self.host.recognition {
            recognition.engine().unload();
        }
    }
}

/// Has `end` end the run that lost and waits for its end, so that nothing of
/// it counts or runs on afterwards; told again until it ended, since the run
/// may have begun to listen only after the first.
fn stop(told: &mpsc::Receiver<Answer>, end: impl Fn()) {
    let until = Instant::now() + STOP_WITHIN;
    loop {
        end();
        match told.recv_timeout(Duration::from_millis(10)) {
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < until => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                warn!("The run of the piece that lost didn't end within {STOP_WITHIN:?}");
                return;
            }
            _ => return,
        }
    }
}
