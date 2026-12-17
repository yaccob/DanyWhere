//! DanyWhere: a dictation whose model has no files on this computer
//! (`danywhere_core::server_dictation`): only the server in use holds it,
//! nothing loads here, and a server that doesn't take or run the recording
//! makes the transcription fail with `ServerNeededForModel`, which the
//! dictation's end says, instead of this computer transcribing.

use super::*;
use danywhere_core::server_dictation::ServerNeededForModel;
use danywhere_core::speech_server::ServerDown;

/// German dictations with Parakeet Ultra, whose files aren't on this
/// computer, and a server's recognition; no server is set yet.
fn without_files() -> WithServer {
    with_server_missing(settings(), &[ULTRA])
}

/// Whether `result` failed because the server is needed.
fn needs_server<T: std::fmt::Debug>(result: &anyhow::Result<T>) -> bool {
    result
        .as_ref()
        .err()
        .and_then(|error| error.downcast_ref::<ServerNeededForModel>())
        .is_some_and(|needed| needed.model == id(ULTRA))
}

/// Nothing of this computer's loaded or ran.
fn nothing_here(test: &Setup) {
    assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
}

#[test]
fn a_model_without_files_loads_in_the_server_that_offers_it_and_runs_there() {
    let with = without_files();
    with.server_is_there();

    with.test.manager.load_model(&id(ULTRA)).unwrap();

    // The server reads the model's file name only; nothing is downloaded.
    assert_eq!(
        with.remote.loads(),
        vec![LoadRequest {
            model: with.test.file(ULTRA),
            cpu_only: false,
            live: false
        }]
    );
    assert!(!with.test.file(ULTRA).exists());
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(with.test.dictate(2).unwrap(), SERVER_TEXT);
    assert_eq!(with.remote.runs().len(), 1);
    nothing_here(&with.test);
}

#[test]
fn a_server_still_connecting_is_asked_for_a_model_without_files() {
    let with = without_files();
    // Set, and no session open yet; nothing says it is down.
    with.link.set();

    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(with.remote.loads().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    nothing_here(&with.test);
}

#[test]
fn a_load_the_server_does_not_take_loads_nothing_here_and_says_nothing_yet() {
    let with = without_files();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));

    let loaded = with.test.manager.load_model(&id(ULTRA));

    assert!(needs_server(&loaded), "{loaded:?}");
    assert_eq!(with.remote.loads().len(), 1);
    assert!(!with.test.manager.is_model_loaded());
    assert_eq!(with.test.manager.holding_engine(), None);
    nothing_here(&with.test);
    // The dictation's end says why; no notice of its own, and none saying
    // that this computer transcribed.
    assert_eq!(with.notices.take(), Vec::new());
}

#[test]
fn a_load_that_can_go_nowhere_is_not_started() {
    for down in [
        ServerDown::Unreachable,
        ServerDown::Unauthorized,
        ServerDown::Refused,
        ServerDown::Busy,
    ] {
        let with = without_files();
        with.link.down_for(down);
        assert!(
            !with.test.manager.initiate_model_load(&id(ULTRA), true),
            "{down:?}"
        );
        assert!(with.remote.loads().is_empty(), "{down:?}");
        assert_eq!(with.notices.take(), Vec::new(), "{down:?}");
    }
    // Without a server in use.
    let with = without_files();
    assert!(!with.test.manager.initiate_model_load(&id(ULTRA), true));
    // With one that doesn't offer the model.
    with.link
        .connected(vec![offered("another-model", false, true)]);
    assert!(!with.test.manager.initiate_model_load(&id(ULTRA), true));
    assert!(with.remote.loads().is_empty());
    assert_eq!(with.notices.take(), Vec::new());
    nothing_here(&with.test);
}

#[test]
fn a_dictation_whose_model_did_not_load_fails_as_needing_the_server() {
    let with = without_files();
    with.link.down_for(ServerDown::Unreachable);
    assert!(!with.test.manager.initiate_model_load(&id(ULTRA), true));

    let dictated = with.test.dictate(2);

    assert!(needs_server(&dictated), "{dictated:?}");
    nothing_here(&with.test);
}

#[test]
fn a_run_the_server_fails_for_a_model_without_files_fails_and_nothing_runs_here() {
    for answer in [
        RunError::Failed("the server ran nothing".to_string()),
        RunError::Unreachable {
            reason: "the connection to the server was lost".to_string(),
            sent: true,
        },
    ] {
        let with = without_files();
        with.server_is_there();
        with.test.manager.load_model(&id(ULTRA)).unwrap();
        with.notices.take();
        with.remote.answer_run(Err(answer.clone()));

        let dictated = with.test.dictate(3);

        assert!(needs_server(&dictated), "{answer:?}: {dictated:?}");
        assert_eq!(with.remote.runs().len(), 1, "{answer:?}");
        nothing_here(&with.test);
        // No "Server Didn't Transcribe": nothing transcribed here. The
        // dictation's end says why.
        assert_eq!(with.notices.take(), Vec::new(), "{answer:?}");
        // The model is let go of, so that its next use asks the server
        // again.
        assert!(!with.test.manager.is_model_loaded(), "{answer:?}");
        assert_eq!(with.test.manager.holding_engine(), None, "{answer:?}");
    }
}

#[test]
fn after_a_failed_run_transcribing_again_goes_through_the_server() {
    let with = without_files();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
    assert!(needs_server(&with.test.dictate(1)));

    // A retry from History loads the model of its settings first
    // (`transcribe_in_chunks`), then runs.
    assert!(with.test.manager.initiate_model_load(&id(ULTRA), false));
    assert_eq!(with.test.dictate(2).unwrap(), SERVER_TEXT);

    assert_eq!(with.remote.loads().len(), 2);
    assert_eq!(with.remote.runs().len(), 2);
    nothing_here(&with.test);
}

#[test]
fn a_model_the_server_alone_holds_counts_as_loaded_at_a_start_only_with_its_files() {
    let with = without_files();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert!(with.test.manager.is_model_loaded());
    // The start asks the server whether it still takes the model.
    assert_eq!(with.test.manager.loaded_for_start(), None);

    // With its files here, the server holding it changes nothing.
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(with.test.manager.loaded_for_start(), Some(id(ULTRA)));
}

#[test]
fn with_its_files_a_model_the_server_fails_is_still_run_here() {
    // Unchanged by models without files: the way back to this computer.
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.server_notices();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

    assert_eq!(with.test.dictate(3).unwrap(), RecordingRuns::TEXT);
    assert_eq!(with.server_notices(), vec![said_so()]);
}

#[test]
fn a_model_the_app_does_not_offer_loads_in_the_server_after_a_start() {
    // A profile chose it in an earlier run; this run's list never named
    // it, since only the flat choice is listed at the start.
    let with = without_files();
    let other = id(OTHER);
    assert!(with
        .test
        .manager
        .model_manager
        .get_model_info(&other)
        .is_none());
    with.link
        .connected(vec![offered("parakeet-tdt-0.6b-v3", false, true)]);

    with.test.manager.load_model(&other).unwrap();

    assert_eq!(with.remote.loads().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    nothing_here(&with.test);
}
