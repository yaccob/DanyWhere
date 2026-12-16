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

/// The server got a run of `transcribe` and failed it: the error says it
/// got the recording, and the error under it is the one the caller reads.
fn a_failed_run_says_the_server_got_it(
    transcribe: impl Fn(
        &WithServer,
    ) -> anyhow::Result<danywhere_core::transcription_result::Transcription>,
) {
    let with = held_by_the_server_alone();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

    let Err(error) = transcribe(&with) else {
        panic!("no text");
    };

    let (error, server) = RecordingSent::split(error);
    let server = server.expect("the server got it");
    assert!(server.sent);
    assert_ne!(server.part, ServerPart::Ran);
    assert!(error.downcast_ref::<ServerNeededForModel>().is_some());
}

/// A spoken instruction's text section, as `dictation_flow::instruction`
/// transcribes it.
#[test]
fn a_text_section_the_server_got_and_failed_says_it_got_the_recording() {
    a_failed_run_says_the_server_got_it(|with| {
        with.test
            .manager
            .transcribe_text_section(vec![0.0; 2 * SECOND], &with.test.settings)
    });
}

/// A spoken instruction's audio, or the redo for another application's
/// profile (`profile_redo`).
#[test]
fn a_batch_the_server_got_and_failed_says_it_got_the_recording() {
    a_failed_run_says_the_server_got_it(|with| {
        with.test
            .manager
            .transcribe_batch(vec![0.0; 2 * SECOND], &with.test.settings)
    });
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

/// The pieces a recording's live decode sends while it runs go out from the
/// stream's own thread, and the piece left at its end too: what the server
/// got there counts for the dictation as what it got from the dictation's
/// own thread does, without a preview in the server.
#[test]
fn a_piece_the_server_got_while_recording_says_it_got_the_recording() {
    use danywhere_core::audio_stream::LiveFrames;
    let with = held_by_the_server_alone();
    assert!(
        with.test.settings.long_form_chunking,
        "a chunked live decode"
    );
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
    with.test.manager.start_stream(with.test.settings.clone());
    let router = with.test.manager.stream_router();
    let frames = 2 * SECOND / 512;
    for _ in 0..frames {
        router.feed(&[0.25; 512]);
    }

    let Err(error) = with
        .test
        .manager
        .transcribe_recording(vec![0.25; frames * 512], &with.test.settings)
    else {
        panic!("no text");
    };

    let (_, server) = RecordingSent::split(error);
    let server = server.expect("the server got it");
    assert!(server.sent);
    assert_ne!(server.part, ServerPart::Ran);
}

/// A recording cut for its text pieces ends its live decode unused
/// (`transcribe_parts`): what a server got while it was spoken, its preview
/// there, still counts for the parts' error, although none of the parts'
/// own runs reached it.
#[test]
fn parts_whose_preview_ran_in_the_server_say_it_got_the_recording() {
    use danywhere_core::live_preview::testing::RecordingPreview;
    use danywhere_core::settings::OverlayStyle;
    let mut settings = settings();
    settings.overlay_style = OverlayStyle::Live;
    settings.live_preview_beside_model = true;
    let mut with = with_server_missing(settings.clone(), &[ULTRA]);
    with.server_is_there();
    let preview = RecordingPreview::default();
    preview.run_in_a_server();
    with.test.manager.host.preview = Some(Arc::new(preview.clone()));
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    for _ in 0..2 {
        with.remote.answer_run(Err(RunError::Unreachable {
            reason: "no session".to_string(),
            sent: false,
        }));
    }
    with.test.manager.start_stream(settings.clone());
    assert!(wait_until(|| preview.languages().len() == 1));
    let router = with.test.manager.stream_router();
    for _ in 0..4 {
        danywhere_core::audio_stream::LiveFrames::feed(router.as_ref(), &vec![0.0; SECOND / 2]);
    }

    let Err(error) = with
        .test
        .manager
        .transcribe_parts(vec![vec![0.25; SECOND], vec![0.25; SECOND]], &settings)
    else {
        panic!("no text");
    };

    let (_, server) = RecordingSent::split(error);
    let server = server.expect("the server got it");
    assert!(server.sent);
}
