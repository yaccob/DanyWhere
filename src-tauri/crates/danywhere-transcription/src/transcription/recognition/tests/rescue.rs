//! What follows when the helper fails a load or a run: a fresh helper, then
//! the CPU, with the same audio (`super::super::rescue`), then an error that
//! says what helps; and the way back once the helper has rested.

use danywhere_core::helper_rescue::run_limit;

use super::*;

/// A load of Parakeet Ultra as `test`'s settings ask for it, on the CPU if
/// `cpu_only`.
fn load_of(test: &Setup, cpu_only: bool) -> LoadRequest {
    LoadRequest {
        model: test.file(ULTRA),
        cpu_only,
        live: false,
    }
}

/// [`setup`] with Parakeet Ultra loaded in the helper, on its GPU, as the
/// helper says of every load that doesn't ask for the CPU.
fn loaded_on_the_gpu() -> Setup {
    let test = setup();
    test.runs.answer_load(Ok(on("metal")));
    test.manager.load_model(&id(ULTRA)).unwrap();
    test
}

/// The helper loaded the model on `provider`.
fn on(provider: &str) -> Loaded {
    Loaded {
        provider: provider.to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }
}

fn broke() -> Result<RunText, RunError> {
    Err(RunError::Failed("the helper process ended".to_string()))
}

fn hung() -> Result<RunText, RunError> {
    Err(RunError::TimedOut("the helper took too long".to_string()))
}

fn load_broke() -> Result<Loaded, LoadError> {
    Err(LoadError::new(Failure::Broke, "the helper process ended"))
}

#[test]
fn a_run_the_helper_breaks_off_is_run_again_in_a_fresh_helper() {
    let test = loaded_on_the_gpu();
    test.runs.answer_run(broke());

    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);

    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, false), load_of(&test, false)],
        "the model is loaded as it was"
    );
    assert_eq!(test.runs.runs().len(), 2);
    assert_eq!(test.runs.runs()[0], test.runs.runs()[1], "the same audio");
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn a_run_the_helper_breaks_off_twice_is_run_on_the_cpu_and_the_model_stays_there() {
    let test = loaded_on_the_gpu();
    test.runs.answer_run(broke());
    test.runs.answer_run(broke());
    for provider in ["metal", "cpu"] {
        test.runs.answer_load(Ok(on(provider)));
    }

    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);

    assert_eq!(
        test.runs.loads(),
        vec![
            load_of(&test, false),
            load_of(&test, false),
            load_of(&test, true)
        ]
    );
    assert_eq!(
        test.manager.current_backend().as_deref(),
        Some("sharplight-cpu")
    );
    // DanyWhere: the CPU it fell back to is what it last ran on.
    assert_eq!(
        test.manager.last_helper_backend().as_deref(),
        Some("sharplight-cpu")
    );
    // The next dictation runs where the last one worked, at once.
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert_eq!(test.runs.loads().len(), 3);
    assert_eq!(test.runs.runs().len(), 4);
}

/// The person has waited for a whole limit by then.
#[test]
fn a_run_the_helper_hangs_on_goes_to_the_cpu_without_asking_the_same_again() {
    let test = loaded_on_the_gpu();
    test.runs.answer_run(hung());
    test.runs.answer_load(Ok(on("cpu")));

    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);

    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, false), load_of(&test, true)]
    );
    // The run that hung was given up after the limit of a GPU; nothing
    // follows the CPU, so it got all the time a run has there.
    assert_eq!(
        *lock(&test.helper.run_limits),
        vec![run_limit(true, 3 * SECOND), run_limit(false, 3 * SECOND)]
    );
}

