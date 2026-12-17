//! An unload nobody asked for (the time without use is over, or "Unload
//! Model" is "Immediately") and a recording whose live preview runs: the
//! preview goes on, and the unload is owed until the recording has ended
//! and its text is there, then made up for at the idle watcher's next look.
//! A recording that never ends keeps it owed for `OWED_AT_MOST_MS` at most.
//! The clock is the test's: the idle watcher is handed the moment it looks.

use super::*;
use crate::language_detection::identifier::LanguageIdentifier;
use crate::language_detection::{Identified, IdentifyError};
use crate::transcription::testing::manager_with_recognition_preview_and_identifier;
use crate::transcription::unasked_unload::OWED_AT_MOST_MS;
use danywhere_core::live_preview::{PreviewEngine, PreviewSink, PreviewStream, PreviewUnavailable};
use danywhere_core::settings::{ModelUnloadTimeout, OverlayStyle};
use danywhere_core::surface::testing::RecordingSurface;
use danywhere_core::surface::Surface;
use danywhere_core::tray_state::TrayIconState;
use std::sync::atomic::AtomicUsize;

/// Five minutes: the factory's "Unload Model" (`ModelUnloadTimeout::Min5`).
const LIMIT_MS: u64 = 5 * 60 * 1000;

/// What the preview's model went through.
#[derive(Default)]
struct Seen {
    /// Streams begun and not yet ended.
    running: usize,
    begun: usize,
    unloads: usize,
    /// Unloads while a stream ran, which end the real preview's stream
    /// with its helper.
    cut: usize,
}

/// A preview engine that notes an unload while one of its streams runs.
#[derive(Default)]
struct WatchedPreview(Arc<Mutex<Seen>>);

impl WatchedPreview {
    fn running(&self) -> usize {
        lock(&self.0).running
    }
    fn unloads(&self) -> usize {
        lock(&self.0).unloads
    }
    fn cut(&self) -> usize {
        lock(&self.0).cut
    }
}

impl PreviewEngine for WatchedPreview {
    fn ready(&self) -> Result<(), PreviewUnavailable> {
        Ok(())
    }

    fn begin(&self, _language: Option<&str>, _text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        let mut seen = lock(&self.0);
        seen.running += 1;
        seen.begun += 1;
        Some(Box::new(WatchedStream(self.0.clone())))
    }

    fn rewarm(&self) {}

    fn unload(&self) {
        let mut seen = lock(&self.0);
        seen.unloads += 1;
        if seen.running > 0 {
            seen.cut += 1;
        }
    }
}

struct WatchedStream(Arc<Mutex<Seen>>);

impl PreviewStream for WatchedStream {
    fn feed(&mut self, _pcm: &[f32]) {}
}

impl Drop for WatchedStream {
    fn drop(&mut self) {
        lock(&self.0).running -= 1;
    }
}

/// The identifier of the spoken language, whose `unload` holds until the
/// test lets it go, as the real one waits for its helper's end: the moment
/// in which a dictation can begin between the watcher's decision and the
/// preview's unload.
#[derive(Default)]
struct SlowIdentifier {
    open: Mutex<bool>,
    opened: std::sync::Condvar,
    unloading: Mutex<usize>,
}

impl SlowIdentifier {
    fn let_go(&self) {
        *lock(&self.open) = true;
        self.opened.notify_all();
    }

    fn unloading(&self) -> usize {
        *lock(&self.unloading)
    }
}

impl LanguageIdentifier for SlowIdentifier {
    fn ready(&self) -> bool {
        false
    }

    fn identify(&self, _speech: &[f32], _allowed: &[String]) -> Result<Identified, IdentifyError> {
        Err(IdentifyError::Missing)
    }

