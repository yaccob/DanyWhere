//! The user's 680 a over the wire: a model that lies here and that the
//! server offers too, chosen for this computer. Signed in, let in, the live
//! preview on: no byte of a recording arrives, whichever way it is
//! transcribed and whatever happens around it.

use super::*;
use crate::transcription::job::ChunkControl;
use danywhere_core::model_choice::{on_this_computer, stays_here};

struct Proceed;

impl ChunkControl for Proceed {
    fn proceed(&self) -> bool {
        true
    }
    fn progress(&self, _done: usize, _total: usize) {}
}

/// [`dictation`] with `model` chosen for this computer.
fn for_here(model: &str) -> AppSettings {
    let mut settings = dictation(model);
    settings.selected_model = on_this_computer(&settings.selected_model);
    assert!(stays_here(&settings.selected_model));
    settings
}

#[test]
fn a_dictation_with_it_stays_here_and_shows_its_words_here() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    // The very same model as the server's line goes there.
    assert!(wire.dictate(&dictation(ULTRA)).by_server);
    for _ in 0..2 {
        assert_eq!(wire.dictate(&for_here(ULTRA)), NOTHING_SENT);
    }
    assert!(wire.dictate(&dictation(ULTRA)).by_server, "and back");
}

/// Every other way a recording is transcribed, while the server holds the
/// very model as its line.
#[test]
fn no_way_of_transcribing_with_it_sends_a_byte() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    assert!(wire.dictate(&dictation(ULTRA)).by_server);
    let sent = wire.arrived();
    let manager = &wire.test.manager;
    let here = for_here(ULTRA);
    let held = || assert_eq!(manager.holding_engine(), Some(Engine::Server));

    // A spoken instruction: a second recording of the same dictation.
    held();
    let text = wire.stop(&here).expect("an instruction");
    assert_eq!(text, RecordingRuns::TEXT);
    assert_eq!(wire.arrived(), sent, "instruction");

    // "Transcribe Again" and a file of the person's.
    wire.dictate(&dictation(ULTRA));
    let sent = wire.arrived();
    held();
    let audio = vec![0.25; 3 * RECORDED];
    let again = manager
        .transcribe_recording(audio.clone(), &here)
        .expect("again");
    assert_eq!(again.text, RecordingRuns::TEXT);
    // History names the model, not the stored choice.
    assert_eq!(again.model_id, Some(id(ULTRA)));
    assert_eq!(wire.arrived(), sent, "again");

    wire.dictate(&dictation(ULTRA));
    let sent = wire.arrived();
    held();
    let file = manager
        .transcribe_in_chunks(audio, &here, &Proceed)
        .expect("a file")
        .expect("its text");
    assert_eq!(file.text, RecordingRuns::TEXT);
    assert_eq!(file.model_id, Some(id(ULTRA)));
    assert_eq!(wire.arrived(), sent, "file");
}

/// Has the server hold the model again as soon as a file's runs begin.
struct TakenByServer<'a>(&'a TranscriptionManager);

impl ChunkControl for TakenByServer<'_> {
    fn proceed(&self) -> bool {
        self.0.load_model(&id(ULTRA)).expect("the server takes it");
        assert_eq!(self.0.holding_engine(), Some(Engine::Server));
        true
    }
    fn progress(&self, _done: usize, _total: usize) {}
}

/// The run itself looks at the choice too: a server that takes the engine
/// after the model was brought here gets no piece.
#[test]
fn a_run_for_here_stays_here_whoever_holds_a_model_by_then() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let manager = &wire.test.manager;
    let sent = wire.arrived();
    let audio = vec![0.25; 3 * RECORDED];
    let text = manager.transcribe_in_chunks(audio, &for_here(ULTRA), &TakenByServer(manager));
    assert_eq!(wire.arrived(), sent);
    assert!(text.is_err(), "nothing here holds a model by then");
}

/// The rule for the server's line stays: this computer steps in for it.
/// The other way round nobody does.
#[test]
fn the_server_never_steps_in_for_it() {
    let wire = Wire::open(&RecordingPreview::default(), &[ULTRA]);
    assert!(wire.dictate(&dictation(ULTRA)).by_server);
    let sent = wire.arrived();
    let here = for_here(ULTRA);
    wire.speak(&here);
    let error = wire.stop(&here).expect_err("no model here");
    assert!(
        error
            .downcast_ref::<danywhere_core::server_dictation::ServerNeededForModel>()
            .is_some(),
        "{error}"
    );
    let why = wire.test.manager.why_not_written(&here.selected_model);
    assert_eq!(why.id(), "not_here");
    assert_eq!(wire.arrived(), sent);
}

#[test]
fn a_model_that_does_not_load_here_does_not_go_there() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    assert!(wire.dictate(&dictation(ULTRA)).by_server);
    let sent = wire.arrived();
    for _ in 0..8 {
        wire.test
            .runs
            .answer_load(Err(LoadError::new(Failure::Refused, "broken")));
    }
    let here = for_here(ULTRA);
    wire.speak(&here);
    assert!(wire.stop(&here).is_err());
    assert_eq!(wire.arrived(), sent);
}

