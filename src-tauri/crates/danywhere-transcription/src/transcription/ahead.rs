//! DanyWhere: the piece being spoken, on its way to the server before the
//! recording ends.
//!
//! A recording's pieces go out as soon as their cut is certain
//! (`chunked.rs`), but the last one is cut by the recording's end, up to
//! 30 s of audio. What a dictation then waited for was its upload: measured
//! 2026-12-15 (sidecar, qa/2026-12-15_0309), the server ran 28 s of audio in
//! 0.06 s, and the app waited 0.9 s. So the piece being spoken is handed to
//! the server's engine as it is spoken ([`RunEngine::begin_run`]), and at
//! the end only its last moment is missing.
//!
//! - Only while the recording's live preview runs in the same server, which
//!   then gets every sample at that moment anyway: nothing leaves this
//!   computer that wouldn't without it, a dictation cancelled before its end
//!   included.
//! - The pieces stay what they are: a cut that becomes certain drops what is
//!   on its way, the piece before the cut goes out whole, and the audio after
//!   it begins anew.
//! - Nothing depends on it: where it gives no text for whatever reason, the
//!   same piece goes out whole, as it did before; where it is only slow, its
//!   answer still counts once it comes first, but not past a failure of the
//!   piece sent whole, which counts at once. Where the wait for it alone
//!   ends, the link asks whether the server is still there
//!   ([`RunAhead::when_unanswered`]): a line that died ends both runs once
//!   it finds the server away, and costs no more than before; so does a
//!   server it finds busy then, which for this dictation counts as away.
//!
//! [`RunEngine::begin_run`]: danywhere_core::recognition::RunEngine::begin_run
//! [`RunAhead::when_unanswered`]: danywhere_core::recognition::RunAhead::when_unanswered

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use log::{debug, info, warn};

use super::TranscriptionManager;
use danywhere_core::recognition::{Engine, RunAhead, RunEngine, RunError, RunRequest, RunText};
use danywhere_core::speech_server::ServerRecognition;

/// How long the text of a piece that was sent while it was spoken is waited
/// for alone, and how much longer per second of its audio. A line that is
/// slow still has some of the audio to send then; for one that has died the
/// piece goes out in a request of its own long before a run's own limit (a
/// minute), and the first answer of the two counts.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
const ANSWER_WITHIN_PER_SECOND: Duration = Duration::from_millis(300);

/// How long the text of what was sent of `samples` while they were spoken
/// is waited for before the piece goes out whole.
pub(super) fn answer_within(samples: usize) -> Duration {
    ANSWER_WITHIN + ANSWER_WITHIN_PER_SECOND.mul_f64(samples as f64 / 16_000.0)
}

/// What is on its way of the piece being spoken.
pub(super) struct PieceAhead {
    /// Whether pieces are sent while they are spoken at all.
    wanted: bool,
    /// The run under way, and how many samples of the piece it has.
    open: Option<(Box<dyn RunAhead>, usize)>,
    /// This piece goes out whole once it is cut: the engine takes none
    /// while it is spoken, or the piece got too long to stay one.
    whole: bool,
}

impl PieceAhead {
    /// For a recording whose live preview a server shows (`heard`), which
    /// gets its samples as they come.
    pub(super) fn when(heard: bool) -> Self {
        Self {
            wanted: heard,
            open: None,
            whole: false,
        }
    }

    /// Hands over what is new of `pending`, the audio after the last cut,
    /// beginning a run for it when none is under way. A piece is never
    /// longer than `longest`: more is cut at the latest when the recording
    /// ends, so it can't go out as one.
    pub(super) fn follow(&mut self, tm: &TranscriptionManager, pending: &[f32], longest: usize) {
        if !self.wanted || self.whole || pending.is_empty() {
            return;
        }
        if pending.len() > longest {
            debug!("The piece being spoken got too long to stay one; its pieces go out whole");
            self.open = None;
            self.whole = true;
            return;
        }
        if let Some((run, sent)) = &mut self.open {
            run.feed(&pending[*sent..]);
            *sent = pending.len();
            return;
        }
        let Some(mut run) = tm.begin_run_ahead(longest) else {
            self.whole = true;
            return;
        };
        run.feed(pending);
        self.open = Some((run, pending.len()));
    }

    /// A cut became certain: what is on its way holds audio from after it
    /// and is dropped, and the next piece begins.
    pub(super) fn cut(&mut self) {
        self.open = None;
        self.whole = false;
    }

    /// The run that has exactly `pieces`, the recording's rest: only where
    /// that is one piece.
    pub(super) fn take_for(&mut self, pieces: &[Vec<f32>]) -> Option<Box<dyn RunAhead>> {
        let (run, sent) = self.open.take()?;
        match pieces {
            [piece] if piece.len() == sent => Some(run),
            _ => None,
        }
    }
}

impl TranscriptionManager {
    /// Begins a run for the piece being spoken, `longest` samples at most,
    /// with the server that holds the model; `None` where this computer
    /// holds it, or the server's engine takes audio only whole.
    fn begin_run_ahead(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        if self.holding_engine() != Some(Engine::Server) {
            return None;
        }
        self.host.server.as_ref()?.engine().begin_run(longest)
    }