    fn unload(&self) {
        *lock(&self.unloading) += 1;
        let mut open = lock(&self.open);
        while !*open {
            open = self
                .opened
                .wait(open)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

/// A manager with Parakeet Ultra loaded, the preview's model beside it and
/// the slow identifier; German dictations with the live overlay.
struct Previewed {
    test: Arc<Setup>,
    surface: Arc<RecordingSurface>,
    preview: Arc<WatchedPreview>,
    identifier: Arc<SlowIdentifier>,
}

fn previewed_with(timeout: ModelUnloadTimeout) -> Previewed {
    let mut stored = settings();
    stored.overlay_style = OverlayStyle::Live;
    stored.live_preview_beside_model = true;
    stored.model_unload_timeout = timeout;
    let data = tempfile::tempdir().unwrap();
    let models = data.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join(filename(ULTRA)), b"a model file").unwrap();
    let runs = RecordingRuns::default();
    let journal = Journal::default();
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
    let preview = Arc::new(WatchedPreview::default());
    let identifier = Arc::new(SlowIdentifier::default());
    let (manager, fakes) = manager_with_recognition_preview_and_identifier(
        data.path(),
        &stored,
        recognition,
        preview.clone(),
        identifier.clone(),
    );
    let test = Setup {
        manager,
        runs,
        helper,
        host,
        journal,
        settings: stored,
        data,
    };
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert!(test.manager.is_model_loaded());
    // Only where the test holds it up.
    identifier.let_go();
    Previewed {
        test: Arc::new(test),
        surface: fakes.surface,
        preview,
        identifier,
    }
}

impl Previewed {
    /// A dictation's start as the app makes it: the load (which counts as
    /// use), then the recording's live side; returns once its preview runs.
    fn start_dictation(&self) {
        self.surface.set_phase(TrayIconState::Recording);
        self.test
            .manager
            .initiate_model_load(&self.test.settings.selected_model, true);
        self.test.manager.start_stream(self.test.settings.clone());
        assert!(
            wait_until(|| self.preview.running() == 1),
            "the preview runs"
        );
    }

    /// Returns once no load is under way: a load is a use, which puts the
    /// watcher's look off to the next one (`make_up_for_owed_unload`), and
    /// a dictation's load runs on a thread of its own.
    fn load_done(&self) {
        assert!(
            wait_until(|| !*lock(&self.test.manager.is_loading)),
            "the dictation's load is done"
        );
    }

    /// The recording's live side is cancelled and returns once its worker
    /// has ended: the worker notes a use (`touch_activity`) after its
    /// preview began, and on a busy machine it may do so only after the
    /// cancel, which puts the watcher's look off to the next one. Its guard
    /// lets go of `active_stream_worker` last of all it does.
    fn cancel_stream(&self) {
        self.test.manager.cancel_stream();
        assert!(
            wait_until(|| self
                .test
                .manager
                .active_stream_worker
                .load(Ordering::Acquire)
                == 0),
            "the stream's worker ended"
        );
    }

    /// The idle time is over at `now`, and the watcher looks: its decision
    /// is taken and the dictation model let go before a dictation starts,
    /// which begins while the identifier beside the model is let go, before
    /// the preview's model is. Returns once the watcher is done.
    fn due_as_a_dictation_starts(&self, now: u64) {
        self.test
            .manager
            .last_activity
            .store(now - LIMIT_MS - 1000, Ordering::Relaxed);
        *lock(&self.identifier.open) = false;
        let watcher = std::thread::spawn({
            let test = self.test.clone();
            move || test.manager.unload_if_idle(now)
        });
        assert!(
            wait_until(|| self.identifier.unloading() == 1),
            "the unloading has begun"
        );
        self.start_dictation();
        self.identifier.let_go();
        watcher.join().unwrap();
        // The watcher let the dictation's model go; the dictation's start
        // loads it again.
        self.load_done();
    }

    /// The recording ends and its text is transcribed; the dictation is
    /// still delivering it.
    fn recording_ends(&self) -> String {
        self.surface.set_phase(TrayIconState::Transcribing);
        let _runs = self
            .test
            .manager
            .runs_for(self.test.manager.dictation_under_way());
        self.test
            .manager
            .transcribe_recording(vec![0.0; 3 * SECOND], &self.test.settings)
            .expect("the dictation's text")
            .text
    }
}

// The time without use ends as a dictation starts: the preview's model is
// due to go while the recording's preview runs. The preview goes on to the
// recording's end, the dictation gets its text, and once its text is
// delivered the watcher's next look lets the preview's model go.
#[test]
fn an_idle_unload_due_while_the_preview_runs_waits_for_the_dictations_end() {
    let it = previewed_with(ModelUnloadTimeout::Min5);
    let now = TranscriptionManager::now_ms();
    it.due_as_a_dictation_starts(now);

    assert_eq!(it.preview.cut(), 0, "the preview went on");
    assert_eq!(it.preview.unloads(), 0);
    // While the recording runs, the watcher's looks leave it.
    it.test.manager.unload_if_idle(now + 10_000);
    assert_eq!(it.preview.unloads(), 0);

    assert_eq!(it.recording_ends(), RecordingRuns::TEXT);
    assert_eq!(
        it.preview.running(),
        0,
        "the preview ended with the recording"
    );
    it.test.manager.unload_if_idle(now + 20_000);
    assert_eq!(it.preview.unloads(), 0, "not while the text is delivered");

    it.surface.set_phase(TrayIconState::Idle);
    it.test.manager.unload_if_idle(now + 30_000);
    assert_eq!(it.preview.unloads(), 1, "the unload wasn't lost");
    assert_eq!(it.preview.cut(), 0);
    it.test.manager.unload_if_idle(now + 40_000);
    assert_eq!(it.preview.unloads(), 1, "made up for once");
}

// The same with a recording that is cancelled: the unload follows once
// the dictation is over.
#[test]
fn an_idle_unload_due_while_the_preview_runs_follows_a_cancel() {
    let it = previewed_with(ModelUnloadTimeout::Min5);
    let now = TranscriptionManager::now_ms();
    it.due_as_a_dictation_starts(now);
    assert_eq!(it.preview.cut(), 0, "the preview went on");

    it.cancel_stream();
    it.test.manager.cancel_transcription();
    it.surface.set_phase(TrayIconState::Idle);
    assert_eq!(it.preview.running(), 0);
    // The watcher's first look once the stream's worker has ended.
    it.test.manager.unload_if_idle(now + 10_000);
    assert_eq!(it.preview.unloads(), 1, "the unload wasn't lost");
    assert_eq!(it.preview.cut(), 0);
}

// A recording that never ends, by a fault, keeps the unload owed for
// `OWED_AT_MOST_MS` and no longer.
#[test]
fn a_recording_that_never_ends_keeps_the_model_for_a_limited_time() {
    let it = previewed_with(ModelUnloadTimeout::Min5);
    let now = TranscriptionManager::now_ms();
    it.due_as_a_dictation_starts(now);

    it.test.manager.unload_if_idle(now + OWED_AT_MOST_MS - 1000);
    assert_eq!(it.preview.unloads(), 0, "still owed");
    it.test.manager.unload_if_idle(now + OWED_AT_MOST_MS);
    assert_eq!(it.preview.unloads(), 1, "owed no longer");
    it.test
        .manager
        .unload_if_idle(now + OWED_AT_MOST_MS + 10_000);
    assert_eq!(it.preview.unloads(), 1);
}

// "Unload Model" set to "Immediately", and an unload nobody asked for while
// another dictation's recording runs (an earlier dictation redone, a
// History job's end): neither the recording's model nor its preview's goes
// then; both go once the dictation is over.
#[test]
fn an_immediate_unload_waits_for_the_recording_that_runs() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();

    it.test
        .manager
        .maybe_unload_immediately("another transcription");
    assert_eq!(it.preview.cut(), 0, "the preview went on");
    assert!(
        it.test.manager.is_model_loaded(),
        "the recording's model stays"
    );

    it.cancel_stream();
    it.surface.set_phase(TrayIconState::Idle);
    it.test
        .manager
        .unload_if_idle(TranscriptionManager::now_ms());
    assert_eq!(it.preview.unloads(), 1, "the unload wasn't lost");
    assert!(!it.test.manager.is_model_loaded());
}

// Without a recording the unload is what it was: at once.
#[test]
fn an_immediate_unload_without_a_recording_happens_at_once() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.test.manager.maybe_unload_immediately("transcription");
    assert_eq!(it.preview.unloads(), 1);
    assert!(!it.test.manager.is_model_loaded());
    it.test
        .manager
        .unload_if_idle(TranscriptionManager::now_ms());
    assert_eq!(it.preview.unloads(), 1, "nothing owed");
}