/// The dictation fails with an error, and its recording is in History as
/// after every failed transcription.
#[test]
fn what_fails_on_the_cpu_too_is_an_error_and_the_next_use_loads_again() {
    let test = loaded_on_the_gpu();
    for provider in ["metal", "cpu"] {
        test.runs.answer_load(Ok(on(provider)));
    }
    for _ in 0..3 {
        test.runs.answer_run(broke());
    }

    let failed = test.dictate(3);

    assert_eq!(speech_failure(&failed), Some(SpeechFailure::Other));
    assert!(failed.unwrap_err().to_string().contains("ended"));
    // Nothing follows the CPU, so it got all the time a run has there.
    assert_eq!(
        lock(&test.helper.run_limits).last(),
        Some(&run_limit(false, 3 * SECOND))
    );
    assert_eq!(test.runs.runs().len(), 3);
    assert_eq!(test.manager.holding_engine(), None);
    assert_eq!(test.manager.get_current_model(), None);
    // "Transcribe Again" from History loads the model afresh.
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
}

/// A card another program filled, and too little of the computer's own
/// memory: the person can close something.
#[test]
fn a_run_without_enough_memory_anywhere_says_so() {
    let test = loaded_on_the_gpu();
    for provider in ["metal", "cpu"] {
        test.runs.answer_load(Ok(on(provider)));
    }
    for _ in 0..3 {
        test.runs.answer_run(Err(RunError::Failed(
            "OutOfMemoryException: 1129 MiB needed, 300 MiB free".to_string(),
        )));
    }
    assert_eq!(
        speech_failure(&test.dictate(3)),
        Some(SpeechFailure::TooLittleMemory)
    );
}

#[test]
fn a_cancel_during_the_second_try_ends_it_and_nothing_follows() {
    let test = loaded_on_the_gpu();
    let manager = test.manager.clone();
    let runs = test.runs.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || {
        if runs.runs().len() == 1 {
            manager.cancel_transcription();
        }
    }));
    test.runs.answer_run(broke());
    test.runs.answer_run(broke());

    let result = test.dictate(3);

    assert!(cancelled(&result), "{result:?}");
    assert_eq!(test.runs.runs().len(), 2);
}

/// The helper holds the model on the CPU by then, and the next dictation's
/// run is given the time a run takes there.
#[test]
fn a_cancel_while_the_model_goes_to_the_cpu_leaves_it_there() {
    let test = loaded_on_the_gpu();
    test.runs.answer_run(hung());
    test.runs.answer_load(Ok(on("cpu")));
    let manager = test.manager.clone();
    *lock(&test.helper.during_load) = Some(Box::new(move || manager.cancel_transcription()));

    let result = test.dictate(3);

    assert!(cancelled(&result), "{result:?}");
    assert_eq!(test.runs.runs().len(), 1, "nothing follows a cancel");
    assert_eq!(
        test.manager.current_backend().as_deref(),
        Some("sharplight-cpu")
    );
    *lock(&test.helper.during_load) = None;
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert_eq!(
        lock(&test.helper.run_limits).last(),
        Some(&run_limit(false, SECOND))
    );
}

/// Pieces of a long recording: the one that failed is run again, the ones
/// before it keep their text, and the ones after it run where it worked.
#[test]
fn a_piece_that_fails_in_the_middle_costs_no_other_piece_a_run() {
    let test = loaded_on_the_gpu();
    test.runs.answer_run(Ok(RunText {
        text: "first".to_string(),
        language: None,
        last: None,
    }));
    test.runs.answer_run(broke());

    let text = test.dictate(75).unwrap();

    assert!(text.starts_with("first"), "{text}");
    let samples: Vec<usize> = test.runs.runs().iter().map(|(n, _)| *n).collect();
    assert_eq!(samples[1], samples[2], "the piece that failed");
    let total: usize = samples.iter().sum::<usize>() - samples[1];
    assert_eq!(total, 75 * SECOND, "{samples:?}");
}

