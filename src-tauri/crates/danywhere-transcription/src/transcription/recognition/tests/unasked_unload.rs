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
use danywhere_core::tray_state::TrayIconState;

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
        let waited = Instant::now();
        while self.preview.running() == 0 && waited.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(self.preview.running(), 1, "the preview runs");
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
        let waited = Instant::now();
        while self.identifier.unloading() == 0 && waited.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(self.identifier.unloading(), 1, "the unloading has begun");
        self.start_dictation();
        self.identifier.let_go();
        watcher.join().unwrap();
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

    it.test.manager.cancel_stream();
    it.test.manager.cancel_transcription();
    it.surface.set_phase(TrayIconState::Idle);
    assert_eq!(it.preview.running(), 0);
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

    it.test.manager.cancel_stream();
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