// An unload the person asks for (the tray's "Unload Model", a model
// deleted) goes on during a recording, as before.
#[test]
fn an_unload_by_hand_goes_on_during_a_recording() {
    let it = previewed_with(ModelUnloadTimeout::Min5);
    it.start_dictation();
    it.test.manager.request_unload();
    assert_eq!(it.preview.cut(), 1);
    assert!(!it.test.manager.is_model_loaded());
}

/// A History job's control whose every step lets the idle watcher look
/// first, as it does every few seconds while the job runs.
struct WatchedJob<'a> {
    it: &'a Previewed,
    looks: AtomicUsize,
    /// The watcher's clock at its first look; each look a second later.
    from_ms: u64,
}

impl<'a> WatchedJob<'a> {
    fn new(it: &'a Previewed, from_ms: u64) -> Self {
        Self {
            it,
            looks: AtomicUsize::new(0),
            from_ms,
        }
    }

    /// Transcribes 100 s of audio as "Transcribe Again" does, in pieces.
    fn run(&self) -> anyhow::Result<String> {
        self.it
            .test
            .manager
            .transcribe_in_chunks(vec![0.0; 100 * SECOND], &self.it.test.settings, self)
            .map(|text| text.expect("not stopped").text)
    }
}

impl crate::transcription::ChunkControl for WatchedJob<'_> {
    fn proceed(&self) -> bool {
        let look = self.looks.fetch_add(1, Ordering::SeqCst) as u64;
        self.it
            .test
            .manager
            .unload_if_idle(self.from_ms + look * 1000);
        true
    }

    fn progress(&self, _done: usize, _total: usize) {}
}