    /// One run of `pcm` in `server`: the text of what was sent of it while it
    /// was spoken, or else of `pcm` sent whole. Where the first gave no
    /// answer within [`answer_within`], the piece goes out whole beside it,
    /// for a line that died, and whichever text comes first counts: an
    /// answer that is only slow is taken as soon as it comes. The link asks
    /// then whether the server is there, and both runs end where it isn't
    /// or is busy.
    /// A failure of the piece sent whole counts at once and ends the other,
    /// as before.
    pub(super) fn ask_server(
        &self,
        server: &ServerRecognition,
        ahead: Option<Box<dyn RunAhead>>,
        pcm: &[f32],
        request: &RunRequest,
        limit: Duration,
    ) -> Result<RunText, RunError> {
        self.work_step(limit);
        let Some(ahead) = ahead else {
            return server.engine().run(pcm, request, limit);
        };
        let seconds = pcm.len() as f64 / 16_000.0;
        let (answers, answered) = mpsc::channel();
        let unanswered = ahead.when_unanswered();
        let (sent_ahead, asked) = (answers.clone(), request.clone());
        // The run's whole limit: its answer counts whenever it comes.
        thread::spawn(move || {
            let _ = sent_ahead.send((Way::Ahead, ahead.finish(&asked, limit)));
        });
        let wait = limit.min(answer_within(pcm.len()));
        match answered.recv_timeout(wait) {
            Ok((_, Ok(text))) => {
                info!("The server had the last {seconds:.1} s of audio while they were spoken");
                return Ok(text);
            }
            Ok((_, Err(RunError::Cancelled))) => return Err(RunError::Cancelled),
            Ok((
                _,
                Err(
                    RunError::Failed(reason)
                    | RunError::TimedOut(reason)
                    | RunError::Unreachable { reason, .. },
                ),
            )) => {
                info!(
                    "What was sent of the last {seconds:.1} s of audio while they were spoken \
                     gave no text ({reason}); they go out whole"
                );
                // A run of its own, with its whole limit from now on.
                self.work_step(limit);
                return server.engine().run(pcm, request, limit);
            }
            Err(_) => {
                info!(
                    "What was sent of the last {seconds:.1} s of audio while they were spoken \
                     gave no answer within {} ms; they go out whole as well, and the first \
                     text counts",
                    wait.as_millis()
                );
                // A line that died, or a busy server: the link finds out,
                // and ends both runs.
                unanswered();
            }
        }
        // The piece sent whole is a run of its own, with its whole limit
        // from now on.
        self.work_step(limit);
        let (engine, whole, asked) = (server.shared_engine(), pcm.to_vec(), request.clone());
        thread::spawn(move || {
            let _ = answers.send((Way::Whole, engine.run(&whole, &asked, limit)));
        });
        // Each run ends within `limit`. The first text, an empty one too,
        // or a cancel ends the other. So does a failure of the piece sent
        // whole, which counts at once, as it did when it was the only run
        // waited for; only where what was sent while it was spoken fails is
        // the piece sent whole waited for.
        let mut failure = None;
        for others in [1, 0] {
            let Ok((way, answer)) = answered.recv() else {
                break;
            };
            match answer {
                Ok(_) | Err(RunError::Cancelled) => {
                    if others > 0 {
                        stop_the_other(server.engine(), &answered);
                    }
                    if answer.is_ok() {
                        info!("The text of the last {seconds:.1} s of audio came {way:?}");
                    }
                    return answer;
                }
                Err(error) if way == Way::Whole => {
                    if others > 0 {
                        stop_the_other(server.engine(), &answered);
                    }
                    return Err(error);
                }
                Err(error) => failure = Some(error),
            }
        }
        Err(failure.unwrap_or_else(|| {
            RunError::Failed("neither run of the piece gave an answer".to_string())
        }))
    }
}

/// How long the run that lost is waited for once it was told to end.
const STOP_WITHIN: Duration = Duration::from_secs(2);

/// Ends the run of a piece that didn't answer first and waits for its end,
/// so that nothing of it counts afterwards: the engine's cancel ends every
/// run of it under way (the turn keeps any other away meanwhile), and is
/// told again until the run ended, since it may have begun to listen only
/// after the first.
fn stop_the_other(engine: &dyn RunEngine, answered: &mpsc::Receiver<(Way, Answer)>) {
    let until = Instant::now() + STOP_WITHIN;
    loop {
        engine.cancel();
        match answered.recv_timeout(Duration::from_millis(10)) {
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < until => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                warn!("The other run of the piece didn't end within {STOP_WITHIN:?}");
                return;
            }
            _ => return,
        }
    }
}

/// What a run of a piece gave.
type Answer = Result<RunText, RunError>;

/// Which run of a piece an answer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// What was sent of it while it was spoken.
    Ahead,
    /// The piece sent whole.
    Whole,
}
