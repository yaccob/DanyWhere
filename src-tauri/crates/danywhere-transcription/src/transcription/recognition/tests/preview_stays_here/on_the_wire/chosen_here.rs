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

impl Wire {
    /// Bytes of audio and recordings that arrived so far.
    fn arrived(&self) -> (usize, usize) {
        (streamed(&self.stub), posted(&self.stub))
    }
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