impl Previewed {
    /// The dictation's recording ends and the dictation is over, as when
    /// it is cancelled; its end asks for the immediate unload.
    fn dictation_over(&self) {
        self.cancel_stream();
        self.surface.set_phase(TrayIconState::Idle);
        self.test
            .manager
            .maybe_unload_immediately("transcription session");
    }

    /// How often the dictation's model was let go.
    fn let_go(&self) -> usize {
        self.test
            .journal()
            .iter()
            .filter(|step| **step == "Sharplight lets go")
            .count()
    }

    /// A History job's run as the job loop has it: held from its queueing
    /// to its end, then the immediate unload unless a dictation runs.
    fn job(&self, from_ms: u64) -> anyhow::Result<String> {
        let text = WatchedJob::new(self, from_ms).run();
        self.test.manager.set_job_active(false);
        if !self.surface.dictation_in_progress() {
            self.test
                .manager
                .maybe_unload_immediately("background transcription");
        }
        text
    }
}

// The way a job lost its model: a History job ends while a recording runs, so the
// unload is owed; during that recording "Transcribe Again" starts another
// job, which makes the dictation's end leave the unload; the watcher's
// looks while that job runs leave the model to it, and its pieces all get
// their text.
#[test]
fn an_owed_unload_leaves_the_model_to_a_history_job_queued_during_the_recording() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();
    // The first job's end, while the recording runs.
    it.test
        .manager
        .maybe_unload_immediately("background transcription");
    // "Transcribe Again" for another entry: queued, so the model is held.
    it.test.manager.set_job_active(true);
    it.dictation_over();
    assert!(it.test.manager.is_model_loaded(), "the job holds the model");

    let pieces_before = it.test.runs.runs().len();
    let text = it
        .job(TranscriptionManager::now_ms())
        .expect("every piece of the job gets its text");
    assert!(!text.is_empty());
    assert!(
        it.test.runs.runs().len() - pieces_before > 1,
        "the job ran in pieces"
    );
    assert_eq!(it.preview.cut(), 0);
}