/// The profile changes while the person speaks: what the dictation ends with
/// decides, and from then on nothing goes out.
#[test]
fn a_profile_for_this_computer_taken_up_mid_dictation_sends_nothing_more() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let (there, here) = (dictation(ULTRA), for_here(ULTRA));
    wire.speak(&there);
    let manager = &wire.test.manager;
    manager.cancel_stream();
    assert!(wait_until(|| manager
        .active_stream_worker
        .load(Ordering::SeqCst)
        == 0));
    let sent = wire.arrived();
    manager.load_wanted_model_after_current(&here.selected_model, false);
    assert_eq!(wire.stop(&here).expect("a text"), RecordingRuns::TEXT);
    assert_eq!(wire.arrived(), sent);

    // And another dictation takes the engine to the server in between.
    wire.speak(&here);
    manager.load_wanted_model_after_current(&there.selected_model, false);
    manager.wait_for_load();
    assert_eq!(manager.holding_engine(), Some(Engine::Server));
    assert_eq!(wire.stop(&here).expect("a text"), RecordingRuns::TEXT);
    assert_eq!(wire.arrived(), sent);
}

/// The server reads slower than it is written to: what was on its way when
/// the dictation ended arrives after that and is no byte of the next one.
#[test]
fn what_is_still_on_its_way_at_a_dictations_end_is_not_of_the_next_one() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    wire.stub.read_slowly(std::time::Duration::from_millis(5));
    wire.speak(&dictation(ULTRA));
    assert!(wait_until(|| streamed(&wire.stub) > 0));
    wire.test.manager.cancel_stream();
    let sent = wire.arrived();
    assert_eq!(wire.dictate(&for_here(ULTRA)), NOTHING_SENT);
    assert_eq!(wire.arrived(), sent);
}

/// `settings` whose workflow has a step that recognizes speech with `model`
/// for this computer.
fn with_a_step_for_here(settings: &AppSettings, model: &str) -> AppSettings {
    let factory = danywhere_core::settings::testing::MemoryFile::default();
    let factory = danywhere_core::settings::load(&factory);
    let mut workflow = factory.workflow.expect("the factory's workflow");
    let step = workflow["exits"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .flat_map(|exit| exit["steps"].as_array_mut().into_iter().flatten())
        .find(|step| step["do"] == "recognize")
        .expect("a step that recognizes speech");
    step["values"] = serde_json::json!({ "selected_model": on_this_computer(&id(model)) });
    AppSettings {
        workflow: Some(workflow),
        ..settings.clone()
    }
}

/// The profile has the server's line, and one of its ends a step for this
/// computer. Which end it takes shows only when the person ends it: until
/// then nothing goes out, neither for the words nor a piece that is done.
#[test]
fn a_dictation_that_may_end_with_a_step_for_here_sends_nothing_before_its_end() {
    let long = 1_300;
    for chunks in [false, true] {
        let wire = Wire::open(&RecordingPreview::default(), &[]);
        let mut there = dictation(ULTRA);
        there.long_form_chunking = chunks;
        let may_stay = with_a_step_for_here(&there, ULTRA);
        let manager = &wire.test.manager;

        // Without the step the words' audio goes out while it is spoken.
        assert!(wire.dictate(&there).by_server);
        assert!(wire.arrived().0 > 0);

        let (sent, heard) = (wire.arrived(), wire.own.samples());
        assert!(wire.speak(&may_stay), "its words show, here");
        speak(manager, long);
        assert!(wait_until(
            || wire.own.samples() == heard + RECORDED + long * FRAME
        ));
        // A piece that was cut would be on its way by then.
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(wire.arrived(), sent, "spoken, chunks: {chunks}");

        // It ends with that step.
        manager.cancel_stream();
        let ended = for_here(ULTRA);
        assert_eq!(wire.stop(&ended).expect("a text"), RecordingRuns::TEXT);
        assert_eq!(wire.arrived(), sent, "ended here, chunks: {chunks}");

        // Another end of the same workflow is the server's as ever.
        wire.speak(&may_stay);
        manager.cancel_stream();
        assert_eq!(wire.stop(&may_stay).expect("a text"), FROM_THE_STUB);
        assert_eq!(wire.arrived(), (sent.0, sent.1 + 1));
    }
}

/// The server's line was in use, the person takes the one of this computer,
/// and it doesn't load: nothing brings the server's back, so the next
/// dictation says what is wrong and sends nothing.
#[test]
fn a_choice_that_fails_to_load_is_not_followed_by_a_dictation_at_the_server() {
    use danywhere_core::server_model_choice::{put_back, put_in_use};
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let mut settings = dictation(ULTRA);
    danywhere_core::profiles::ensure_profiles(&mut settings);
    assert!(wire.dictate(&settings).by_server);
    let sent = wire.arrived();
    for _ in 0..8 {
        wire.test
            .runs
            .answer_load(Err(LoadError::new(Failure::Refused, "broken")));
    }
    // As the app takes a choice (`commands::models::switch_active_model`).
    let here = on_this_computer(&id(ULTRA));
    let replaced = put_in_use(&mut settings, &here, true);
    assert!(wire.test.manager.load_model(&here).is_err());
    put_back(&mut settings, &replaced);
    wire.speak(&settings);
    assert!(
        wire.stop(&settings).is_err(),
        "the error there is without a server"
    );
    assert_eq!(wire.arrived(), sent);
    assert_eq!(settings.selected_model, here);
}

/// A model the helper holds because the server was away is taken over as it
/// is: no dictation waits for a second load of the same file.
#[test]
fn a_model_already_held_here_is_not_loaded_again() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    wire.disconnect();
    wire.dictate(&dictation(ULTRA));
    let loads = wire.test.runs.loads().len();
    assert_eq!(wire.dictate(&for_here(ULTRA)), NOTHING_SENT);
    assert_eq!(wire.test.runs.loads().len(), loads);
    // The server back takes nothing from it.
    wire.connect(MODELS);
    wire.test.manager.server_session_opened();
    wire.test.manager.give_back_to_server();
    assert_eq!(wire.dictate(&for_here(ULTRA)), NOTHING_SENT);
}

mod sequences;

mod many_ways;

mod who_hears;
