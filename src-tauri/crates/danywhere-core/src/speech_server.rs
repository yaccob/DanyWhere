//! DanyWhere: a DanyWhere server as the app uses it. With a server's address
//! in the settings (`server_address`, the Debug page; empty as it comes) the
//! app holds a session with it ([`crate::server_protocol`]) and lets it do
//! what it offers: show a recording's words, and write its text.
//!
//! This module holds what is decided about that:
//!
//! - **Nothing set is nothing changed.** Without a session ([`ServerLink`])
//!   every question here gets the answer it had before there were servers.
//! - **The way back goes one way only:** from the server to this computer,
//!   never the other way round. A server that can't begin a recording's
//!   preview leaves it to this computer's own ([`PreviewThroughServer`]).
//! - **Nothing comes back in the middle of a stream.** A preview the server
//!   began and then lost keeps the words it has shown; the recording's text
//!   doesn't depend on them.

use std::sync::{Arc, Mutex, PoisonError};

use crate::live_preview::{
    PreviewEngine, PreviewSink, PreviewStream, PreviewText, PreviewUnavailable, PREVIEW_MODEL_ID,
};
use crate::recognition::RunEngine;
use crate::server_protocol::OfferedModel;
use crate::speech_engine::{SpeechEngine, SpeechStream, StreamRequest};

/// What the app knows of the server it holds a session with.
pub trait ServerLink: Send + Sync {
    /// Whether the settings name a server at all, reached or not.
    fn wanted(&self) -> bool;

    /// The models the server offers, while a session with it is open;
    /// `None` while none is: no server is set, it isn't reached yet, it
    /// refused the app, or the connection is gone. Cheap: every dictation's
    /// start asks.
    fn offer(&self) -> Option<Vec<OfferedModel>>;

    /// The server's name, as its operator set it, while a session with it
    /// is open; `None` while none is. History keeps it with what the server
    /// computed.
    fn name(&self) -> Option<String>;
}

/// The preview's model as a server offers it: by its id in the catalog.
pub fn preview_model() -> Option<&'static str> {
    crate::catalog::catalog_id(PREVIEW_MODEL_ID)
}

/// Whether the server behind `link` shows the words of a recording with
/// `model` now.
pub fn offers_live(link: &dyn ServerLink, model: &str) -> bool {
    link.offer().is_some_and(|offer| {
        offer
            .iter()
            .any(|offered| offered.id == model && offered.live)
    })
}

/// Whether the server behind `link` writes the text of a recording with
/// `model` now.
pub fn offers_whole(link: &dyn ServerLink, model: &str) -> bool {
    link.offer().is_some_and(|offer| {
        offer
            .iter()
            .any(|offered| offered.id == model && offered.whole)
    })
}

/// A server's recognition of whole recordings: its engine, and what says
/// whether it takes a model. The server holds its models itself, so a model
/// it takes is loaded nowhere on this computer until the server fails it:
/// then this computer loads the model and runs the same audio
/// (`danywhere_transcription::transcription`), and a notice says so.
pub struct ServerRecognition {
    engine: Arc<dyn RunEngine>,
    link: Arc<dyn ServerLink>,
}

impl ServerRecognition {
    /// The recognition that runs its recordings in `engine`, on the server
    /// behind `link`.
    pub fn new(engine: Arc<dyn RunEngine>, link: Arc<dyn ServerLink>) -> Self {
        Self { engine, link }
    }

    /// The engine itself, for the transcription to load and run with.
    pub fn engine(&self) -> &dyn RunEngine {
        self.engine.as_ref()
    }

    /// Whether the settings name a server at all. Without one nothing here
    /// is asked, and nothing changes.
    pub fn wanted(&self) -> bool {
        self.link.wanted()
    }

    /// Whether a session with the server is open now.
    pub fn reachable(&self) -> bool {
        self.link.offer().is_some()
    }

    /// The server's name while a session with it is open
    /// ([`ServerLink::name`]).
    pub fn name(&self) -> Option<String> {
        self.link.name()
    }

    /// Whether the server takes the catalog's model `catalog_id` now: a
    /// session is open and it offers the model for whole recordings. A model
    /// that isn't the catalog's (`None`) is no server's. Cheap, and it
    /// starts nothing.
    pub fn takes(&self, catalog_id: Option<&str>) -> bool {
        catalog_id.is_some_and(|model| offers_whole(self.link.as_ref(), model))
    }
}

