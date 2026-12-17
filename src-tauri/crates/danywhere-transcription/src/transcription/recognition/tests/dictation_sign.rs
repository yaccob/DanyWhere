//! The overlay's sign belongs to one dictation (`danywhere_core::server_sign`):
//! who holds the model as that dictation's sign asks it
//! (`TranscriptionManager::dictation_holder`), and what of its own audio went
//! to a server (`TranscriptionManager::audio_sent`). A server that comes back
//! while a dictation is under way is the next dictation's; a run of another
//! dictation's, or of History's, marks nothing for the one under way.

use super::*;
use danywhere_core::server_sign::Holder;
use danywhere_core::speech_server::ServerDown;

/// This computer holds `model`.
fn here(model: &str) -> Holder {
    Holder::Here {
        model_id: id(model),
    }
}

/// Transcribes `seconds` of audio as a run of the dictation `session`, as
/// the dictation's end does.
fn dictate_as(test: &Setup, session: u64, seconds: usize) -> anyhow::Result<String> {
    let _runs = test.manager.runs_of_dictation(session);
    test.manager
        .transcribe(vec![0.0; seconds * SECOND], &test.settings)
}

/// The dictation `session` starts, as the app starts one: what was sent
/// ends before its load, and it is named once its recording session began.
/// Returns whether its start began a load.
fn start(test: &Setup, session: u64) -> bool {
    test.manager.dictation_begins();
    let started = test.manager.initiate_model_load(&id(ULTRA), false);
    test.manager.dictation_named(session);
    started
}

/// A server that held Parakeet Ultra and wasn't reached any more: this
/// computer took the model back.
fn taken_back() -> WithServer {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.link.down_for(ServerDown::Unreachable);
    with.test.manager.server_away();
    assert!(wait_until(|| with.test.manager.holder() == here(ULTRA)));
    with
}

/// The server comes back, and the model is marked to go back to it at its
/// next use.
fn server_comes_back(with: &WithServer) {
    with.server_is_there();
    with.test.manager.server_reached_again();
    assert!(
        wait_until(|| with.test.manager.holder() == Holder::Loading),
        "the model goes back to the server at its next use"
    );
}

/// The dictation that started without the server goes on here, and the
/// next one starts with the model on its way to the server.
fn the_dictation_stays_here_and_the_next_goes_to_the_server(with: &WithServer, session: u64) {
    let manager = &with.test.manager;
    assert_eq!(manager.dictation_holder(), here(ULTRA), "until it stops");
    assert_eq!(
        dictate_as(&with.test, session, 2).unwrap(),
        RecordingRuns::TEXT
    );
    assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
    assert_eq!(manager.audio_sent(), None);
    assert_eq!(manager.dictation_holder(), here(ULTRA), "after it stopped");

    // The next dictation's load takes the model to the server, which its
    // sign says from its start on.
    manager.dictation_begins();
    assert_eq!(manager.dictation_holder(), Holder::Loading);
    assert!(manager.initiate_model_load(&id(ULTRA), false));
    manager.dictation_named(session + 1);
    assert!(wait_until(|| matches!(
        manager.dictation_holder(),
        Holder::Server { .. }
    )));
}

#[test]
fn a_server_back_after_the_dictations_load_is_the_next_dictations() {
    let with = taken_back();
    assert!(!start(&with.test, 1), "the model is here already");

    server_comes_back(&with);

    the_dictation_stays_here_and_the_next_goes_to_the_server(&with, 1);
}

#[test]
fn a_server_back_during_the_dictations_load_is_the_next_dictations() {
    // The server isn't reached when the dictation starts: its load goes to
    // this computer, and the server comes back while it loads.
    let with = with_server();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));
    let link = with.link.clone();
    let manager = with.test.manager.clone();
    *lock(&with.test.helper.during_load) = Some(Box::new(move || {
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        manager.server_reached_again();
    }));

    with.surface.take();
    assert!(start(&with.test, 1));
    // The model is marked to go back once the load is done, and the tray
    // and the sign look again then: the look waits for the load's turn,
    // in which the load names the model it loaded
    // (`a_server_back_right_after_the_helpers_load_takes_the_model_at_its_next_use`).
    assert!(wait_until(|| with.surface.take().contains(
        &danywhere_core::surface::testing::SurfaceCall::RefreshTray
    )));
    assert_eq!(with.test.manager.holder(), Holder::Loading);
    // The load's thread may still be finishing it: until then a dictation's
    // sign says `Loading` for the load under way.
    assert!(
        wait_until(|| !*lock(&with.test.manager.is_loading)),
        "the dictation's load is done"
    );
    assert_eq!(with.test.manager.holder(), Holder::Loading, "marked");
    *lock(&with.test.helper.during_load) = None;

    the_dictation_stays_here_and_the_next_goes_to_the_server(&with, 1);
}

