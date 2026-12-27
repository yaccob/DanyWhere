//! The same over a real connection: the app's own client of a Sharplight
//! server talks to the stub on 127.0.0.1, and what counts are the bytes of
//! a recording that arrive there.

use super::*;
use crate::server_client::LinkState;
use crate::sharplight_client::stub::{Answer, Stub};
use crate::sharplight_client::{SharplightClient, SharplightTarget};

/// Where live words are asked for, over a WebSocket, and where a recording
/// is posted to be transcribed.
const AUDIO: &str = "/v1/audio/transcriptions";
const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model"},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;
const CREATED: &str = r#"{"type":"session.created","session":{"language":"de"}}"#;
const FROM_THE_STUB: &str = "vom Server";

/// What became of a dictation's audio.
#[derive(Debug, PartialEq, Eq)]
struct Went {
    /// WebSockets the server was asked for.
    streams: usize,
    /// Bytes of audio that arrived over them.
    streamed: usize,
    /// Recordings posted to it.
    posted: usize,
    /// Samples this computer's own preview heard.
    shown_here: usize,
    /// The text came from the server.
    by_server: bool,
}

/// Bytes of audio the stub got to show words of.
fn streamed(stub: &Stub) -> usize {
    stub.live().iter().map(|live| live.audio.len()).sum()
}

/// One dictation with `model` while a session is open with a server that
/// shows words and transcribes with Parakeet Ultra. `own`: this computer's
/// own preview.
fn dictate(model: &str, own: &RecordingPreview) -> Went {
    let stub = Stub::start();
    assert!(stub.base().starts_with("http://127.0.0.1:"));
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.handle(
        AUDIO,
        Arc::new(|request| {
            if request.method == "POST" {
                Answer::json(200, &format!(r#"{{"text":"{FROM_THE_STUB}"}}"#))
            } else {
                Answer::live(&[(0, CREATED)])
            }
        }),
    );
    let client = SharplightClient::start();
    client.set_target(SharplightTarget::from_settings(&stub.base(), "sl_test_key"));
    assert!(wait_until(|| matches!(
        client.state(),
        LinkState::Connected(_)
    )));
    let preview: Arc<dyn PreviewEngine> = Arc::new(PreviewThroughServer::new(
        Arc::new(client.streams(PREVIEW)),
        Arc::new(client.clone()),
        Arc::new(own.clone()),
    ));
    let server = Arc::new(ServerRecognition::new(
        Arc::new(client.runs()),
        Arc::new(client.clone()),
    ));
    let (test, _fakes) = setup_previewed(
        settings(),
        Some(server),
        Journal::default(),
        &[],
        Some(preview),
    );
    let dictation = dictation(model);
    let manager = &test.manager;

    manager.dictation_begins();
    manager.initiate_model_load(&dictation.selected_model, false);
    manager.dictation_named(1);
    let planned = manager.previews_beside_model(&dictation);
    manager.start_stream(dictation.clone());
    let router = manager.stream_router();
    assert!(wait_until(|| router.previews() || !router.is_open()));
    assert_eq!(router.previews(), planned);
    speak(manager, RECORDED / FRAME);
    // The words' audio reaches the one or the other while the person
    // speaks.
    assert!(!planned || wait_until(|| own.samples() == RECORDED || streamed(&stub) > 0));

    let _runs = manager.runs_of_dictation(1);
    let transcription = manager
        .transcribe_recording(vec![0.25; RECORDED], &dictation)
        .expect("a text");
    let went = Went {
        streams: stub.live().len(),
        streamed: streamed(&stub),
        posted: stub
            .seen_at(AUDIO)
            .iter()
            .filter(|request| request.method == "POST")
            .count(),
        shown_here: own.samples(),
        by_server: transcription.text == FROM_THE_STUB,
    };
    println!("on the wire: {model} {went:?}");
    went
}

const NOTHING_SENT: Went = Went {
    streams: 0,
    streamed: 0,
    posted: 0,
    shown_here: RECORDED,
    by_server: false,
};

#[test]
fn no_byte_of_a_recording_this_computer_transcribes_reaches_the_server() {
    assert_eq!(dictate(CANARY, &RecordingPreview::default()), NOTHING_SENT);
}

#[test]
fn nor_does_one_where_this_computer_shows_no_words() {
    let own = RecordingPreview::default();
    own.make_unavailable(PreviewUnavailable::NoModel);
    assert_eq!(
        dictate(CANARY, &own),
        Went {
            shown_here: 0,
            ..NOTHING_SENT
        }
    );
}

#[test]
fn a_recording_the_server_transcribes_is_shown_there_too() {
    let went = dictate(ULTRA, &RecordingPreview::default());
    assert!(went.streamed > 0, "{went:?}");
    assert_eq!(
        went,
        Went {
            streams: 1,
            streamed: went.streamed,
            posted: 1,
            shown_here: 0,
            by_server: true,
        }
    );
}