/// A recording's preview from a server where it offers the preview's model,
/// and from this computer's own preview everywhere else.
pub struct PreviewThroughServer {
    /// The server's streams (`danywhere_transcription::server_client`).
    server: Arc<dyn SpeechEngine>,
    link: Arc<dyn ServerLink>,
    /// This computer's own preview, which needs its helper, its model and
    /// their preparation here.
    own: Arc<dyn PreviewEngine>,
}

impl PreviewThroughServer {
    /// The preview that asks the server behind `link` first, whose streams
    /// `server` begins, and `own` wherever the server doesn't show words.
    pub fn new(
        server: Arc<dyn SpeechEngine>,
        link: Arc<dyn ServerLink>,
        own: Arc<dyn PreviewEngine>,
    ) -> Self {
        Self { server, link, own }
    }

    /// Whether the server shows a recording's words now.
    fn through_server(&self) -> bool {
        preview_model().is_some_and(|model| offers_live(self.link.as_ref(), model))
    }
}

impl PreviewEngine for PreviewThroughServer {
    fn ready(&self) -> Result<(), PreviewUnavailable> {
        if self.through_server() {
            // Nothing of this computer's is needed: no helper, no model.
            return Ok(());
        }
        self.own.ready()
    }

    fn begin(&self, language: Option<&str>, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        if !self.through_server() {
            return self.own.begin(language, text);
        }
        // Shared, so that this computer's preview gets the text's way out
        // when the server begins nothing after all (its connection went
        // between the question and the stream).
        let text = Arc::new(Mutex::new(text));
        if let Some(stream) = begin_in_server(self.server.as_ref(), language, Arc::clone(&text)) {
            log::info!("Live preview: the DanyWhere server shows this dictation's words");
            return Some(stream);
        }
        log::info!(
            "Live preview: the DanyWhere server began no stream; this computer's preview is asked"
        );
        self.own.begin(
            language,
            Box::new(move |committed, tentative| {
                let text = text.lock().unwrap_or_else(PoisonError::into_inner);
                text(committed, tentative);
            }),
        )
    }

    fn rewarm(&self) {
        self.own.rewarm();
    }

    fn unload(&self) {
        self.own.unload();
    }
}

/// One recording's preview in a server's stream.
struct ServerPreviewStream(Box<dyn SpeechStream>);

impl PreviewStream for ServerPreviewStream {
    fn feed(&mut self, pcm: &[f32]) {
        self.0.feed(pcm);
    }

    fn through_server(&self) -> bool {
        true
    }
}