/// The look that the server is reached again falls into the moment
/// between the helper's load and the end of `load_model`, which the gate
/// `after_load` holds open: the model loaded here reads as loaded then, so
/// the look marks it to go back to the server.
#[test]
fn a_server_back_right_after_the_helpers_load_takes_the_model_at_its_next_use() {
    let with = with_server();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));
    let link = with.link.clone();
    let manager = with.test.manager.clone();
    let looked = Arc::new(Mutex::new(None));
    let seen = looked.clone();
    *lock(&with.test.manager.sharplight.after_load) = Some(Box::new(move || {
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        // The look itself, on this thread, so that it ends before the load
        // does.
        manager.give_back_to_server();
        *lock(&seen) = Some(
            manager
                .reload_model_on_next_use
                .load(std::sync::atomic::Ordering::Acquire),
        );
    }));

    with.test.manager.load_model(&id(ULTRA)).unwrap();
    *lock(&with.test.manager.sharplight.after_load) = None;

    assert_eq!(*lock(&looked), Some(true), "marked by the look");
    assert_eq!(with.test.manager.holder(), Holder::Loading);
    // The next dictation's load takes the model to the server.
    let manager = &with.test.manager;
    manager.dictation_begins();
    assert!(manager.initiate_model_load(&id(ULTRA), false));
    assert!(wait_until(|| matches!(
        manager.holder(),
        Holder::Server { .. }
    )));
}

#[test]
fn a_server_back_during_the_dictations_run_is_the_next_dictations() {
    let with = taken_back();
    assert!(!start(&with.test, 1));
    let link = with.link.clone();
    let manager = with.test.manager.clone();
    *lock(&with.test.helper.during_run) = Some(Box::new(move || {
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        manager.server_reached_again();
    }));

    assert_eq!(dictate_as(&with.test, 1, 2).unwrap(), RecordingRuns::TEXT);
    *lock(&with.test.helper.during_run) = None;
    assert!(wait_until(|| with.test.manager.holder() == Holder::Loading));

    let manager = &with.test.manager;
    assert_eq!(manager.dictation_holder(), here(ULTRA), "after it stopped");
    assert_eq!(manager.audio_sent(), None);
    assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
    manager.dictation_begins();
    assert_eq!(manager.dictation_holder(), Holder::Loading, "the next one");
}

#[test]
fn a_server_back_after_the_dictation_stopped_is_the_next_dictations() {
    let with = taken_back();
    assert!(!start(&with.test, 1));
    assert_eq!(dictate_as(&with.test, 1, 2).unwrap(), RecordingRuns::TEXT);

    server_comes_back(&with);

    let manager = &with.test.manager;
    assert_eq!(manager.dictation_holder(), here(ULTRA));
    manager.dictation_begins();
    assert_eq!(manager.dictation_holder(), Holder::Loading, "the next one");
}

/// The dictation's profile changes at its end, and its load there takes
/// the model to the server after all: the sign follows the load, and says
/// the server before the dictation's audio reaches it.
#[test]
fn a_load_at_the_dictations_end_that_goes_to_the_server_shows_the_server_before_the_audio() {
    let with = taken_back();
    assert!(!start(&with.test, 1));
    server_comes_back(&with);
    assert_eq!(with.test.manager.dictation_holder(), here(ULTRA));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_in_run = seen.clone();
    let manager = with.test.manager.clone();
    *lock(&with.engine.during_run) = Some(Box::new(move || {
        lock(&seen_in_run).push(manager.dictation_holder());
    }));
    // As the dictation's end does (`load_wanted_model_after_current`).
    with.test
        .manager
        .load_wanted_model_after_current(&id(ULTRA), false);
    assert_ne!(
        with.test.manager.dictation_holder(),
        here(ULTRA),
        "the load under way is the dictation's"
    );

    assert_eq!(dictate_as(&with.test, 1, 2).unwrap(), SERVER_TEXT);

    let seen = lock(&seen).clone();
    assert!(
        matches!(seen.as_slice(), [Holder::Server { .. }]),
        "when the audio reached the server: {seen:?}"
    );
    assert_eq!(
        with.test.manager.audio_sent().and_then(|sent| sent.name),
        Some(SERVER_NAME.to_string())
    );
}

/// "Transcribe Again" from History runs on the server while a dictation
/// records: its audio is History's, not the dictation's.
#[test]
fn a_history_run_on_the_server_marks_nothing_for_the_dictation_under_way() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    start(&with.test, 1);

    // History's "Transcribe Again", on both ways a recording is run.
    assert_eq!(
        manager
            .transcribe(vec![0.0; 2 * SECOND], &with.test.settings)
            .unwrap(),
        SERVER_TEXT
    );
    assert_eq!(
        manager
            .transcribe_batch(vec![0.0; 2 * SECOND], &with.test.settings)
            .unwrap()
            .text,
        SERVER_TEXT
    );

    assert_eq!(with.remote.runs().len(), 2);
    assert_eq!(manager.audio_sent(), None);
}

