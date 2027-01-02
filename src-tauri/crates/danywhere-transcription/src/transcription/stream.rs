//! A recording's live side: the frames' way from the recorder to the stream
//! worker and to the preview, the stream worker itself with whichever live
//! decode the loaded model calls for (`live`), and what it leaves when the
//! recording ends.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use log::{info, warn};

use super::batch::RunOutcome;
use super::held_back::{Held, ServerGate};
use super::TranscriptionManager;
use crate::engine_types::EngineError;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::events::{CoreEvent, EventSink, StreamPhase, StreamWorkKind};
use danywhere_core::history_versions::StepServer;
use danywhere_core::live_preview::PreviewStream;
use danywhere_core::recognition::Engine;
use danywhere_core::settings::AppSettings;

/// DanyWhere: a frame, and whether the recording might end on this computer in
/// the profile in front as it was spoken (`may_end_here`).
type SpokenFrame = (Vec<f32>, bool);

/// Commands sent to the streaming worker thread. Audio frames and the finalize
/// request travel the same channel so FIFO ordering guarantees every fed frame
/// is processed before finalize runs.
enum StreamCmd {
    Feed(SpokenFrame),
    /// Flush the live decode and reply with what it decoded, or `None` if
    /// there is no usable live result (caller should fall back to batch
    /// transcription). `Err(Cancelled)` if the finalize itself was cancelled.
    /// `samples` is the whole recording's length, for a chunked decode that
    /// checks it saw it all.
    Finalize {
        /// DanyWhere: with what a server got of the pieces sent while the
        /// recording was spoken, on this worker's thread.
        reply: mpsc::Sender<(StreamFinalizeReply, Option<StepServer>)>,
        samples: usize,
    },
    Cancel,
    /// DanyWhere: end the live decode without its result, as `Cancel`
    /// does, and reply with what a server got of the pieces sent while the
    /// recording was spoken (a recording cut for its text pieces,
    /// `TranscriptionManager::end_live_unused`).
    Abandon {
        reply: mpsc::Sender<Option<StepServer>>,
    },
}

pub(super) type StreamFinalizeReply = Result<Option<RunOutcome>, EngineError>;

/// Routes real-time audio frames to the active streaming worker. Shared between
/// the [`TranscriptionManager`] (opens/closes the route) and the audio recorder's
/// per-frame callback (feeds frames through the core's port [`LiveFrames`]).
/// The recorder holds it as an `Arc<dyn LiveFrames>`, so a frame with no
/// stream pending costs a single relaxed atomic load — no state lookup, no
/// mutex lock — and the recorder needs nothing of the transcription.
pub struct StreamRouter {
    /// The active streaming worker's route, present from `start_stream`
    /// until `finalize_live`/`cancel_stream`.
    route: Mutex<Option<Route>>,
    /// True while a stream is pending or active (channel is open). The audio
    /// callback checks this first to avoid the mutex lock when no stream runs.
    open: Arc<AtomicBool>,
    /// DanyWhere: the running recording's preview beside its model
    /// (`live_preview`). Fed here, on the recorder's thread, and not by the
    /// stream worker: the worker waits for the dictation's model to load and
    /// decodes long recordings chunk by chunk, and the preview's words
    /// should wait for neither.
    preview: Mutex<Option<Box<dyn PreviewStream>>>,
    /// True while a preview is set; checked before its lock.
    previewing: AtomicBool,
    /// DanyWhere: the frames a recording holds back for its preview in a
    /// server until it is a dictation ([`held_back`](super::held_back)),
    /// in memory only; `None` while nothing is held back. Its lock is
    /// taken before the preview's.
    held: Mutex<Option<Vec<SpokenFrame>>>,
    /// True while frames are held back; checked before its lock.
    holding: AtomicBool,
    /// DanyWhere: whether the next stream holds back what would go to a
    /// server (`TranscriptionManager::hold_back_server_audio`).
    hold_back_next: AtomicBool,
    /// DanyWhere: the running stream's gate.
    gate: Mutex<Option<Arc<ServerGate>>>,
    /// DanyWhere: whether a recording may end on this computer in the profile
    /// in front (`TranscriptionManager::profile_in_front`).
    pub(super) may_end_here: AtomicBool,
}

