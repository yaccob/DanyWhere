//! The speech model's "Unload Model" after its time without use, and a
//! dictation that starts as that time ends: the start counts as use, so an
//! unloading that is only decided is called off, and one that has begun is
//! finished and the model loaded again at once, while the person speaks.
//! The clock is the test's: the idle watcher is handed the moment it looks.

use super::*;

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
