//! The speech model's "Unload Model" after its time without use, and a
//! dictation that starts as that time ends: the start counts as use, so an
//! unloading that is only decided is called off, and one that has begun is
//! finished and the model loaded again at once, while the person speaks.
//! The clock is the test's: the idle watcher is handed the moment it looks.

use super::*;
use crate::transcription::unasked_unload::Owed;
use danywhere_core::events::{CoreEvent, EventSink, ModelStateKind};
use danywhere_core::server_sign::Holder;
use std::sync::OnceLock;

/// Five minutes: the factory's "Unload Model" (`ModelUnloadTimeout::Min5`).
const LIMIT_MS: u64 = 5 * 60 * 1000;

/// [`setup`] with Parakeet Ultra loaded in the helper.
fn loaded() -> Setup {
    let test = setup();
    assert_eq!(
        test.settings.model_unload_timeout,
        danywhere_core::settings::ModelUnloadTimeout::Min5
    );
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert!(test.manager.is_model_loaded());
    test
}

/// The manager's last use, `ago_ms` before `now_ms`.
fn last_used(test: &Setup, now_ms: u64, ago_ms: u64) {
    test.manager
        .last_activity
        .store(now_ms - ago_ms, Ordering::Relaxed);
}

fn loads(test: &Setup) -> usize {
    test.runs.loads().len()
}

#[test]
fn the_model_is_unloaded_once_its_time_without_use_is_over() {
    let test = loaded();
    let now = TranscriptionManager::now_ms();

    last_used(&test, now, LIMIT_MS - 1000);
    test.manager.unload_if_idle(now);
    assert!(test.manager.is_model_loaded(), "a second before its time");

    last_used(&test, now, LIMIT_MS + 1000);
    test.manager.unload_if_idle(now);
    assert!(!test.manager.is_model_loaded());
}

// The dictation's start (`initiate_model_load`) comes one step before the
// watcher looks: the start counts as use, and the model stays.
#[test]
fn a_dictation_that_starts_as_the_time_ends_keeps_its_model() {
    let test = loaded();
    let now = TranscriptionManager::now_ms();
    last_used(&test, now, LIMIT_MS + 1000);

    assert!(
        !test.manager.initiate_model_load(&id(ULTRA), true),
        "nothing to load: the model is there"
    );
    test.manager.unload_if_idle(TranscriptionManager::now_ms());

    assert!(test.manager.is_model_loaded());
    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);
    assert_eq!(loads(&test), 1, "loaded once");
}

// The watcher has begun the unloading: a dictation that starts right after
// loads the model again at once, and gets its text.
#[test]
fn a_dictation_right_after_the_unloading_loads_at_its_start() {
    let test = loaded();
    let now = TranscriptionManager::now_ms();
    last_used(&test, now, LIMIT_MS + 1000);
    test.manager.unload_if_idle(now);
    assert!(!test.manager.is_model_loaded());

    assert!(
        test.manager.initiate_model_load(&id(ULTRA), true),
        "the start loads it in the background"
    );
    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);
    assert_eq!(loads(&test), 2, "one load for the dictation");
}

/// A preview whose `unload` holds until the test lets it go, as the real
/// one waits for its helper's end; it says when an unload has begun.
#[derive(Default)]
struct SlowPreview {
    open: Mutex<bool>,
    opened: std::sync::Condvar,
    unloading: Mutex<usize>,
}

impl SlowPreview {
    fn let_go(&self) {
        *lock(&self.open) = true;
        self.opened.notify_all();
    }

    fn unloading(&self) -> usize {
        *lock(&self.unloading)
    }
}

impl danywhere_core::live_preview::PreviewEngine for SlowPreview {
    fn ready(&self) -> Result<(), danywhere_core::live_preview::PreviewUnavailable> {
        Ok(())
    }

    fn begin(
        &self,
        _language: Option<&str>,
        _text: danywhere_core::live_preview::PreviewSink,
    ) -> Option<Box<dyn danywhere_core::live_preview::PreviewStream>> {
        None
    }