/// One streaming worker's command channel.
struct Route {
    tx: mpsc::Sender<StreamCmd>,
    /// Set by `cancel_stream`, so the worker drops audio still queued ahead
    /// of the `Cancel` instead of decoding it.
    cancelled: Arc<AtomicBool>,
}

impl StreamRouter {
    pub(super) fn new() -> Self {
        Self {
            route: Mutex::new(None),
            open: Arc::new(AtomicBool::new(false)),
            preview: Mutex::new(None),
            previewing: AtomicBool::new(false),
            held: Mutex::new(None),
            holding: AtomicBool::new(false),
            hold_back_next: AtomicBool::new(false),
            gate: Mutex::new(None),
            may_end_here: AtomicBool::new(false),
        }
    }

    /// DanyWhere: the next frames wait in memory, for a preview that
    /// begins once the recording is a dictation.
    fn hold(&self) {
        *self.held.lock().unwrap() = Some(Vec::new());
        self.holding.store(true, Ordering::Release);
    }

    /// DanyWhere: [`hold`](Self::hold), after the frames held back already.
    fn hold_on(&self) {
        self.held.lock().unwrap().get_or_insert_with(Vec::new);
        self.holding.store(true, Ordering::Release);
    }

    /// DanyWhere: frees what is held back; nothing more is.
    fn free_held(&self) {
        let mut held = self.held.lock().unwrap();
        self.holding.store(false, Ordering::Release);
        *held = None;
    }

    /// DanyWhere: whether frames are held back in memory now.
    #[cfg(test)]
    pub(super) fn holds_back(&self) -> bool {
        self.held.lock().unwrap().is_some()
    }

    /// DanyWhere: whether a preview gets the next frames: a moment after
    /// its stream began, and a frame before that isn't its.
    #[cfg(test)]
    pub(super) fn previews(&self) -> bool {
        self.previewing.load(Ordering::Acquire)
    }

    /// DanyWhere: the running stream's gate, if it has one.
    fn gate(&self) -> Option<Arc<ServerGate>> {
        self.gate.lock().unwrap().clone()
    }

    /// DanyWhere: makes `preview` the one the next frames go to, as long as
    /// the stream it belongs to is still open; whether it was. A stream
    /// finalized or cancelled meanwhile drops it. Under the route's lock,
    /// which `take` holds too: the preview is either set before the route
    /// is taken (then [`take_preview`](Self::take_preview) ends it) or not
    /// at all, never left behind.
    fn set_preview(&self, preview: Box<dyn PreviewStream>) -> bool {
        let route = self.route.lock().unwrap();
        if route.is_none() {
            return false;
        }
        // DanyWhere: what was held back goes first, from the press on, and
        // the frames that come meanwhile wait for the lock and follow it.
        let mut held = self.held.lock().unwrap();
        let mut slot = self.preview.lock().unwrap();
        let mut preview = preview;
        if let Some(frames) = held.take() {
            if !frames.is_empty() {
                info!(
                    "Live preview: it gets the {} frames that waited until the press was a \
                     dictation or the model's load was done",
                    frames.len()
                );
            }
            for (frame, here) in &frames {
                self.show(preview.as_mut(), frame, *here);
            }
        }
        self.holding.store(false, Ordering::Release);
        *slot = Some(preview);
        self.previewing.store(true, Ordering::Release);
        true
    }

    /// DanyWhere: hands `frame` to `preview`, but for one in a server where the
    /// recording might end `here` as it was spoken, or may now.
    fn show(&self, preview: &mut dyn PreviewStream, frame: &[f32], here: bool) {
        let here = here || self.may_end_here.load(Ordering::Acquire);
        if !(here && preview.through_server()) {
            preview.feed(frame);
        }
    }

    /// DanyWhere: takes the preview out, after the route was taken; dropping
    /// it ends it.
    fn take_preview(&self) -> Option<Box<dyn PreviewStream>> {
        // DanyWhere: what a recording held back goes with it.
        self.free_held();
        self.previewing.store(false, Ordering::Release);
        self.preview.lock().unwrap().take()
    }

