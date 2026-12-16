//! DanyWhere: a dictation's transcription that gives no text after a server
//! got its recording says so in its error
//! (`danywhere_core::sent_recording::RecordingSent`), so that History's line
//! "Sent" names the server for an entry whose transcription failed. The
//! error under it reads as before.

use super::*;
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::sent_recording::RecordingSent;
use danywhere_core::server_dictation::ServerNeededForModel;

/// Parakeet Ultra without files on this computer, held by the server.
fn held_by_the_server_alone() -> WithServer {
    let with = with_server_missing(settings(), &[ULTRA]);
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with
}

fn transcribe_recording(with: &WithServer, seconds: usize) -> anyhow::Result<String> {
    with.test
        .manager
        .transcribe_recording(vec![0.0; seconds * SECOND], &with.test.settings)
        .map(|transcription| transcription.text)
}

#[test]
fn a_run_the_server_got_and_failed_says_it_got_the_recording() {
    for answer in [
        RunError::Failed("the server ran nothing".to_string()),
        RunError::Unreachable {
            reason: "the connection to the server was lost".to_string(),
            sent: true,
        },
    ] {
        let with = held_by_the_server_alone();
        with.remote.answer_run(Err(answer.clone()));

        let error = transcribe_recording(&with, 2).expect_err("no text");

        let (error, server) = RecordingSent::split(error);
        let server = server.expect("the server got it");
        assert!(server.sent, "{answer:?}");
        assert_ne!(server.part, ServerPart::Ran, "{answer:?}");
        // The error under it is the one the dictation's end reads.
        assert_eq!(
            error
                .downcast_ref::<ServerNeededForModel>()
                .map(|needed| needed.model.clone()),
            Some(id(ULTRA)),
            "{answer:?}"
        );
    }
}

#[test]
fn a_run_that_never_reached_the_server_says_nothing_of_it() {
    let with = held_by_the_server_alone();
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "no session with the server".to_string(),
        sent: false,
    }));

    let error = transcribe_recording(&with, 2).expect_err("no text");

    let (error, server) = RecordingSent::split(error);
    assert_eq!(server, None);
    assert!(error.downcast_ref::<ServerNeededForModel>().is_some());
}

#[test]
fn a_transcription_that_gave_a_text_keeps_nothing_for_the_next() {
    let with = held_by_the_server_alone();
    assert_eq!(transcribe_recording(&with, 2).unwrap(), SERVER_TEXT);
    // The next fails before any audio reached the server: what the first
    // sent isn't counted for it.
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "no session with the server".to_string(),
        sent: false,
    }));
    let (_, server) = RecordingSent::split(transcribe_recording(&with, 2).expect_err("no text"));
    assert_eq!(server, None::<StepServer>);
}
