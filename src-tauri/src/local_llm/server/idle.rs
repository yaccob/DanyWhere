//! The app unloads the local model itself: it starts the helper without an
//! idle time of its own (`--idle-timeout 0`) and ends it once the model
//! wasn't used for [`IDLE_UNLOAD`], which frees all of its memory. Before,
//! the helper unloaded the model by itself and told nobody: the app guessed
//! by the clock, said "ready" while the next request loaded the model, and
//! an unloading could meet a dictation that had just begun.
//!
//! The server watches the idle time itself from its first start on
//! ([`LocalServer::watch_idle`], called where it starts a helper), so no
//! caller has to remember to; it looks every [`LOOK_EVERY`].
//!
//! A use is what keeps the model: a start or a warm-up ([`LocalServer::ensure_seen`],
//! such as the warm-up at a recording's start), a request for as long as it
//! runs ([`LocalServer::request_runs`]), and a recording that runs and will
//! need this model, as the warm-up decided at its start and again when an
//! instruction key came ([`LocalServer::recording_needs`]). A recording
//! that won't (another profile, a provider elsewhere) is no use of it.
//! Every use takes the server's lock or is read under it, and the decision
//! to unload is taken under the same lock: a dictation that starts before
//! the decision calls it off, and one that starts while the helper ends
//! waits for that end and then loads the model at once, while the person
//! still speaks. The activity says each step as it happens
//! ([`Change::UnloadBegins`], [`Change::Stopped`]); a helper that ended by
//! itself is noticed at the next look, without a request, as not loaded.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// How often the app looks whether the model's idle time is over and
/// whether its helper still runs.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Whether a recording that runs counts as a use ([`Watch::recording`]).
type Recording = Arc<dyn Fn() -> bool + Send + Sync>;

/// What the idle time goes by, beside the helper itself.
pub(super) struct Watch {
    /// How long the model may go without use: [`IDLE_UNLOAD`].
    unload_after: Duration,
    look_every: Duration,
    /// Whether the loop of [`LocalServer::watch_idle`] runs.
    watching: AtomicBool,
    /// Whether a recording runs now (the app's recorder); none until the
    /// app says ([`LocalServer::count_recordings`]).
    recording: std::sync::Mutex<Option<Recording>>,
    /// Whether the recording that runs, or the last one, will need this
    /// model ([`LocalServer::recording_needs`]).
    needed_by_recording: AtomicBool,
    /// How many requests and warm-ups run now ([`RequestRuns`]).
    requests: Arc<AtomicUsize>,
    /// The model files of the requests whose answer somebody waits for
    /// ([`LocalServer::request_runs`], not [`LocalServer::warm_up_runs`]),
    /// one entry per request; told to whoever waits for one to end
    /// ([`LocalServer::answers_change`]).
    answers: Arc<tokio::sync::watch::Sender<Vec<PathBuf>>>,
}

impl Watch {
    pub(super) fn new(unload_after: Duration, look_every: Duration) -> Self {
        Self {
            unload_after,
            look_every,
            watching: AtomicBool::new(false),
            recording: std::sync::Mutex::new(None),
            needed_by_recording: AtomicBool::new(false),
            requests: Arc::new(AtomicUsize::new(0)),
            answers: Arc::new(tokio::sync::watch::channel(Vec::new()).0),
        }
    }

    fn recording(&self) -> bool {
        let recording = lock(&self.recording).clone();
        recording.is_some_and(|recording| recording())
    }
}

/// A request or a warm-up to the helper that runs: a use until it is
/// dropped, and a request also an answer awaited.
pub struct RequestRuns {
    uses: Arc<AtomicUsize>,
    /// For a request, where its answer is noted and for which model file.
    answer: Option<(Arc<tokio::sync::watch::Sender<Vec<PathBuf>>>, PathBuf)>,
}

impl Drop for RequestRuns {
    fn drop(&mut self) {
        self.uses.fetch_sub(1, Ordering::SeqCst);
        if let Some((answers, model)) = &self.answer {
            answers.send_modify(|answers| {
                if let Some(at) = answers.iter().position(|awaited| awaited == model) {
                    answers.swap_remove(at);
                }
            });
        }
    }
}

/// What a look needs of the server, for the loop that outlives a borrow.
#[derive(Clone)]
struct Parts {
    running: Arc<tokio::sync::Mutex<Option<Running>>>,
    activity: Arc<tokio::sync::watch::Sender<State>>,
    deletions: Arc<std::sync::Mutex<deleting::Deletions>>,
    watch: Arc<Watch>,
}

