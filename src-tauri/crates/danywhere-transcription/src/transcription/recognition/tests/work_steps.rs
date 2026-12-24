//! Each load and run tells what it may take by its own limit
//! (`Surface::work_step`), so "Forward typed keys" holds what was typed as
//! long as the step under way may take and no longer
//! (`danywhere_core::typed_keys::Keeper::on_step`).

use danywhere_core::helper_rescue::{retry_limit, run_limit, server_run_limit, LOAD_LIMIT};
use danywhere_core::speech_server::ServerDown;
use danywhere_core::surface::testing::ToldStep::Own;

use super::*;

// A load on a dictation's thread (its end loads the model of another
// profile, say) and its run.
#[test]
fn a_dictation_s_load_and_run_in_the_helper_tell_their_limits() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    test.runs.answer_load(Ok(Loaded {
        provider: "metal".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }));
    {
        let _runs = test.manager.runs_for(Some(7));
        test.manager.load_model(&id(ULTRA)).unwrap();
    }
    let load = fakes.surface.work_steps();
    assert_eq!(load.len(), 1, "{load:?}");
    let load = test.manager.helper_load_limit(&test.file(ULTRA), false);
    assert_eq!(fakes.surface.work_steps(), vec![load]);

    test.dictate(3).unwrap();
    assert_eq!(
        fakes.surface.work_steps(),
        vec![load, run_limit(true, 3 * SECOND)]
    );
}

#[test]
fn every_try_of_the_rescue_tells_its_own_limit() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    for provider in ["metal", "metal"] {
        test.runs.answer_load(Ok(Loaded {
            provider: provider.to_string(),
            device: "a test".to_string(),
            ..Default::default()
        }));
    }
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.answer_run(Err(RunError::Failed(
        "the helper process ended".to_string(),
    )));

    test.dictate(3).unwrap();

    // The first load, on a thread of no dictation, holds nothing.
    let load = test.manager.helper_load_limit(&test.file(ULTRA), false);
    assert_eq!(
        fakes.surface.work_steps(),
        vec![
            run_limit(true, 3 * SECOND),
            // A fresh helper: its load, and its run, with something after it.
            load,
            retry_limit(true, true, 3 * SECOND),
        ]
    );
}

#[test]
fn a_server_s_load_and_run_tell_their_limits() {
    let with = with_server();
    with.server_is_there();
    {
        let _runs = with.test.manager.runs_for(Some(7));
        with.test.manager.load_model(&id(ULTRA)).unwrap();
    }
    with.test.dictate(2).unwrap();
    assert_eq!(
        with.surface.work_steps(),
        vec![LOAD_LIMIT, server_run_limit(2 * SECOND)]
    );
}

// A load on a thread that names no dictation (the start's, which begins
// before the recording shows; History's) and History's runs are no
// dictation's steps: nobody waits for them to insert a text, so they hold
// no typed key. The dictation's run is its own step.
#[test]
fn a_load_or_a_run_outside_a_dictation_holds_nothing_and_the_dictation_s_run_is_its_own() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    test.runs.answer_load(Ok(Loaded {
        provider: "metal".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }));
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(fakes.surface.told_steps(), vec![]);
    // History's "Transcribe Again": a run on a thread of no dictation.
    test.manager
        .transcribe(vec![0.0; 3 * SECOND], &test.settings)
        .unwrap();
    assert_eq!(fakes.surface.told_steps(), vec![]);

    let _runs = test.manager.runs_for(Some(7));
    test.manager
        .transcribe(vec![0.0; 3 * SECOND], &test.settings)
        .unwrap();
    assert_eq!(
        fakes.surface.told_steps(),
        vec![Own(Some(7), run_limit(true, 3 * SECOND))]
    );
}

// A dictation whose run waits for a load under way (begun by its start
// before the recording showed, on a thread of no dictation) tells what is
// left of that load's limit as its step, before its run: the keys wait as
// long as the dictation does, and no longer.
#[test]
fn a_dictation_waiting_for_a_load_tells_what_is_left_of_it() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    // The load ends once the dictation waits for it.
    test.runs.load_after(Duration::from_secs(3600));
    assert!(test.manager.initiate_model_load(&id(ULTRA), false));
    std::thread::sleep(Duration::from_millis(300));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            wait_until(|| !fakes.surface.told_steps().is_empty());
            test.runs.load_after(Duration::ZERO);
        });
        let _runs = test.manager.runs_for(Some(7));
        test.manager
            .transcribe(vec![0.0; 3 * SECOND], &test.settings)
            .unwrap();
    });
    let load = test.manager.helper_load_limit(&test.file(ULTRA), false);
    let told = fakes.surface.told_steps();
    let (run, waited) = told.split_last().expect("steps");
    assert_eq!(*run, Own(Some(7), run_limit(true, 3 * SECOND)), "{told:?}");
    let Some(Own(Some(7), left)) = waited.last().copied() else {
        panic!("the wait for the load wasn't told: {told:?}");
    };
    assert!(left <= load, "{left:?} {load:?}");
    assert!(
        left > load / 2,
        "what is left of the load: {left:?} {load:?}"
    );
    assert!(
        waited.iter().all(|step| matches!(step, Own(Some(7), _))),
        "the load itself is no dictation's: {told:?}"
    );
}

// The model the app takes back by itself from a server that went away
// loads on a thread of its own while the dictation post-processes, say:
// the dictation doesn't wait for it, and nothing of it is told, also while
// the thread that asked is a dictation's.
#[test]
fn a_model_taken_back_from_a_server_that_went_away_holds_nothing_of_the_dictation() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    let loads = with.test.runs.loads().len();
    let before = with.surface.told_steps();

    // This thread is the dictation's, as its flow is.
    let _runs = manager.runs_for(Some(7));
    with.link.down_for(ServerDown::Unreachable);
    manager.server_away();
    // Its step would be told before the helper is asked to load.
    assert!(wait_until(|| with.test.runs.loads().len() > loads));
    assert_eq!(with.surface.told_steps(), before);
}

// The live side of a recording waits for the dictation's load while the
// recording runs, which holds the keys as long as it runs by itself: what
// is left of the load isn't told from there, or it would hold on after
// the recording ended, whatever came of the load. The dictation's run
// tells it where it still waits (above).
#[test]
fn the_live_side_waiting_for_a_load_tells_nothing() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    test.runs.load_after(Duration::from_millis(1500));
    assert!(test.manager.initiate_model_load(&id(ULTRA), false));
    test.manager.dictation_named(7);
    test.manager.start_stream(test.settings.clone());
    std::thread::sleep(Duration::from_millis(600));
    let told = fakes.surface.told_steps();
    test.manager.cancel_stream();
    assert_eq!(told, vec![]);
}

// "Paste Last Transcript" and the "Insert Last Dictation" service redo the
// last dictation for the application in front on a thread whose runs count
// for that dictation's sign (`runs_of_redone`). Its steps are no step of
// that dictation, which may still type its text: they tell nothing.
#[test]
fn a_redo_of_the_last_dictation_tells_no_step_of_it() {
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    test.runs.answer_load(Ok(Loaded {
        provider: "metal".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }));
    test.manager.load_model(&id(ULTRA)).unwrap();
    let _runs = test.manager.runs_of_redone(Some(7));
    test.manager
        .transcribe(vec![0.0; 3 * SECOND], &test.settings)
        .unwrap();
    assert_eq!(fakes.surface.told_steps(), vec![]);
}