/// A dictation transcribed here is transcribed again for the profile of the
/// application it goes into, whose model a server runs: its audio went out,
/// at its own end and when it is inserted again later.
#[test]
fn a_redo_of_the_dictation_on_the_server_marks_its_audio_as_sent() {
    for at_its_end in [true, false] {
        let with = with_server();
        with.server_is_there();
        let manager = &with.test.manager;
        manager.load_model(&id(ULTRA)).unwrap();
        start(&with.test, 1);

        let _runs = if at_its_end {
            Some(manager.runs_of_dictation(1))
        } else {
            manager.runs_of_redone(Some(1))
        };
        manager
            .transcribe_batch(vec![0.0; 2 * SECOND], &with.test.settings)
            .unwrap();

        assert_eq!(with.remote.runs().len(), 1);
        assert!(manager.audio_sent().is_some(), "at its end: {at_its_end}");
    }
}

/// The dictation on the server began first; its run ends after the next
/// one, which this computer transcribes, began: nothing of it is the next
/// one's.
#[test]
fn a_run_of_an_earlier_dictation_on_the_server_marks_nothing_for_the_next_one_here() {
    let with = with_server();
    with.server_is_there();
    let manager = with.test.manager.clone();
    manager.load_model(&id(ULTRA)).unwrap();
    start(&with.test, 1);
    let next = manager.clone();
    *lock(&with.engine.during_run) = Some(Box::new(move || {
        // The next dictation starts while the server runs this one.
        next.dictation_begins();
        next.dictation_named(2);
    }));

    assert_eq!(dictate_as(&with.test, 1, 2).unwrap(), SERVER_TEXT);
    *lock(&with.engine.during_run) = None;

    assert_eq!(
        manager.audio_sent(),
        None,
        "the second dictation sent nothing"
    );
    // The server is away now: the second dictation is this computer's.
    with.link.down_for(ServerDown::Unreachable);
    manager.server_away();
    assert!(wait_until(|| manager.dictation_holder() == here(ULTRA)));
    assert_eq!(dictate_as(&with.test, 2, 2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(manager.audio_sent(), None);
}

/// The dictation here began first; the next one goes to the server, which
/// came back meanwhile: the earlier one's run here ends after the next one
/// began, and the next one's sign and what it sent are its own.
#[test]
fn a_run_of_an_earlier_dictation_here_leaves_the_next_ones_server_alone() {
    let with = taken_back();
    let manager = with.test.manager.clone();
    assert!(!start(&with.test, 1));
    server_comes_back(&with);
    assert_eq!(manager.dictation_holder(), here(ULTRA));
    let next = manager.clone();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_in_run = seen.clone();
    *lock(&with.test.helper.during_run) = Some(Box::new(move || {
        // The next dictation starts while this computer runs the first.
        next.dictation_begins();
        lock(&seen_in_run).push(next.dictation_holder());
    }));

    assert_eq!(dictate_as(&with.test, 1, 2).unwrap(), RecordingRuns::TEXT);
    *lock(&with.test.helper.during_run) = None;

    assert_eq!(lock(&seen).clone(), vec![Holder::Loading]);
    // The second dictation's start loads the model in the server.
    assert!(manager.initiate_model_load(&id(ULTRA), false));
    manager.dictation_named(2);
    assert!(wait_until(|| matches!(
        manager.dictation_holder(),
        Holder::Server { .. }
    )));
    assert_eq!(manager.audio_sent(), None, "nothing went out yet");
    assert_eq!(dictate_as(&with.test, 2, 2).unwrap(), SERVER_TEXT);
    assert_eq!(
        manager.audio_sent().and_then(|sent| sent.name),
        Some(SERVER_NAME.to_string())
    );
}

/// "Paste Last Transcript" while the next dictation runs: the redo of the
/// last dictation for the application it goes into runs on the server. Its
/// audio is the entry's dictation's, not the running one's, whose sign
/// says nothing of it; nor is the audio of a redo whose dictation isn't
/// known any dictation's.
#[test]
fn a_redo_of_the_last_dictation_beside_the_next_one_marks_nothing_for_that_one() {
    for redone in [Some(1), None] {
        let with = with_server();
        with.server_is_there();
        let manager = &with.test.manager;
        manager.load_model(&id(ULTRA)).unwrap();
        start(&with.test, 1);
        // The next dictation begins; nothing of it goes out.
        manager.dictation_begins();
        manager.dictation_named(2);

        let runs = manager.runs_of_redone(redone);
        manager
            .transcribe_batch(vec![0.0; 2 * SECOND], &with.test.settings)
            .unwrap();
        drop(runs);

        assert_eq!(with.remote.runs().len(), 1, "redone: {redone:?}");
        assert_eq!(manager.audio_sent(), None, "redone: {redone:?}");
    }
}