impl Parts {
    async fn look(&self, now: Instant, recording: bool) {
        let watch = &self.watch;
        let mut running = self.running.lock().await;
        let Some(current) = running.as_mut() else {
            return;
        };
        let in_use = watch.requests.load(Ordering::SeqCst) > 0
            || (recording && watch.needed_by_recording.load(Ordering::SeqCst));
        if in_use {
            current.last_used = current.last_used.max(now);
        }
        if !current.process.is_running() {
            // Not an error to show: the next use starts it as after an
            // unloading. Why it ended is for the log.
            log::warn!(
                "The local model's helper ended by itself (it crashed, or the system ended it); the next use starts it again"
            );
            running.take();
            lock(&self.deletions).place = None;
            apply(&self.activity, Change::Stopped);
            return;
        }
        if now.saturating_duration_since(current.last_used) < watch.unload_after {
            return;
        }
        let Some(mut idle) = running.take() else {
            return;
        };
        log::info!(
            "The local model wasn't used for {} minutes: ending its helper to free its memory",
            watch.unload_after.as_secs() / 60
        );
        apply(&self.activity, Change::UnloadBegins);
        // The lock stays held until the helper has ended: a request that
        // comes meanwhile starts the next one right after.
        let _ = tokio::task::spawn_blocking(move || idle.process.stop()).await;
        lock(&self.deletions).place = None;
        apply(&self.activity, Change::Stopped);
    }

    async fn keep_looking(self) {
        loop {
            tokio::time::sleep(self.watch.look_every).await;
            let recording = self.watch.recording();
            self.look(Instant::now(), recording).await;
        }
    }
}

impl LocalServer {
    fn parts(&self) -> Parts {
        Parts {
            running: self.running.clone(),
            activity: self.activity.clone(),
            deletions: self.deletions.clone(),
            watch: self.idle.clone(),
        }
    }

    /// Looks at `now` whether the running helper's model wasn't used for
    /// its idle time, and ends it if so; notes a helper that ended by
    /// itself. `recording` says whether a recording runs, which is a use
    /// where it will need this model ([`Self::recording_needs`]). Waits for
    /// a start that loads the model now. The tests' clock; the app's loop
    /// is [`Self::watch_idle`].
    #[cfg(test)]
    pub async fn unload_if_idle(&self, now: Instant, recording: bool) {
        self.parts().look(now, recording).await;
    }

    /// Starts looking every [`LOOK_EVERY`] for as long as the app runs
    /// ([`Self::unload_if_idle`]), unless it looks already. On the runtime
    /// of the caller, a start of the helper.
    pub(super) fn watch_idle(&self) {
        if !self.idle.watching.swap(true, Ordering::SeqCst) {
            tokio::spawn(self.parts().keep_looking());
        }
    }

    /// Says how to tell whether a recording runs (`recording`).
    pub fn count_recordings(&self, recording: impl Fn() -> bool + Send + Sync + 'static) {
        *lock(&self.idle.recording) = Some(Arc::new(recording));
    }

    /// Says whether the recording that begins now will need this model
    /// (`needs`), and again when that changed during it.
    pub fn recording_needs(&self, needs: bool) {
        self.idle.needed_by_recording.store(needs, Ordering::SeqCst);
    }

    /// A request to the model file `model` that runs now: the model counts
    /// as used, and its answer as awaited there, until the returned value
    /// is dropped. While it is, no request for another model ends the
    /// helper that runs `model` ([`Self::ensure_seen`]).
    pub fn request_runs(&self, model: &Path) -> RequestRuns {
        self.idle
            .answers
            .send_modify(|answers| answers.push(model.to_path_buf()));
        let mut runs = self.warm_up_runs();
        runs.answer = Some((self.idle.answers.clone(), model.to_path_buf()));
        runs
    }

    /// A warm-up that runs now (`llm_client`): a use as
    /// [`Self::request_runs`] is, but nobody waits for its answer, so it
    /// doesn't keep a warm-up of another model from replacing the server
    /// ([`Self::answer_awaited`]).
    pub fn warm_up_runs(&self) -> RequestRuns {
        self.idle.requests.fetch_add(1, Ordering::SeqCst);
        RequestRuns {
            uses: self.idle.requests.clone(),
            answer: None,
        }
    }

    /// Whether a request to `model` runs now whose answer somebody waits
    /// for.
    pub(super) fn answer_awaited_on(&self, model: &Path) -> bool {
        self.idle
            .answers
            .borrow()
            .iter()
            .any(|awaited| awaited == model)
    }

    /// Tells of each request whose answer was awaited and that ended (and
    /// each that began) from now on.
    pub(super) fn answers_change(&self) -> tokio::sync::watch::Receiver<Vec<PathBuf>> {
        self.idle.answers.subscribe()
    }

    /// This server with the idle time `unload_after`, looked at every
    /// `look_every`; before anything started.
    #[cfg(test)]
    pub fn with_idle_times(mut self, unload_after: Duration, look_every: Duration) -> Self {
        self.idle = Arc::new(Watch::new(unload_after, look_every));
        self
    }
}

#[cfg(test)]
mod tests;