    /// Open a fresh command channel for a new streaming session, returning the
    /// receiver the worker should drain and its cancel flag. Caller must
    /// ensure no prior channel is still open.
    fn open(&self) -> (mpsc::Receiver<StreamCmd>, Arc<AtomicBool>) {
        let (tx, rx) = mpsc::channel::<StreamCmd>();
        let cancelled = Arc::new(AtomicBool::new(false));
        *self.route.lock().unwrap() = Some(Route {
            tx,
            cancelled: Arc::clone(&cancelled),
        });
        self.open.store(true, Ordering::Relaxed);
        (rx, cancelled)
    }

    /// Take the route out (closing the channel to new feeds), so the caller
    /// can send the final `Finalize`/`Cancel` command.
    fn take(&self) -> Option<Route> {
        self.open.store(false, Ordering::Relaxed);
        self.route.lock().unwrap().take()
    }

    /// Drop the channel and mark closed without sending a final command (used
    /// when the worker exits without a finalize/cancel handshake).
    fn clear(&self) {
        self.open.store(false, Ordering::Relaxed);
        *self.route.lock().unwrap() = None;
    }

    /// Whether a stream is pending or active.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }
}

impl LiveFrames for StreamRouter {
    /// Forward a 16 kHz frame to the active streaming worker. Cheap no-op (a
    /// single relaxed atomic load) when no stream is pending.
    fn feed(&self, frame: &[f32]) {
        let here = self.may_end_here.load(Ordering::Acquire);
        // DanyWhere: held back for a preview in a server that begins once
        // the recording is a dictation; under the lock its flush takes, so
        // no frame falls between the held ones and the preview.
        let mut kept = false;
        if self.holding.load(Ordering::Acquire) {
            if let Some(frames) = self.held.lock().unwrap().as_mut() {
                frames.push((frame.to_vec(), here));
                kept = true;
            }
        }
        // DanyWhere: the preview first and by itself; it only queues the
        // frame for its helper.
        if !kept && self.previewing.load(Ordering::Relaxed) {
            if let Some(preview) = self.preview.lock().unwrap().as_mut() {
                self.show(preview.as_mut(), frame, here);
            }
        }
        if !self.open.load(Ordering::Relaxed) {
            return;
        }
        if let Some(route) = self.route.lock().unwrap().as_ref() {
            let _ = route.tx.send(StreamCmd::Feed((frame.to_vec(), here)));
        }
    }
}

/// RAII guard that clears the streaming worker flags on any worker exit -
/// normal return, early return, or a panic that unwinds the detached worker
/// thread. Tokens prevent an older worker from clearing a newer worker's
/// state if a start/finalize race ever slips through.
struct StreamWorkerGuard {
    worker_id: u64,
    active_stream_worker: Arc<AtomicU64>,
    stream_active: Arc<AtomicBool>,
}