// A job in several pieces alone: an unload owed from a recording that is
// over now, and the job starts before the watcher looked. The watcher's
// looks between the pieces leave the model to the job.
#[test]
fn an_owed_unload_leaves_the_model_to_a_history_job_in_several_pieces() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();
    it.test
        .manager
        .maybe_unload_immediately("another transcription");
    it.cancel_stream();
    it.surface.set_phase(TrayIconState::Idle);
    // Queued before the watcher's next look.
    it.test.manager.set_job_active(true);

    let pieces_before = it.test.runs.runs().len();
    it.job(TranscriptionManager::now_ms())
        .expect("every piece of the job gets its text");
    assert!(it.test.runs.runs().len() - pieces_before > 1);
}

// After the job, the owed unload happens, and once: the dictation's model
// and the models beside it, the preview's and the language identifier's.
#[test]
fn after_the_job_the_owed_unload_happens_once() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();
    it.test
        .manager
        .maybe_unload_immediately("background transcription");
    it.test.manager.set_job_active(true);
    it.dictation_over();
    let now = TranscriptionManager::now_ms();
    it.job(now).unwrap();
    assert_eq!(it.preview.unloads(), 1, "the preview's model went");
    assert_eq!(it.identifier.unloading(), 1, "the identifier went");
    assert_eq!(it.let_go(), 1, "the dictation's model went");
    assert!(!it.test.manager.is_model_loaded());

    it.test.manager.unload_if_idle(now + 60_000);
    it.test.manager.unload_if_idle(now + 70_000);
    assert_eq!(it.preview.unloads(), 1, "once");
    assert_eq!(it.identifier.unloading(), 1, "once");
    assert_eq!(it.let_go(), 1, "once");
}

// While the job runs the beside models stay too: the identifier the job
// may ask for the language and the preview's model.
#[test]
fn an_owed_unload_leaves_the_models_beside_the_dictations_while_a_job_runs() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();
    it.test
        .manager
        .maybe_unload_immediately("background transcription");
    it.test.manager.set_job_active(true);
    it.dictation_over();
    let now = TranscriptionManager::now_ms();
    it.test.manager.unload_if_idle(now);
    it.test.manager.unload_if_idle(now + 1000);
    assert_eq!(it.preview.unloads(), 0);
    assert_eq!(it.identifier.unloading(), 0);
    assert_eq!(it.let_go(), 0);
}

// An unload owed for longer than `OWED_AT_MOST_MS` doesn't tear the model
// out of a running job either: it waits for the job's end, then goes.
#[test]
fn an_overdue_unload_waits_for_the_running_job() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.start_dictation();
    let now = TranscriptionManager::now_ms();
    it.test
        .manager
        .maybe_unload_immediately("background transcription");
    it.test.manager.set_job_active(true);

    // The recording never ends, and the job runs past the limit.
    WatchedJob::new(&it, now + OWED_AT_MOST_MS)
        .run()
        .expect("every piece of the job gets its text");
    assert_eq!(it.preview.unloads(), 0, "not while the job runs");
    assert_eq!(it.let_go(), 0, "not while the job runs");

    // The job is over; the recording still runs.
    it.test.manager.set_job_active(false);
    it.test
        .manager
        .unload_if_idle(now + OWED_AT_MOST_MS + 600_000);
    assert_eq!(it.preview.unloads(), 1, "once the job is over");
    assert_eq!(it.let_go(), 1);
    assert!(!it.test.manager.is_model_loaded());
}

// "Immediately"'s unload looks at the job first; a job queued after that
// look, whose start found the model loaded, keeps it: the unload looks again
// under the lock the job's load takes.
#[test]
fn an_immediate_unload_leaves_the_model_to_a_job_queued_after_its_first_look() {
    let it = previewed_with(ModelUnloadTimeout::Immediately);
    it.test.manager.set_job_active(true);
    it.test.manager.unload_unasked();
    assert!(it.test.manager.is_model_loaded(), "the job keeps the model");
    assert_eq!(it.preview.unloads(), 0);
    assert_eq!(it.let_go(), 0);

    it.test.manager.set_job_active(false);
    it.test
        .manager
        .maybe_unload_immediately("background transcription");
    assert!(!it.test.manager.is_model_loaded());
    assert_eq!(it.let_go(), 1);
}