    fn rewarm(&self) {}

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

// The watcher decides under the loading lock but ends the helpers beside
// the model (the preview's) outside it: a dictation that starts while the
// preview's helper ends doesn't wait for that before its microphone opens.
#[test]
fn a_dictation_start_does_not_wait_for_the_previews_end() {
    let preview = Arc::new(SlowPreview::default());
    let (test, _) = setup_previewed(
        settings(),
        None,
        Journal::default(),
        &[],
        Some(preview.clone()),
    );
    let test = Arc::new(test);
    test.manager.load_model(&id(ULTRA)).unwrap();
    let now = TranscriptionManager::now_ms();
    last_used(&test, now, LIMIT_MS + 1000);

    let watcher = std::thread::spawn({
        let test = test.clone();
        move || test.manager.unload_if_idle(now)
    });
    let waited = std::time::Instant::now();
    while preview.unloading() == 0 && waited.elapsed() < WAIT {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(preview.unloading(), 1, "the preview's end has begun");

    let (started, start) = std::sync::mpsc::channel();
    std::thread::spawn({
        let test = test.clone();
        move || {
            let loads = test.manager.initiate_model_load(&id(ULTRA), true);
            let _ = started.send(loads);
        }
    });
    // The preview's end lasts until the test lets it go: a start that
    // waited for it would never answer.
    let loads = start.recv_timeout(WAIT);
    preview.let_go();
    watcher.join().unwrap();
    assert_eq!(loads, Ok(true), "the start went on and loads the model");
    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);
}

/// Looks at the model in the moment each of its changes is told, on the
/// thread that tells it, as the app's tray and overlay do
/// (`tray::update_tray_menu`, `dictation_place::look_at_sign`).
#[derive(Default)]
struct TrayLooks {
    manager: OnceLock<TranscriptionManager>,
    told: Mutex<Vec<(ModelStateKind, Holder)>>,
}

impl EventSink for TrayLooks {
    fn send(&self, event: CoreEvent) {
        let (CoreEvent::ModelState(state), Some(manager)) = (event, self.manager.get()) else {
            return;
        };
        let _ = manager.dictation_holder();
        let holder = manager.holder();
        lock(&self.told).push((state.kind, holder));
    }
}

/// Whether `work` ends within [`WAIT`], on a thread of its own.
fn ends(work: impl FnOnce() + Send + 'static) -> bool {
    let (done, end) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        work();
        let _ = done.send(());
    });
    end.recv_timeout(WAIT).is_ok()
}

/// `unload` while the tray looks at the model: it ends, the model is told
/// as unloaded once, with nobody holding it, and a dictation right after
/// loads it again and gets its text.
fn unloads_while_the_tray_looks(unload: fn(&Setup)) {
    let mut test = loaded();
    let looks = Arc::new(TrayLooks::default());
    test.manager.events = looks.clone();
    assert!(looks.manager.set(test.manager.clone()).is_ok());
    let test = Arc::new(test);

    let unloading = test.clone();
    assert!(
        ends(move || unload(&unloading)),
        "the unload waits for itself"
    );
    assert!(!test.manager.is_model_loaded());
    assert_eq!(
        *lock(&looks.told),
        [(ModelStateKind::Unloaded, Holder::Nobody)]
    );

    let starting = test.clone();
    assert!(
        ends(move || {
            starting.manager.initiate_model_load(&id(ULTRA), true);
        }),
        "the next dictation's start hangs"
    );
    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn the_unload_after_its_time_ends_while_the_tray_looks_at_the_model() {
    unloads_while_the_tray_looks(|test| {
        let now = TranscriptionManager::now_ms();
        last_used(test, now, LIMIT_MS + 1000);
        test.manager.unload_if_idle(now);
    });
}

#[test]
fn the_unload_right_after_a_dictation_ends_while_the_tray_looks_at_the_model() {
    unloads_while_the_tray_looks(|test| test.manager.unload_unasked());
}

#[test]
fn an_owed_unload_ends_while_the_tray_looks_at_the_model() {
    unloads_while_the_tray_looks(|test| {
        let now = TranscriptionManager::now_ms();
        *test.manager.owed_unload() = Some(Owed::whole_since(now));
        test.manager.make_up_for_owed_unload(now + 1000);
    });
}

// A load that began once the unload had let the lock go tells its own
// state: "unloaded" never comes after it.
#[test]
fn an_unload_overtaken_by_a_load_says_nothing() {
    let mut test = loaded();
    let events = Arc::new(danywhere_core::events::testing::RecordingSink::default());
    test.manager.events = events.clone();
    test.manager.tell_unloaded_unless_loaded_again();
    assert_eq!(events.take(), []);
}

/// "Unload Model" set to "Immediately": the parts of a recording cut for
/// its text pieces keep the model loaded, since a spoken instruction may
/// still need it; the dictation lets go of it once it is done
/// (`maybe_unload_immediately`).
#[test]
fn the_parts_of_a_recording_keep_the_model_for_what_follows() {
    let mut stored = settings();
    stored.model_unload_timeout = danywhere_core::settings::ModelUnloadTimeout::Immediately;
    let test = setup_with(stored);
    test.manager.load_model(&id(ULTRA)).unwrap();
    let parts = test
        .manager
        .transcribe_parts(vec![vec![0.0; SECOND], vec![0.0; SECOND]], &test.settings)
        .expect("the parts");
    assert_eq!(parts.len(), 2);
    assert!(test.manager.is_model_loaded(), "kept for the instruction");
    test.manager.maybe_unload_immediately("the dictation");
    assert!(!test.manager.is_model_loaded());
}
