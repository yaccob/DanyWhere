//! The same over a real connection: the app's own client of a Sharplight
//! server talks to the stub on 127.0.0.1, and what counts are the bytes of
//! a recording that arrive there.

use std::sync::atomic::Ordering;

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

/// Recordings the stub was posted.
fn posted(stub: &Stub) -> usize {
    let seen = stub.seen_at(AUDIO);
    seen.iter()
        .filter(|request| request.method == "POST")
        .count()
}

/// The app's client of the stub, and a manager that asks it.
struct Wire {
    stub: Stub,
    client: SharplightClient,
    own: RecordingPreview,
    test: Setup,
    sessions: std::cell::Cell<u64>,
}

impl Wire {
    /// Signed in and let in: a session is open with a server that shows
    /// words and transcribes with Parakeet Ultra. `own`: this computer's own
    /// preview; `missing`: the models without files here.
    fn open(own: &RecordingPreview, missing: &[&str]) -> Self {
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
        let test = manager_of(&client, own, missing);
        let wire = Self {
            stub,
            client,
            own: own.clone(),
            test,
            sessions: std::cell::Cell::new(0),
        };
        wire.connect(MODELS);
        wire
    }

    fn connected(&self) -> bool {
        matches!(self.client.state(), LinkState::Connected(_))
    }

    /// The link opens anew, to a server that lists `models`.
    fn connect(&self, models: &str) {
        self.disconnect();
        self.stub
            .answer("/v1/models", vec![Answer::json(200, models)]);
        self.client.set_target(SharplightTarget::from_settings(
            &self.stub.base(),
            "sl_test_key",
        ));
        assert!(wait_until(|| self.connected()));
    }

    fn disconnect(&self) {
        self.client.set_target(None);
        assert!(wait_until(|| !self.connected()));
    }

    /// Bytes of audio and recordings that went out so far, counted once every
    /// stream to the server is over. A recording's end here is no end there:
    /// what was written into the connection before may still be on its way,
    /// and only the connection's end says that all of it arrived.
    fn arrived(&self) -> (usize, usize) {
        assert!(
            wait_until(|| self.stub.live().iter().all(|live| live.over)),
            "a stream to the server goes on"
        );
        (streamed(&self.stub), posted(&self.stub))
    }

    /// The dictation begins and is spoken, as the app does it; whether its
    /// words were to show beside its model.
    fn speak(&self, dictation: &AppSettings) -> bool {
        let manager = &self.test.manager;
        // The stream of the one before ends a moment after its text.
        assert!(wait_until(|| manager
            .active_stream_worker
            .load(Ordering::SeqCst)
            == 0));
        self.sessions.set(self.sessions.get() + 1);
        manager.dictation_begins();
        manager.initiate_model_load(&dictation.selected_model, false);
        manager.dictation_named(self.sessions.get());
        let planned = manager.previews_beside_model(dictation);
        manager.start_stream(dictation.clone());
        let router = manager.stream_router();
        assert!(wait_until(|| router.previews() || !router.is_open()));
        assert_eq!(router.previews(), planned);
        speak(manager, RECORDED / FRAME);
        planned
    }

    /// The end of the dictation begun last, with `dictation`'s model.
    fn stop(&self, dictation: &AppSettings) -> anyhow::Result<String> {
        let manager = &self.test.manager;
        let _runs = manager.runs_of_dictation(self.sessions.get());
        manager
            .transcribe_recording(vec![0.25; RECORDED], dictation)
            .map(|transcription| transcription.text)
    }

    /// One dictation with `settings`.
    fn dictate(&self, settings: &AppSettings) -> Went {
        let before = self.arrived();
        let (streams, shown) = (self.stub.live().len(), self.own.samples());
        let planned = self.speak(settings);
        // The words' audio reaches the one or the other while the person
        // speaks.
        assert!(
            !planned
                || wait_until(
                    || self.own.samples() == shown + RECORDED || streamed(&self.stub) > before.0
                )
        );
        let text = self.stop(settings).expect("a text");
        let after = self.arrived();
        let went = Went {
            streams: self.stub.live().len() - streams,
            streamed: after.0 - before.0,
            posted: after.1 - before.1,
            shown_here: self.own.samples() - shown,
            by_server: text == FROM_THE_STUB,
        };
        println!("on the wire: {} {went:?}", settings.selected_model);
        went
    }
}

/// A manager with every model's files here but `missing`, over `client`.
fn manager_of(client: &SharplightClient, own: &RecordingPreview, missing: &[&str]) -> Setup {
    let preview: Arc<dyn PreviewEngine> = Arc::new(PreviewThroughServer::new(
        Arc::new(client.streams(PREVIEW)),
        Arc::new(client.clone()),
        Arc::new(own.clone()),
    ));
    let server = Arc::new(ServerRecognition::new(
        Arc::new(client.runs()),
        Arc::new(client.clone()),
    ));
    setup_previewed(
        settings(),
        Some(server),
        Journal::default(),
        missing,
        Some(preview),
    )
    .0
}

/// One dictation with `model` while a session is open.
fn dictate(model: &str, own: &RecordingPreview) -> Went {
    Wire::open(own, &[]).dictate(&dictation(model))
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

// The model that lies here and that the server offers too, chosen for this
// computer (`danywhere_core::model_choice`).
mod chosen_here;
