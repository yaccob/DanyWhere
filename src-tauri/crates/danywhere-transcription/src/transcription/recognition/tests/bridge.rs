//! The CPU as the bridge: while the app prepares the helper for a model on the
//! GPU (after a download, after an update of the app or the system), the CPU
//! runs it, and the next use after that takes it to the GPU.

use danywhere_core::settings::TranscribeAcceleratorSetting;

use super::*;

/// A load of the model `prefix` as `test`'s settings ask for it, on the CPU if
/// `cpu_only`.
fn load_of(test: &Setup, prefix: &str, cpu_only: bool) -> LoadRequest {
    LoadRequest {
        model: test.file(prefix),
        cpu_only,
        live: prefix == NEMOTRON,
    }
}

/// [`setup`] with a model the app still prepares the helper for.
fn pending() -> Setup {
    let test = setup();
    test.host.prepared_as(Preparation::Pending);
    test
}

/// The next dictation begins: loads what it needs, and waits for that.
/// Whether it loaded anything.
fn next_use(test: &Setup) -> bool {
    let loads = test
        .manager
        .initiate_model_load(&test.settings.selected_model, false);
    test.manager
        .load_wanted_model_after_current(&test.settings.selected_model, false);
    loads
}

#[test]
fn until_the_gpu_is_prepared_the_cpu_runs_the_model() {
    let test = pending();
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.runs.loads(), vec![load_of(&test, ULTRA, true)]);
    assert_eq!(test.helper.load_limits(), vec![CPU_LOAD_LIMIT]);
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn the_next_use_after_the_preparation_takes_the_model_to_the_gpu() {
    let test = pending();
    test.manager.load_model(&id(ULTRA)).unwrap();

    // Still being prepared: the model stays where it is, and no dictation
    // waits for a second load of it.
    assert!(!next_use(&test));
    assert_eq!(test.runs.loads().len(), 1);

    test.host.prepared_as(Preparation::Done);
    assert!(next_use(&test));
    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, ULTRA, true), load_of(&test, ULTRA, false)]
    );
    assert_eq!(
        test.helper.load_limits(),
        vec![CPU_LOAD_LIMIT, PREPARED_LOAD_LIMIT]
    );
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);

    // There it stays.
    assert!(!next_use(&test));
    assert_eq!(test.runs.loads().len(), 2);
}

#[test]
fn a_model_whose_own_stream_writes_the_text_streams_on_the_cpu_until_then() {
    let mut settings = settings();
    settings.selected_model = id(NEMOTRON);
    let test = setup_with(settings);
    test.host.prepared_as(Preparation::Pending);
    test.manager.load_model(&id(NEMOTRON)).unwrap();
    assert_eq!(test.runs.loads(), vec![load_of(&test, NEMOTRON, true)]);
}

#[test]
fn a_helper_that_rests_on_the_gpu_keeps_the_model_on_the_cpu_after_the_preparation() {
    let test = pending();
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.host.prepared_as(Preparation::Done);
    test.runs.rest(false, true);
    assert!(!next_use(&test), "it rests there");
    test.runs.rest(false, false);
    assert!(next_use(&test));
    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, ULTRA, true), load_of(&test, ULTRA, false)]
    );
}

#[test]
fn with_the_cpu_chosen_a_preparation_changes_nothing() {
    let mut settings = settings();
    settings.transcribe_accelerator = TranscribeAcceleratorSetting::Cpu;
    let test = setup_with(settings);
    test.host.prepared_as(Preparation::Pending);
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.host.prepared_as(Preparation::Done);
    assert!(!next_use(&test));
    assert_eq!(test.runs.loads(), vec![load_of(&test, ULTRA, true)]);
}

/// Without a GPU there is nothing to wait for, and without a window nobody
/// prepares anything beforehand: the load goes where the helper says.
#[test]
fn where_nothing_is_prepared_in_the_background_the_helper_chooses_the_device() {
    for preparation in [Preparation::NoGpu, Preparation::AtLoad] {
        let test = setup();
        test.host.prepared_as(preparation);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.runs.loads(), vec![load_of(&test, ULTRA, false)]);
        assert!(!next_use(&test), "{preparation:?}");
    }
}

/// The preparation compiles on the same processor that runs the model
/// meanwhile, so it pauses while the helper works for a dictation.
#[test]
fn the_helper_is_at_work_during_a_load_and_a_run_and_not_between_them() {
    let test = pending();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = |what: &'static str| -> Option<Box<dyn FnMut() + Send>> {
        let (manager, seen) = (test.manager.clone(), seen.clone());
        Some(Box::new(move || {
            lock(&seen).push((what, manager.helper_at_work()));
        }))
    };
    *lock(&test.helper.during_load) = watch("load");
    *lock(&test.helper.during_run) = watch("run");

    assert!(!test.manager.helper_at_work());
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert!(!test.manager.helper_at_work());
    test.dictate(2).unwrap();
    assert!(!test.manager.helper_at_work());
    assert_eq!(*lock(&seen), [("load", true), ("run", true)]);
}