/// Begins a recording's preview in `server`: its updates reach `text` as
/// the confirmed and the tentative text. `None` when the server takes no
/// stream now.
fn begin_in_server(
    server: &dyn SpeechEngine,
    language: Option<&str>,
    text: Arc<Mutex<PreviewSink>>,
) -> Option<Box<dyn PreviewStream>> {
    let shown = Mutex::new(PreviewText::default());
    let stream = server.begin_stream(
        &StreamRequest {
            language: language.map(str::to_string),
        },
        Box::new(move |update| {
            let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
            shown.apply(update);
            let text = text.lock().unwrap_or_else(PoisonError::into_inner);
            text(shown.committed.as_str(), shown.tentative.as_str());
        }),
    )?;
    Some(Box::new(ServerPreviewStream(stream)))
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::ServerLink;
    use crate::server_protocol::OfferedModel;
    use std::sync::{Arc, Mutex, PoisonError};

    #[derive(Default)]
    struct Known {
        /// The settings name a server.
        wanted: bool,
        /// The offer of the session that is open.
        offer: Option<Vec<OfferedModel>>,
    }

    /// A link to a server that a test sets, opens, changes and loses. As it
    /// comes, no server is set.
    #[derive(Clone, Default)]
    pub struct FakeLink(Arc<Mutex<Known>>);

    impl FakeLink {
        /// A server is set, and no session with it is open (yet).
        pub fn set(&self) {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).wanted = true;
        }

        /// A server is set, and a session is open with it; it offers
        /// `models`.
        pub fn connected(&self, models: Vec<OfferedModel>) {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.wanted = true;
            known.offer = Some(models);
        }

        /// No session is open (any more); the server stays set.
        pub fn gone(&self) {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).offer = None;
        }

        /// No server is set (any more), and no session is open.
        pub fn off(&self) {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.wanted = false;
            known.offer = None;
        }
    }

    impl ServerLink for FakeLink {
        fn wanted(&self) -> bool {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).wanted
        }

        fn offer(&self) -> Option<Vec<OfferedModel>> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .offer
                .clone()
        }

        fn name(&self) -> Option<String> {
            self.offer().map(|_| SERVER_NAME.to_string())
        }
    }

    /// What a [`FakeLink`]'s server calls itself while a session is open.
    pub const SERVER_NAME: &str = "trooper-frankfurt";

    /// A model of a server's offer that shows words (`live`) or writes text
    /// (`whole`).
    pub fn offered(id: &str, live: bool, whole: bool) -> OfferedModel {
        OfferedModel {
            id: id.to_string(),
            live,
            whole,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{offered, FakeLink};
    use super::*;
    use crate::live_preview::testing::RecordingPreview;
    use crate::speech_engine::testing::RecordingEngine;
    use crate::speech_engine::StreamUpdate;

    const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
    const TEXT: &str = "parakeet-ultra";

    struct Rig {
        preview: PreviewThroughServer,
        server: RecordingEngine,
        link: FakeLink,
        own: RecordingPreview,
    }

    fn rig() -> Rig {
        let server = RecordingEngine::default();
        let link = FakeLink::default();
        let own = RecordingPreview::default();
        Rig {
            preview: PreviewThroughServer::new(
                Arc::new(server.clone()),
                Arc::new(link.clone()),
                Arc::new(own.clone()),
            ),
            server,
            link,
            own,
        }
    }

    /// What a sink was shown: the committed and the tentative text of each
    /// update.
    type Shown = Arc<Mutex<Vec<(String, String)>>>;

    /// A sink that keeps what it was shown.
    fn kept() -> (PreviewSink, Shown) {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let shown = Arc::clone(&shown);
            Box::new(move |committed: &str, tentative: &str| {
                shown
                    .lock()
                    .unwrap()
                    .push((committed.to_string(), tentative.to_string()));
            })
        };
        (sink, shown)
    }

    #[test]
    fn the_previews_model_is_offered_by_its_id_in_the_catalog() {
        assert_eq!(preview_model(), Some(PREVIEW));
    }

    #[test]
    fn a_server_offers_a_model_for_what_it_says_and_only_while_a_session_is_open() {
        let link = FakeLink::default();
        assert!(!offers_live(&link, PREVIEW), "no session is open");
        assert!(!offers_whole(&link, TEXT));
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        assert!(offers_live(&link, PREVIEW));
        assert!(offers_whole(&link, TEXT));
        assert!(!offers_whole(&link, PREVIEW), "it only shows words");
        assert!(!offers_live(&link, TEXT), "it only writes text");
        assert!(!offers_live(&link, "another-model"));
        link.gone();
        assert!(!offers_live(&link, PREVIEW), "the connection is gone");
    }

    #[test]
    fn a_server_takes_a_catalog_model_it_offers_for_whole_recordings() {
        let link = FakeLink::default();
        let runs = crate::recognition::testing::RecordingRuns::default();
        let recognition = ServerRecognition::new(Arc::new(runs.clone()), Arc::new(link.clone()));
        assert!(!recognition.wanted(), "no server is set");
        assert!(!recognition.reachable());
        assert!(!recognition.takes(Some(TEXT)));
        link.set();
        assert!(recognition.wanted());
        assert!(!recognition.reachable(), "no session is open");
        assert!(!recognition.takes(Some(TEXT)));
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        assert!(recognition.wanted());
        assert!(recognition.reachable());
        assert!(recognition.takes(Some(TEXT)));
        assert!(!recognition.takes(Some(PREVIEW)), "it only shows words");
        assert!(!recognition.takes(Some("another-model")));
        assert!(!recognition.takes(None), "a file of the user's");
        link.gone();
        assert!(recognition.wanted(), "the server is still set");
        assert!(!recognition.reachable());
        assert!(!recognition.takes(Some(TEXT)), "the connection is gone");
        // Asking loads and runs nothing.
        assert!(runs.loads().is_empty());
        assert!(runs.runs().is_empty());
    }

    #[test]
    fn without_a_server_the_preview_is_this_computers_as_before() {
        let rig = rig();
        assert_eq!(rig.preview.ready(), Ok(()));
        let (sink, shown) = kept();
        let mut stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        stream.feed(&[0.0; 512]);
        assert!(rig.own.show("Heute", " ist"));
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        assert_eq!(rig.own.samples(), 512);
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), " ist".to_string())]
        );
        // The server was asked nothing.
        assert!(rig.server.requests().is_empty());
        assert_eq!(rig.server.samples(), 0);

        rig.own.make_unavailable(PreviewUnavailable::NoModel);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoModel));
    }

    #[test]
    fn a_server_that_offers_the_previews_model_shows_the_recordings_words() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, shown) = kept();
        let mut stream = rig.preview.begin(Some("de"), sink).expect("the server's");
        stream.feed(&[0.0; 512]);
        stream.feed(&[0.0; 256]);
        assert_eq!(
            rig.server.requests(),
            vec![StreamRequest {
                language: Some("de".to_string())
            }]
        );
        assert_eq!(rig.server.samples(), 768);
        assert!(rig.server.report(StreamUpdate::Partial("Heu".to_string())));
        assert!(rig.server.report(StreamUpdate::Final("Heute".to_string())));
        assert!(rig.server.report(StreamUpdate::Partial(" ist".to_string())));
        assert_eq!(
            *shown.lock().unwrap(),
            vec![
                (String::new(), "Heu".to_string()),
                ("Heute".to_string(), String::new()),
                ("Heute".to_string(), " ist".to_string()),
            ]
        );
        // This computer's own preview began nothing and loaded nothing.
        assert!(rig.own.languages().is_empty());
        assert_eq!(rig.own.samples(), 0);
        // The recording's end ends the server's stream.
        drop(stream);
        assert_eq!(rig.server.ended(), 1);
    }

    #[test]
    fn a_recording_without_a_language_leaves_it_to_the_servers_model() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, _) = kept();
        let _stream = rig.preview.begin(None, sink).expect("the server's");
        assert_eq!(
            rig.server.requests(),
            vec![StreamRequest { language: None }]
        );
    }

    #[test]
    fn with_a_server_the_preview_is_ready_whatever_this_computer_lacks() {
        let rig = rig();
        rig.own.make_unavailable(PreviewUnavailable::NoHelper);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoHelper));
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        assert_eq!(rig.preview.ready(), Ok(()));
        let (sink, _) = kept();
        assert!(rig.preview.begin(Some("en"), sink).is_some());
        assert_eq!(rig.server.requests().len(), 1);
        // The connection gone, what this computer lacks counts again.
        rig.link.gone();
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoHelper));
    }

    #[test]
    fn a_server_that_does_not_show_words_leaves_the_preview_to_this_computer() {
        let rig = rig();
        // It has the model, but only to write text; and another one live.
        rig.link.connected(vec![
            offered(PREVIEW, false, true),
            offered("another-model", true, false),
        ]);
        let (sink, _) = kept();
        let _stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        assert!(rig.server.requests().is_empty());
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        rig.own.make_unavailable(PreviewUnavailable::NotPrepared);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NotPrepared));
    }

    #[test]
    fn a_server_that_begins_no_stream_hands_the_recording_to_this_computers_preview() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        // The connection went between the question and the stream.
        rig.server.refuse_to_start();
        let (sink, shown) = kept();
        let mut stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        stream.feed(&[0.0; 512]);
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        assert_eq!(rig.own.samples(), 512);
        assert!(rig.own.show("Heute", ""));
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), String::new())]
        );
    }

    #[test]
    fn warming_up_again_and_letting_go_are_this_computers_previews_alone() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        rig.preview.rewarm();
        rig.preview.unload();
        assert_eq!(rig.own.rewarms(), 1);
        assert_eq!(rig.own.unloads(), 1);
        // The server holds its models itself.
        assert_eq!(rig.server.rewarms(), 0);
        assert_eq!(rig.server.unloads(), 0);
    }

    // DanyWhere: History says whether a DanyWhere server got a recording
    // (`history_versions::VersionStep::server`).
    #[test]
    fn a_preview_in_the_server_says_that_the_recording_goes_there_and_this_computers_does_not() {
        let rig = rig();
        let (sink, _shown) = kept();
        let own = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        assert!(!own.through_server());
        drop(own);

        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, _shown) = kept();
        let stream = rig.preview.begin(Some("de"), sink).expect("the server's");
        assert!(stream.through_server());
    }

    #[test]
    fn a_servers_recognition_names_the_server_while_a_session_is_open() {
        let link = FakeLink::default();
        let runs = crate::recognition::testing::RecordingRuns::default();
        let recognition = ServerRecognition::new(Arc::new(runs), Arc::new(link.clone()));
        assert_eq!(recognition.name(), None);
        link.set();
        assert_eq!(recognition.name(), None);
        link.connected(vec![offered(TEXT, false, true)]);
        assert_eq!(recognition.name().as_deref(), Some(testing::SERVER_NAME));
        link.gone();
        assert_eq!(recognition.name(), None);
        link.connected(Vec::new());
        link.off();
        assert!(!recognition.wanted());
        assert_eq!(recognition.name(), None);
    }
}