impl Drop for StreamWorkerGuard {
    fn drop(&mut self) {
        if self.active_stream_worker.load(Ordering::Acquire) == self.worker_id {
            self.stream_active.store(false, Ordering::Release);
        }
        let _ = self.active_stream_worker.compare_exchange(
            self.worker_id,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

impl TranscriptionManager {
    /// Whether a live streaming run is currently in flight.
    pub fn is_streaming(&self) -> bool {
        self.stream_active.load(Ordering::Acquire)
    }

    /// Shared handle to the stream router, used by the audio recorder to feed
    /// real-time frames without going through Tauri state on every frame.
    pub fn stream_router(&self) -> Arc<StreamRouter> {
        Arc::clone(&self.router)
    }

    /// Begin a recording's live decode on the held engine's session. Audio
    /// frames pushed via [`StreamRouter::feed`] (captured directly by the
    /// audio recorder) are streamed, with preview text emitted to the overlay
    /// as `stream-text-event` ([`CoreEvent::StreamText`]), or cut into long-form chunks decoded as the
    /// recording goes; [`danywhere_core::decode_policy::live_decode`] picks which.
    ///
    /// Non-blocking: spawns a worker that waits for any in-progress model load,
    /// then begins the live decode the loaded model calls for. With none, the
    /// worker idles until finalize/cancel and reports `None` so the caller
    /// falls back to batch transcription. Frames sent before the decode begins
    /// queue on the channel and are not lost. DanyWhere: `settings` are the
    /// dictation's (its profile's values over the stored ones); the live
    /// decode runs with them.
    pub fn start_stream(&self, settings: AppSettings) {
        if self.router.is_open() || self.active_stream_worker.load(Ordering::Acquire) != 0 {
            warn!("start_stream called while a stream worker is already active");
            return;
        }
        let worker_id = self.next_stream_worker_id.fetch_add(1, Ordering::Relaxed);
        if self
            .active_stream_worker
            .compare_exchange(0, worker_id, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            warn!("start_stream lost a race with another stream worker");
            return;
        }
        // DanyWhere: a hold shortcut alone's recording holds back what
        // would go to a server until it is a dictation (`held_back`).
        let gate = Arc::new(ServerGate::new(
            self.router.hold_back_next.swap(false, Ordering::AcqRel),
        ));
        if gate.now() == Held::Back {
            self.router.hold();
        }
        *self.router.gate.lock().unwrap() = Some(Arc::clone(&gate));
        let (rx, cancelled) = self.router.open();
        self.stream_active.store(false, Ordering::Release);

        // DanyWhere: the stream is the dictation's that starts it; what its
        // preview and its runs send counts for that dictation's sign alone.
        let dictation = self.dictation_under_way();
        let manager = self.clone();
        thread::spawn(move || {
            manager.run_stream_worker(rx, cancelled, worker_id, settings, dictation, gate)
        });
    }

    fn run_stream_worker(
        &self,
        rx: mpsc::Receiver<StreamCmd>,
        cancelled: Arc<AtomicBool>,
        worker_id: u64,
        settings: AppSettings,
        dictation: Option<u64>,
        gate: Arc<ServerGate>,
    ) {
        let _worker = StreamWorkerGuard {
            worker_id,
            active_stream_worker: Arc::clone(&self.active_stream_worker),
            stream_active: Arc::clone(&self.stream_active),
        };
        let _runs = self.runs_for(dictation);

        // DanyWhere: a recording that may still be discarded hands a
        // server nothing, not even the request for its stream, until it is
        // a dictation; its frames wait in memory (`held_back`). A preview
        // on this computer begins at once, as before.
        let mut to_server = self.preview_goes_to_server(&settings);
        if to_server {
            if gate.now() == Held::Back {
                info!("Live preview: the server gets this recording once the press is a dictation");
                if !self.wait_for_dictation(&gate) {
                    self.router.free_held();
                    return;
                }
            }
            // DanyWhere: a server shows the words only of a recording it
            // transcribes, and a load still under way decides whether it
            // does: this computer may be loading the model because the
            // server wasn't there when the dictation started. The frames
            // wait in memory meanwhile; with a session open the server
            // takes a model at once.
            if self.load_under_way() {
                self.router.hold_on();
                self.wait_for_load_quietly();
            }
            to_server = self.preview_goes_to_server(&settings);
        } else {
            self.router.free_held();
        }

        // DanyWhere: the preview's model begins before the dictation's
        // model's load is waited for, and hears the recording straight from
        // the router, so its words wait for neither that load nor a chunk
        // this worker decodes (`preview`).
        // A recording that ended meanwhile begins no preview any more.
        let preview = if self.router.is_open() {
            self.begin_preview(&settings, to_server)
        } else {
            None
        };
        // None came: the frames held back for it go, and none is kept any
        // more.
        if preview.is_none() {
            self.router.free_held();
        }
        let in_server = preview
            .as_ref()
            .is_some_and(|preview| preview.through_server());
        let previewing = preview.is_some_and(|preview| self.router.set_preview(preview));
        // DanyWhere: the recording goes to the server for its words, as
        // History counts it (`previewed_by_server`); said once the preview
        // hears the recording, so that the tray's look keeps no frame from it.
        if in_server {
            self.audio_went_out(dictation, true, None);
        }

        // Wait for any in-progress model load to finish (start_stream races the
        // background load kicked off when recording starts). DanyWhere:
        // told by the dictation's run where it still waits, not from here.
        self.wait_for_load_quietly();

        let model_id = self.get_current_model().unwrap_or_default();

        // DanyWhere: the pieces this thread sends while the recording is
        // spoken (`transcription::ahead`) are kept, so that a recording
        // whose later runs got nothing to a server still says that its
        // first pieces did (`danywhere_core::sent_recording`).
        self.collect_audio_at_server();
        let _collecting = Collecting(self);
        let mut session = self.begin_live_decode(&model_id, settings, previewing && in_server);
        if session.is_none() && !previewing {
            // Nothing to decode live and nothing to show: the recording is
            // transcribed in batch.
            self.router.clear();
            drain_until_finalize(rx);
            return;
        }
        self.touch_activity();

        while let Ok(cmd) = rx.recv() {
            // DanyWhere: no piece goes to a server any more, nor the last one at
            // the end: all of the recording is transcribed then, where it says.
            // A frame says what was in front as it was spoken: this thread may
            // come to it later.
            let here = matches!(cmd, StreamCmd::Feed((_, true))) || self.may_end_here();
            if here && self.holding_engine() == Some(Engine::Server) {
                session = None;
            }
            match cmd {
                StreamCmd::Feed((pcm, _)) => {
                    // Audio queued ahead of a cancel is dropped, not decoded.
                    if cancelled.load(Ordering::Acquire) {
                        continue;
                    }
                    self.touch_activity();
                    if let Some(session) = session.as_mut() {
                        session.feed(pcm);
                    }
                }
                StreamCmd::Finalize { reply, samples } => {
                    // DanyWhere: without a live decode there is no live
                    // result: the dictation's model transcribes the
                    // recording in batch. (The preview ended before this
                    // was sent: `finalize_live`.)
                    let live = match session {
                        Some(session) => session.finish(samples),
                        None => Ok(None),
                    };
                    let _ = reply.send((live, self.audio_at_server()));
                    return;
                }
                // Dropping the session resets the worker's stream.
                StreamCmd::Cancel => return,
                StreamCmd::Abandon { reply } => {
                    drop(session);
                    let _ = reply.send(self.audio_at_server());
                    return;
                }
            }
        }
        // The channel closed without finalize/cancel; dropping the session
        // resets the worker's stream. `_worker` drops after, clearing this
        // worker's flags.
    }

    /// Flush the live decode (a stream, or chunks decoded while recording)
    /// and return what it produced. `recorded_samples` is the length of the
    /// whole recording: a chunked decode that saw less reports no result.
    ///
    /// `Ok(None)` means no usable live result exists and the caller should
    /// fall back to batch transcription. `Err` means the transcription was
    /// cancelled. There is no timeout here: waiting behind a model load is a
    /// queue position, not a failure (#1841), and the engine bounds the
    /// finalize itself by the audio it still has to decode.
    pub(super) fn finalize_live(&self, recorded_samples: usize) -> Result<LiveEnd> {
        // DanyWhere: asked before anything ends, while its worker still
        // runs: whether the overlay showed this recording's words.
        let showed_words = self.is_streaming();
        // DanyWhere: the recording ended as a dictation: what it held back
        // goes on with it, to the live decode's end (`held_back`). The route
        // is taken first, so a worker that waited for the gate finds the
        // recording over and begins no preview for it.
        let gate = self.router.gate();
        let route = self.router.take();
        if let Some(gate) = gate {
            gate.open();
        }
        // DanyWhere: the preview ends first, so it shows nothing more once
        // the recording's text is on its way. Ended here, it says whether a
        // DanyWhere server got the recording for it.
        let previewed_by_server = self
            .router
            .take_preview()
            .is_some_and(|preview| preview.through_server());
        let ended = |outcome, sent_while_recording| LiveEnd {
            outcome,
            previewed_by_server,
            showed_words,
            sent_while_recording,
        };
        let Some(route) = route else {
            return Ok(ended(None, None));
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let finalize = StreamCmd::Finalize {
            reply: reply_tx,
            samples: recorded_samples,
        };
        if route.tx.send(finalize).is_err() {
            return Ok(ended(None, None));
        }
        match reply_rx.recv() {
            Ok((Ok(outcome), sent)) => Ok(ended(outcome, sent)),
            // DanyWhere: a cancel; what a server got of it no longer counts.
            Ok((Err(e), _)) => Err(e.into()),
            Err(_) => Ok(ended(None, None)),
        }
    }

    /// DanyWhere: ends the recording's live decode without its result, for
    /// a recording whose parts are each run by themselves (its text pieces
    /// cut it, `TranscriptionManager::transcribe_parts`): as
    /// [`cancel_stream`](Self::cancel_stream), but what a server got for its
    /// preview and of the pieces sent while it was spoken still counts, for
    /// History's line "Sent". Waits for the chunk decoding now, as a
    /// finalize does.
    pub(super) fn end_live_unused(&self) -> LiveEnd {
        let showed_words = self.is_streaming();
        // DanyWhere: its parts are run by themselves; nothing held back is
        // needed for the preview any more.
        if let Some(gate) = self.router.gate() {
            gate.drop_held();
        }
        let route = self.router.take();
        let previewed_by_server = self
            .router
            .take_preview()
            .is_some_and(|preview| preview.through_server());
        let mut sent_while_recording = None;
        if let Some(route) = route {
            route.cancelled.store(true, Ordering::Release);
            let (reply, answer) = mpsc::channel();
            if route.tx.send(StreamCmd::Abandon { reply }).is_ok() {
                sent_while_recording = answer.recv().ok().flatten();
            }
        }
        self.stream_active.store(false, Ordering::Release);
        LiveEnd {
            outcome: None,
            previewed_by_server,
            showed_words,
            sent_while_recording,
        }
    }

    /// DanyWhere: whether the next [`start_stream`](Self::start_stream)
    /// holds back what would go to a server until
    /// [`let_server_audio_go`](Self::let_server_audio_go).
    /// Told before every start of a dictation by the coordinator, so that
    /// a start without a stream leaves nothing for the next one.
    pub fn hold_back_server_audio(&self, held_back: bool) {
        self.router
            .hold_back_next
            .store(held_back, Ordering::Release);
    }

    /// DanyWhere: the held-back recording is a dictation now: its preview
    /// in a server begins and gets what was held back, from the press on.
    pub fn let_server_audio_go(&self) {
        self.router.hold_back_next.store(false, Ordering::Release);
        if let Some(gate) = self.router.gate() {
            gate.open();
        }
    }

    /// DanyWhere: `settings` are those of the profile in front, which a
    /// recording that ended now would end with. While that may be on this
    /// computer, a server gets no more of it, whichever profile it began in.
    pub fn profile_in_front(&self, settings: &AppSettings) {
        let here = danywhere_core::step_models::stays_while_spoken(settings);
        self.router.may_end_here.store(here, Ordering::Release);
    }

    /// DanyWhere: whether the recording that runs may end on this computer by
    /// the profile in front ([`profile_in_front`](Self::profile_in_front)).
    pub fn may_end_here(&self) -> bool {
        self.router.may_end_here.load(Ordering::Acquire)
    }

    /// DanyWhere: waits on the stream worker until the held-back recording
    /// is a dictation (true) or is dropped (false). Looks every second
    /// whether the recording still runs: one that ended without either
    /// word (no stream any more) holds nothing back for anyone.
    fn wait_for_dictation(&self, gate: &ServerGate) -> bool {
        loop {
            match gate.wait(Duration::from_secs(1)) {
                Held::Free => return true,
                Held::Dropped => return false,
                Held::Back if !self.router.is_open() => {
                    warn!(
                        "Live preview: the recording ended while it held its audio back \
                         without being a dictation or dropped; nothing of it goes out"
                    );
                    return false;
                }
                Held::Back => {}
            }
        }
    }

    /// Abandon any live decode without producing text (e.g. on cancel). A
    /// chunk already decoding finishes; audio queued behind it is dropped.
    pub fn cancel_stream(&self) {
        // DanyWhere: what the recording held back is dropped unsent.
        if let Some(gate) = self.router.gate() {
            gate.drop_held();
        }
        let route = self.router.take();
        // DanyWhere: the recording's preview ends with it.
        drop(self.router.take_preview());
        if let Some(route) = route {
            route.cancelled.store(true, Ordering::Release);
            let _ = route.tx.send(StreamCmd::Cancel);
        }
        self.stream_active.store(false, Ordering::Release);
    }

    /// Emit a working-phase event to the streaming overlay (spinner + label).
    pub fn emit_stream_working(&self, kind: StreamWorkKind) {
        self.events.send(CoreEvent::StreamPhase {
            phase: StreamPhase::Working,
            kind: Some(kind),
        });
    }
}

/// DanyWhere: what a recording's live side left when the recording ended.
pub(super) struct LiveEnd {
    /// What the live decode produced; `None`: there is no usable live
    /// result, and the recording is transcribed in batch.
    pub(super) outcome: Option<RunOutcome>,
    /// The recording's preview ran in a DanyWhere server, which got the
    /// recording for it.
    pub(super) previewed_by_server: bool,
    /// The live overlay showed the recording's words while it ran: its own
    /// stream or a preview did.
    pub(super) showed_words: bool,
    /// DanyWhere: what a server had to do with the pieces sent while the
    /// recording was spoken, where one got any.
    pub(super) sent_while_recording: Option<StepServer>,
}

impl LiveEnd {
    /// Of audio that was no recording with a live side: a file, an entry
    /// transcribed again.
    pub(super) fn none() -> Self {
        Self {
            outcome: None,
            previewed_by_server: false,
            showed_words: false,
            sent_while_recording: None,
        }
    }
}

/// DanyWhere: ends what the stream worker's thread kept of the pieces it
/// sent to a server, however the worker ends.
struct Collecting<'a>(&'a TranscriptionManager);

impl Drop for Collecting<'_> {
    fn drop(&mut self) {
        let _ = self.0.audio_at_server();
    }
}

/// Sends the overlay's live text. `confirms_while_recording`: its source
/// confirms text while the recording runs (DanyWhere: the preview's model),
/// which the overlay shows by a paler tentative part.
pub(super) fn emit_stream_text(
    events: &dyn EventSink,
    committed: &str,
    tentative: &str,
    confirms_while_recording: bool,
) {
    events.send(CoreEvent::StreamText {
        committed: committed.to_string(),
        tentative: tentative.to_string(),
        confirms_while_recording,
    });
}

/// Drain a stream command channel, ignoring fed audio, until the caller
/// finalizes or cancels. Used when streaming can't actually run (model not
/// loaded / not streaming-capable) so the finalize handshake still completes
/// and the caller falls back to batch transcription.
fn drain_until_finalize(rx: mpsc::Receiver<StreamCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            StreamCmd::Feed(_) => {}
            StreamCmd::Finalize { reply, .. } => {
                let _ = reply.send((Ok(None), None));
                break;
            }
            StreamCmd::Cancel => break,
            StreamCmd::Abandon { reply } => {
                let _ = reply.send(None);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorder hands its frames to the router through the core's port
    /// (`LiveFrames`), and they reach a stream only while one is open.
    #[test]
    fn the_router_takes_the_recorders_frames_only_while_a_stream_is_open() {
        let router = StreamRouter::new();
        let frames: &dyn LiveFrames = &router;

        frames.feed(&[0.5; 4]);
        let (rx, _cancelled) = router.open();
        frames.feed(&[0.25; 4]);
        router.clear();
        frames.feed(&[0.75; 4]);

        let fed: Vec<Vec<f32>> = rx
            .try_iter()
            .filter_map(|command| match command {
                StreamCmd::Feed((frame, _)) => Some(frame),
                _ => None,
            })
            .collect();
        assert_eq!(fed, vec![vec![0.25; 4]]);
    }
}
