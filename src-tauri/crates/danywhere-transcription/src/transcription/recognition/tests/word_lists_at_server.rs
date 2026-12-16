//! DanyWhere: the word lists of a dictation that a Sharplight server writes,
//! through everything between the settings and the server: the manager, the
//! link to the server and the request a server gets, read there. Each part
//! had its own test and the word lists still got lost between two of them:
//! the link sent a run's word lists, and the manager gave its runs on a
//! server none (seen in the installed app on 2026-12-16).

use super::*;
use crate::sharplight_client::stub::{Answer, Request, Stub};
use crate::sharplight_client::{Rhythm, SharplightClient, SharplightTarget};
use danywhere_core::server_choice::ChosenServer;
use danywhere_core::speech_server::ServerLink;
use danywhere_core::word_list_check::candidates;

const TRANSCRIPTIONS: &str = "/v1/audio/transcriptions";

/// What the server writes: a name of the word list almost as it stands
/// there, which the check of the names would ask about.
const WRITTEN: &str = "Herr Okonkvo kommt morgen.";

struct AtServer {
    test: Setup,
    stub: Stub,
    _client: SharplightClient,
    _dir: tempfile::TempDir,
}

/// German dictations with the user's word list and the model whose id begins
/// with `prefix`, which a Sharplight server holds.
fn at_a_sharplight_server(prefix: &str) -> AtServer {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"whisper-large-v3-turbo"},{"id":"parakeet-ultra"}]}"#,
        )],
    );
    stub.answer(
        TRANSCRIPTIONS,
        vec![Answer::json(
            200,
            &format!(r#"{{"text":"{WRITTEN}","language":"de"}}"#),
        )],
    );
    let dir = tempfile::tempdir().unwrap();
    let client = SharplightClient::start_keeping_with(
        Rhythm::APP.faster(5),
        &dir.path().join("sharplight-offer.json"),
    );
    client.set_target(SharplightTarget::from_settings(&stub.base(), "sl_test_key"));
    assert!(wait_until(|| client.offer().is_some()), "connected");
    let chosen = ChosenServer::new(vec![(
        Arc::new(client.runs()) as Arc<dyn RunEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
    )]);
    let (test, _) = setup_on_missing(
        settings_with_words(prefix),
        Some(Arc::new(chosen.recognition())),
        Journal::default(),
        &[],
    );
    test.manager.load_model(&id(prefix)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
    AtServer {
        test,
        stub,
        _client: client,
        _dir: dir,
    }
}

impl AtServer {
    /// The one request the server got with audio.
    fn the_request(&self) -> Request {
        let mut sent = self.stub.seen_at(TRANSCRIPTIONS);
        assert_eq!(sent.len(), 1, "one request");
        sent.remove(0)
    }
}

#[test]
fn a_dictation_whisper_writes_at_a_sharplight_server_carries_the_word_list() {
    let at = at_a_sharplight_server(TURBO);

    let heard = at
        .test
        .manager
        .transcribe_batch(vec![0.0; 2 * SECOND], &at.test.settings)
        .unwrap();

    let request = at.the_request();
    assert_eq!(
        request.field("model").as_deref(),
        Some("whisper-large-v3-turbo")
    );
    assert_eq!(request.field("prompt").as_deref(), Some("Okonkwo, Brehmer"));
    assert_eq!(request.field("language").as_deref(), Some("de"));
    // As after Whisper on this computer: the model had the names, so the
    // post-processing gets no second hint and no check is asked.
    assert_eq!(heard.text, WRITTEN);
    assert!(heard.takes_vocabulary);
    assert_eq!(
        candidates(&at.test.settings, &heard.text, heard.takes_vocabulary),
        vec![]
    );
}

#[test]
fn the_word_list_goes_along_with_a_recording_sent_while_it_is_spoken() {
    let at = at_a_sharplight_server(TURBO);
    let mut session = at
        .test
        .manager
        .begin_live_decode(&id(TURBO), at.test.settings.clone(), true)
        .expect("a live decode");
    session.feed(vec![0.0; 2 * SECOND]);
    assert!(
        wait_until(|| at.stub.arrived() >= 2 * 2 * SECOND),
        "the audio is there before the recording ends"
    );

    let heard = session
        .finish(2 * SECOND)
        .expect("no cancel")
        .expect("a live result");

    assert_eq!(heard.text, WRITTEN);
    assert_eq!(
        at.the_request().field("prompt").as_deref(),
        Some("Okonkwo, Brehmer")
    );
}

#[test]
fn parakeet_at_the_same_server_gets_no_word_list_and_its_names_are_checked() {
    let at = at_a_sharplight_server(ULTRA);

    let heard = at
        .test
        .manager
        .transcribe_batch(vec![0.0; 2 * SECOND], &at.test.settings)
        .unwrap();

    let request = at.the_request();
    assert_eq!(request.field("model").as_deref(), Some("parakeet-ultra"));
    assert_eq!(request.field("prompt"), None);
    assert!(!heard.takes_vocabulary);
    assert_eq!(
        candidates(&at.test.settings, &heard.text, heard.takes_vocabulary).len(),
        1,
        "the name that is almost right"
    );
}