#[test]
fn a_load_the_helper_breaks_off_is_tried_again_then_on_the_cpu() {
    let test = setup();
    test.runs.answer_load(load_broke());
    test.runs.answer_load(load_broke());
    test.runs.answer_load(Ok(on("cpu")));

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        test.runs.loads(),
        vec![
            load_of(&test, false),
            load_of(&test, false),
            load_of(&test, true)
        ]
    );
    assert_eq!(
        test.helper.load_limits(),
        vec![PREPARED_LOAD_LIMIT, PREPARED_LOAD_LIMIT, CPU_LOAD_LIMIT]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn a_load_the_helper_hangs_on_goes_to_the_cpu_and_if_that_hangs_it_is_an_error() {
    let test = setup();
    test.helper.hang_on_load();

    // The dictation's model, loaded as its recording starts.
    let failed = test.manager.load_model(&id(ULTRA));

    assert_eq!(speech_failure(&failed), Some(SpeechFailure::Other));
    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, false), load_of(&test, true)]
    );
    assert_eq!(test.helper.waited(), PREPARED_LOAD_LIMIT + CPU_LOAD_LIMIT);
    assert_eq!(test.manager.holding_engine(), None);
}

/// The helper was free to take the CPU itself.
#[test]
fn a_model_the_helper_refuses_is_an_error_without_another_try() {
    let test = setup();
    test.runs
        .answer_load(Err("no provider loads the model (metal: a; cpu: a)"
            .to_string()
            .into()));

    let failed = test.manager.load_model(&id(ULTRA));

    assert_eq!(speech_failure(&failed), Some(SpeechFailure::FileDamaged));
    assert_eq!(test.runs.loads().len(), 1);
    assert_eq!(test.manager.holding_engine(), None);
    // Nothing to wait for: the rest of no device changes it.
    assert!(!test.manager.helper_is_due());
}

/// Its file is whole: the next try may find the memory free.
#[test]
fn a_model_refused_for_want_of_memory_says_so_and_is_asked_again() {
    let test = setup();
    test.runs.answer_load(Err(
        "no provider loads the model (vulkan: OutOfMemoryException: 1129 MiB needed, 300 MiB \
         free; cpu: OutOfMemoryException: x)"
            .to_string()
            .into(),
    ));

    let failed = test.manager.load_model(&id(ULTRA));

    assert_eq!(
        speech_failure(&failed),
        Some(SpeechFailure::TooLittleMemory)
    );
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn a_load_that_fails_everywhere_is_an_error() {
    let test = setup();
    for _ in 0..3 {
        test.runs.answer_load(load_broke());
    }

    let failed = test.manager.load_model(&id(ULTRA));

    assert_eq!(speech_failure(&failed), Some(SpeechFailure::Other));
    assert!(failed.unwrap_err().to_string().contains("ended"));
    assert_eq!(test.runs.loads().len(), 3);
    assert_eq!(test.manager.holding_engine(), None);
}

/// The model is loaded as the recording starts; the dictation's end finds
/// none and says why, not just that there is none.
#[test]
fn a_dictation_whose_model_did_not_load_says_why() {
    let test = setup();
    test.runs.answer_load(Err(
        "no provider loads the model \
                               (metal: OutOfMemoryException: x; cpu: OutOfMemoryException: x)"
            .to_string()
            .into(),
    ));
    test.manager.load_model(&id(ULTRA)).unwrap_err();

    assert_eq!(
        speech_failure(&test.dictate(2)),
        Some(SpeechFailure::TooLittleMemory)
    );
    // A load that works ends it.
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.manager.unload_model().unwrap();
    assert_eq!(speech_failure(&test.dictate(2)), None);
}

#[test]
fn a_build_without_the_helper_says_so() {
    let test = setup();
    test.host.without_helper();
    let failed = test.manager.load_model(&id(ULTRA));
    assert_eq!(speech_failure(&failed), Some(SpeechFailure::HelperMissing));
    assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
}

#[test]
fn with_the_cpu_chosen_the_helper_tries_there_twice_and_never_the_gpu() {
    let mut settings = settings();
    settings.transcribe_accelerator = danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
    let test = setup_with(settings);
    test.runs.answer_load(Ok(on("cpu")));
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.answer_load(Ok(on("cpu")));
    test.runs.answer_run(broke());
    test.runs.answer_run(broke());

    assert_eq!(speech_failure(&test.dictate(3)), Some(SpeechFailure::Other));

    assert_eq!(test.runs.loads(), vec![load_of(&test, true); 2]);
}

/// Two failures in a row make it rest there
/// (`danywhere_core::helper_rescue::Rest`).
#[test]
fn while_the_helper_rests_on_the_gpu_it_holds_the_model_on_the_cpu_and_then_takes_it_back() {
    let test = setup();
    test.runs.rest(false, true);

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(test.runs.loads(), vec![load_of(&test, true)]);
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    // Every dictation starts with the question whether its model is loaded.
    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));
    assert_eq!(test.runs.loads().len(), 1, "no dictation waits anew");

    test.runs.rest(false, false);
    assert!(test.manager.initiate_model_load(&id(ULTRA), false));
    assert!(wait_until(|| test.runs.loads().len() == 2));
    assert_eq!(test.runs.loads()[1], load_of(&test, false));
    assert!(wait_until(
        || test.manager.holding_engine() == Some(Engine::Sharplight)
    ));
    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));
}

/// Nothing else would run the model: a dictation gets its chance, on the
/// device it is likelier to work on.
#[test]
fn while_the_helper_rests_on_both_it_is_asked_on_the_cpu_all_the_same() {
    let test = setup();
    test.runs.rest(false, true);
    test.runs.rest(true, true);

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(test.runs.loads(), vec![load_of(&test, true)]);
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));

    test.runs.rest(false, false);
    assert!(test.manager.initiate_model_load(&id(ULTRA), false));
    assert!(wait_until(|| test.runs.loads().len() == 2));
    assert_eq!(test.runs.loads()[1], load_of(&test, false));
}

/// The model's own stream hung, and the person cancelled instead of waiting
/// for the recording's run, which would have moved the model.
#[test]
fn a_model_held_on_the_gpu_the_helper_rests_on_goes_to_the_cpu_at_its_next_use() {
    let test = loaded_on_the_gpu();
    test.runs.rest(false, true);
    test.runs.answer_load(Ok(on("cpu")));

    assert!(test.manager.initiate_model_load(&id(ULTRA), false));

    assert!(wait_until(|| {
        test.manager.current_backend().as_deref() == Some("sharplight-cpu")
    }));
    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, false), load_of(&test, true)]
    );
    assert!(wait_until(|| test.manager.try_start_loading().is_some()));
    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));
}

/// With the CPU chosen, a run hung there and was cancelled: there is no
/// other place for the model.
#[test]
fn a_model_held_on_the_cpu_the_helper_rests_on_stays_there() {
    let mut settings = settings();
    settings.transcribe_accelerator = danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
    let test = setup_with(settings);
    test.runs.answer_load(Ok(on("cpu")));
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.rest(true, true);

    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert_eq!(test.runs.loads().len(), 1);
}

/// A file job writes one transcript with one model held in one place.
#[test]
fn a_model_a_file_job_holds_goes_back_only_after_it() {
    let test = setup();
    test.runs.rest(false, true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.rest(false, false);
    test.manager.set_job_active(true);

    assert!(!test.manager.initiate_model_load(&id(ULTRA), false));

    test.manager.set_job_active(false);
    assert!(test.manager.initiate_model_load(&id(ULTRA), false));
}

#[test]
fn another_choice_of_hardware_acceleration_ends_the_rest() {
    let test = setup();
    test.runs.fail();

    test.manager.retry_gpu();

    assert_eq!(test.runs.forgotten(), 1);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

/// The model's own stream hung at its end: the recording's run is the second
/// try, not the first again.
#[test]
fn after_a_stream_that_hung_the_recording_goes_to_the_cpu_at_once() {
    let test = loaded_on_the_gpu();
    test.manager.stream_hung("the helper took too long");
    test.runs.answer_load(Ok(on("cpu")));

    assert_eq!(test.dictate(3).unwrap(), RecordingRuns::TEXT);

    assert_eq!(
        test.runs.loads(),
        vec![load_of(&test, false), load_of(&test, true)]
    );
    assert_eq!(test.runs.runs().len(), 1, "once, on the CPU");
    // Only for that recording.
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert_eq!(test.runs.loads().len(), 2);
}
