//! DanyWhere: the server the settings choose, of the kinds the app knows (a
//! DanyWhere server, a Sharplight server, `sharplight_server`). Each kind has
//! its own link and engine; the settings set at most one of them at a time
//! (`speech_server::server_in_use`, `sharplight_server::sharplight_in_use`),
//! and [`ChosenServer`] is that one for whoever asks: the same
//! [`ServerLink`] and [`RunEngine`] as before there were two kinds, so
//! nothing that asks a server changes with the kind.
//!
//! A run goes to the engine that loaded the model, also when the settings
//! chose another kind since: that engine answers it, and fails it where it
//! can't, which hands the audio back to this computer as any failed run
//! does.
//!
//! A recording's live words go the same way ([`ChosenStreams`]): the chosen
//! kind's speech engine begins the stream, and the stream stays with it.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::recognition::{
    LoadError, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
};
use crate::server_protocol::OfferedModel;
use crate::speech_engine::{Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamSink};
use crate::speech_server::{ServerDown, ServerLink, ServerRecognition};

/// One kind of server: its engine for whole recordings and its link.
struct Kind {
    engine: Arc<dyn RunEngine>,
    link: Arc<dyn ServerLink>,
}

/// The server the settings choose among `kinds`: the first whose link says
/// that the settings name it.
pub struct ChosenServer {
    kinds: Vec<Kind>,
    /// The kind whose engine loaded the model last, by its place in `kinds`.
    loaded: Mutex<Option<usize>>,
}

impl ChosenServer {
    /// The choice among `kinds`, each an engine with its link.
    pub fn new(kinds: Vec<(Arc<dyn RunEngine>, Arc<dyn ServerLink>)>) -> Arc<Self> {
        Arc::new(Self {
            kinds: kinds
                .into_iter()
                .map(|(engine, link)| Kind { engine, link })
                .collect(),
            loaded: Mutex::new(None),
        })
    }

    /// The recognition of whole recordings with whichever server is chosen.
    pub fn recognition(self: &Arc<Self>) -> ServerRecognition {
        ServerRecognition::new(self.clone(), self.clone())
    }

    /// The chosen kind's place in `kinds`.
    fn chosen(&self) -> Option<usize> {
        self.kinds.iter().position(|kind| kind.link.wanted())
    }

    fn loaded(&self) -> std::sync::MutexGuard<'_, Option<usize>> {
        self.loaded.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ServerLink for ChosenServer {
    fn wanted(&self) -> bool {
        self.chosen().is_some()
    }

    fn offer(&self) -> Option<Vec<OfferedModel>> {
        self.chosen().and_then(|kind| self.kinds[kind].link.offer())
    }

    fn name(&self) -> Option<String> {
        self.chosen().and_then(|kind| self.kinds[kind].link.name())
    }

    fn speech_map(&self) -> Option<Arc<crate::speech_model_map::SpeechModelMap>> {
        self.chosen()
            .and_then(|kind| self.kinds[kind].link.speech_map())
    }

    fn down(&self) -> Option<ServerDown> {
        self.chosen().and_then(|kind| self.kinds[kind].link.down())
    }

    fn last_down(&self) -> Option<ServerDown> {
        self.chosen()
            .and_then(|kind| self.kinds[kind].link.last_down())
    }

    fn refused_piece(&self) -> Option<ServerDown> {
        self.chosen()
            .and_then(|kind| self.kinds[kind].link.refused_piece())
    }

    /// Each kind's link tells: whoever is told asks the chosen one
    /// ([`last_down`](Self::last_down)).
    fn when_away(&self, told: Arc<dyn Fn() + Send + Sync>) {
        for kind in &self.kinds {
            kind.link.when_away(told.clone());
        }
    }

    /// Each kind's link tells: whoever is told asks the chosen one.
    fn when_reached_again(&self, told: Arc<dyn Fn() + Send + Sync>) {
        for kind in &self.kinds {
            kind.link.when_reached_again(told.clone());
        }
    }

    /// The chosen kind's link; at once without one.
    fn once_settled(&self, told: Box<dyn FnOnce() + Send>) {
        match self.chosen() {
            Some(kind) => self.kinds[kind].link.once_settled(told),
            None => told(),
        }
    }
}

impl RunEngine for ChosenServer {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError> {
        let Some(kind) = self.chosen() else {
            return Err("no server is set".to_string().into());
        };
        let loaded = self.kinds[kind].engine.load(request, limit)?;
        *self.loaded() = Some(kind);
        Ok(loaded)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(kind) = *self.loaded() else {
            return Err(RunError::Failed("no server holds a model".to_string()));
        };
        self.kinds[kind].engine.run(pcm, request, limit)
    }

    fn cancel(&self) {
        for kind in &self.kinds {
            kind.engine.cancel();
        }
    }

    fn unload(&self) {
        *self.loaded() = None;
        for kind in &self.kinds {
            kind.engine.unload();
        }
    }

    fn failing(&self) -> bool {
        self.chosen()
            .is_some_and(|kind| self.kinds[kind].engine.failing())
    }

    /// Only with the engine that holds the model, and only while the
    /// settings still name its kind: a recording goes out while it is spoken
    /// because its preview, which is the chosen kind's, gets it then anyway.
    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        let kind = (*self.loaded())?;
        if self.chosen() != Some(kind) {
            return None;
        }
        self.kinds[kind].engine.begin_run(longest)
    }
}

/// One kind of server's streams: its speech engine and its link.
struct StreamKind {
    engine: Arc<dyn SpeechEngine>,
    link: Arc<dyn ServerLink>,
}

/// A recording's live words from the server the settings choose among
/// `kinds`, as one [`SpeechEngine`] with its [`ServerLink`]: the preview
/// through a server (`speech_server::PreviewThroughServer`) asks it as it
/// asked a DanyWhere server alone. A stream stays with the engine that
/// began it, also when the settings choose another kind meanwhile.
pub struct ChosenStreams {
    kinds: Vec<StreamKind>,
}

impl ChosenStreams {
    /// The choice among `kinds`, each a speech engine with its link.
    pub fn new(kinds: Vec<(Arc<dyn SpeechEngine>, Arc<dyn ServerLink>)>) -> Arc<Self> {
        Arc::new(Self {
            kinds: kinds
                .into_iter()
                .map(|(engine, link)| StreamKind { engine, link })
                .collect(),
        })
    }

    /// The kind the settings name: the first whose link is wanted.
    fn chosen(&self) -> Option<&StreamKind> {
        self.kinds.iter().find(|kind| kind.link.wanted())
    }
}

impl ServerLink for ChosenStreams {
    fn wanted(&self) -> bool {
        self.chosen().is_some()
    }

    fn offer(&self) -> Option<Vec<OfferedModel>> {
        self.chosen().and_then(|kind| kind.link.offer())
    }

    fn name(&self) -> Option<String> {
        self.chosen().and_then(|kind| kind.link.name())
    }

    fn speech_map(&self) -> Option<Arc<crate::speech_model_map::SpeechModelMap>> {
        self.chosen().and_then(|kind| kind.link.speech_map())
    }

    fn down(&self) -> Option<ServerDown> {
        self.chosen().and_then(|kind| kind.link.down())
    }

    fn last_down(&self) -> Option<ServerDown> {
        self.chosen().and_then(|kind| kind.link.last_down())
    }

    fn refused_piece(&self) -> Option<ServerDown> {
        self.chosen().and_then(|kind| kind.link.refused_piece())
    }
}

impl SpeechEngine for ChosenStreams {
    fn load(&self, model: &Path) -> bool {
        self.chosen().is_some_and(|kind| kind.engine.load(model))
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        self.chosen()?.engine.begin_stream(request, updates)
    }

    fn rewarm(&self) -> Rewarm {
        self.chosen()
            .map_or(Rewarm::NotLoaded, |kind| kind.engine.rewarm())
    }

    fn unload(&self) {
        for kind in &self.kinds {
            kind.engine.unload();
        }
    }

    fn failing(&self) -> bool {
        self.chosen().is_some_and(|kind| kind.engine.failing())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognition::testing::RecordingRuns;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
    use std::path::PathBuf;

    struct Rig {
        danywhere: (RecordingRuns, FakeLink),
        sharplight: (RecordingRuns, FakeLink),
        chosen: Arc<ChosenServer>,
    }

    fn rig() -> Rig {
        let danywhere = (RecordingRuns::default(), FakeLink::default());
        let sharplight = (RecordingRuns::default(), FakeLink::default());
        let chosen = ChosenServer::new(vec![
            (
                Arc::new(danywhere.0.clone()) as Arc<dyn RunEngine>,
                Arc::new(danywhere.1.clone()) as Arc<dyn ServerLink>,
            ),
            (
                Arc::new(sharplight.0.clone()) as Arc<dyn RunEngine>,
                Arc::new(sharplight.1.clone()) as Arc<dyn ServerLink>,
            ),
        ]);
        Rig {
            danywhere,
            sharplight,
            chosen,
        }
    }

    fn request() -> LoadRequest {
        LoadRequest {
            model: PathBuf::from("/models/parakeet-ultra.gguf"),
            cpu_only: false,
            live: false,
        }
    }

    const LIMIT: Duration = Duration::from_secs(1);

    #[test]
    fn without_a_server_set_nothing_is_offered_and_nothing_loads() {
        let rig = rig();
        assert!(!rig.chosen.wanted());
        assert_eq!(rig.chosen.offer(), None);
        assert_eq!(rig.chosen.name(), None);
        assert!(rig.chosen.load(&request(), LIMIT).is_err());
        assert!(rig.danywhere.0.loads().is_empty());
        assert!(rig.sharplight.0.loads().is_empty());
    }

    /// A run handed over while it is spoken goes to the engine that holds the
    /// model, and only while the settings still name that kind: the live
    /// preview, which the recording goes out for anyway, is the chosen
    /// kind's, so any other server would get a recording it never had.
    #[test]
    fn audio_goes_out_while_spoken_only_to_the_kind_that_is_loaded_and_chosen() {
        let rig = rig();
        rig.danywhere.0.take_runs_ahead();
        rig.sharplight.0.take_runs_ahead();
        assert!(rig.chosen.begin_run(160).is_none(), "nothing is loaded");

        rig.sharplight
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        rig.chosen.load(&request(), LIMIT).unwrap();
        let run = rig.chosen.begin_run(160);
        assert!(run.is_some());
        assert_eq!(rig.sharplight.0.ahead().len(), 1);
        assert_eq!(rig.sharplight.0.ahead()[0].longest, 160);

        // The settings name the other kind now, whose preview gets the next
        // recording; the first in order is the one that counts.
        rig.danywhere
            .1
            .connected(vec![offered("parakeet-ultra", true, true)]);
        assert!(rig.chosen.begin_run(160).is_none());
        assert_eq!(rig.sharplight.0.ahead().len(), 1);
        assert!(rig.danywhere.0.ahead().is_empty());
    }

    #[test]
    fn the_kind_the_settings_name_offers_and_loads_and_the_other_is_not_asked() {
        let rig = rig();
        rig.sharplight
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        assert!(rig.chosen.wanted());
        assert_eq!(
            rig.chosen.offer(),
            Some(vec![offered("parakeet-ultra", false, true)])
        );
        assert_eq!(rig.chosen.name(), Some(SERVER_NAME.to_string()));
        assert!(rig.chosen.recognition().takes(Some("parakeet-ultra")));

        assert!(rig.chosen.load(&request(), LIMIT).is_ok());
        assert_eq!(rig.sharplight.0.loads(), vec![request()]);
        assert!(rig.danywhere.0.loads().is_empty());

        let text = rig
            .chosen
            .run(&[0.0; 160], &RunRequest::default(), LIMIT)
            .unwrap();
        assert_eq!(text.text, RecordingRuns::TEXT);
        assert_eq!(rig.sharplight.0.runs().len(), 1);
        assert!(rig.danywhere.0.runs().is_empty());
    }

    #[test]
    fn the_chosen_kind_says_why_its_link_is_down_and_the_other_is_not_asked() {
        let rig = rig();
        assert_eq!(rig.chosen.down(), None, "no server is set");
        rig.danywhere.1.down_for(ServerDown::Unreachable);
        assert_eq!(rig.chosen.down(), Some(ServerDown::Unreachable));
        // The user switches to Sharplight, which refuses the app.
        rig.danywhere.1.off();
        rig.sharplight.1.down_for(ServerDown::Unauthorized);
        assert_eq!(rig.chosen.down(), Some(ServerDown::Unauthorized));
        rig.sharplight.1.connected(Vec::new());
        assert_eq!(rig.chosen.down(), None, "a session is open");
    }

    #[test]
    fn a_run_goes_to_the_engine_that_loaded_even_after_the_kind_changed() {
        let rig = rig();
        rig.danywhere
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        rig.chosen.load(&request(), LIMIT).unwrap();
        // The user switches to Sharplight between the load and the run.
        rig.danywhere.1.off();
        rig.sharplight
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        rig.chosen
            .run(&[0.0; 160], &RunRequest::default(), LIMIT)
            .unwrap();
        assert_eq!(rig.danywhere.0.runs().len(), 1);
        assert!(rig.sharplight.0.runs().is_empty());
    }

    #[test]
    fn a_run_before_any_load_fails_and_reaches_no_engine() {
        let rig = rig();
        rig.sharplight.1.connected(vec![]);
        let run = rig.chosen.run(&[0.0; 160], &RunRequest::default(), LIMIT);
        assert!(matches!(run, Err(RunError::Failed(_))), "{run:?}");
        assert!(rig.sharplight.0.runs().is_empty());
    }

    #[test]
    fn a_cancel_and_a_let_go_reach_every_kind_and_failing_is_the_chosen_ones() {
        let rig = rig();
        rig.sharplight.1.set();
        rig.chosen.cancel();
        rig.chosen.unload();
        assert_eq!(rig.danywhere.0.cancels(), 1);
        assert_eq!(rig.sharplight.0.cancels(), 1);
        assert_eq!(rig.danywhere.0.unloads(), 1);
        assert_eq!(rig.sharplight.0.unloads(), 1);

        rig.danywhere.0.fail();
        assert!(!rig.chosen.failing());
        rig.sharplight.0.fail();
        assert!(rig.chosen.failing());
    }

    mod streams {
        use super::super::*;
        use crate::live_preview::testing::RecordingPreview;
        use crate::live_preview::PreviewEngine;
        use crate::speech_engine::testing::RecordingEngine;
        use crate::speech_engine::StreamUpdate;
        use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
        use crate::speech_server::PreviewThroughServer;

        const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";

        struct Rig {
            danywhere: (RecordingEngine, FakeLink),
            sharplight: (RecordingEngine, FakeLink),
            chosen: Arc<ChosenStreams>,
        }

        fn rig() -> Rig {
            let danywhere = (RecordingEngine::default(), FakeLink::default());
            let sharplight = (RecordingEngine::default(), FakeLink::default());
            let chosen = ChosenStreams::new(vec![
                (
                    Arc::new(danywhere.0.clone()) as Arc<dyn SpeechEngine>,
                    Arc::new(danywhere.1.clone()) as Arc<dyn ServerLink>,
                ),
                (
                    Arc::new(sharplight.0.clone()) as Arc<dyn SpeechEngine>,
                    Arc::new(sharplight.1.clone()) as Arc<dyn ServerLink>,
                ),
            ]);
            Rig {
                danywhere,
                sharplight,
                chosen,
            }
        }

        type Kept = Arc<Mutex<Vec<StreamUpdate>>>;

        fn kept() -> (StreamSink, Kept) {
            let got = Arc::new(Mutex::new(Vec::new()));
            let sink = {
                let got = Arc::clone(&got);
                Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
            };
            (sink, got)
        }

        fn german() -> StreamRequest {
            StreamRequest {
                language: Some("de".to_string()),
            }
        }

        #[test]
        fn without_a_server_set_no_stream_begins_and_no_engine_is_asked() {
            let rig = rig();
            assert!(!rig.chosen.wanted());
            assert_eq!(rig.chosen.offer(), None);
            let (sink, _) = kept();
            assert!(rig.chosen.begin_stream(&german(), sink).is_none());
            assert!(!rig.chosen.load(Path::new("/models/nemotron.gguf")));
            assert!(rig.danywhere.0.requests().is_empty());
            assert!(rig.sharplight.0.requests().is_empty());
        }

        #[test]
        fn the_chosen_kind_begins_the_stream_and_its_words_reach_the_sink() {
            let rig = rig();
            rig.sharplight
                .1
                .connected(vec![offered(PREVIEW, true, false)]);
            assert!(rig.chosen.wanted());
            assert_eq!(
                rig.chosen.offer(),
                Some(vec![offered(PREVIEW, true, false)])
            );
            assert_eq!(rig.chosen.name(), Some(SERVER_NAME.to_string()));

            let (sink, got) = kept();
            let mut stream = rig.chosen.begin_stream(&german(), sink).unwrap();
            assert_eq!(rig.sharplight.0.requests(), vec![german()]);
            assert!(rig.danywhere.0.requests().is_empty());
            stream.feed(&[0.0; 160]);
            assert_eq!(rig.sharplight.0.samples(), 160);
            assert!(rig
                .sharplight
                .0
                .report(StreamUpdate::Final("Das ist".to_string())));
            assert_eq!(
                *got.lock().unwrap(),
                vec![StreamUpdate::Final("Das ist".to_string())]
            );
            drop(stream);
            assert_eq!(rig.sharplight.0.ended(), 1);
        }

        #[test]
        fn a_stream_stays_with_its_engine_after_the_kind_changed() {
            let rig = rig();
            rig.danywhere
                .1
                .connected(vec![offered(PREVIEW, true, false)]);
            let (sink, _) = kept();
            let mut stream = rig.chosen.begin_stream(&german(), sink).unwrap();
            // The user switches to Sharplight while the recording runs.
            rig.danywhere.1.off();
            rig.sharplight
                .1
                .connected(vec![offered(PREVIEW, true, false)]);
            stream.feed(&[0.0; 320]);
            assert_eq!(rig.danywhere.0.samples(), 320);
            assert_eq!(rig.sharplight.0.samples(), 0);
            drop(stream);
            assert_eq!(rig.danywhere.0.ended(), 1);
            assert_eq!(rig.sharplight.0.ended(), 0);
        }

        #[test]
        fn a_let_go_reaches_every_kind_and_failing_and_loading_are_the_chosen_ones() {
            let rig = rig();
            rig.sharplight.1.set();
            assert!(rig.chosen.load(Path::new("/models/nemotron.gguf")));
            assert_eq!(rig.sharplight.0.loads().len(), 1);
            assert!(rig.danywhere.0.loads().is_empty());
            rig.chosen.unload();
            assert_eq!(rig.danywhere.0.unloads(), 1);
            assert_eq!(rig.sharplight.0.unloads(), 1);

            rig.danywhere.0.fail();
            assert!(!rig.chosen.failing());
            rig.sharplight.0.fail();
            assert!(rig.chosen.failing());
        }

        #[test]
        fn the_preview_shows_a_sharplight_servers_words_when_the_settings_choose_it() {
            let rig = rig();
            let own = RecordingPreview::default();
            let preview = PreviewThroughServer::new(
                rig.chosen.clone(),
                rig.chosen.clone(),
                Arc::new(own.clone()),
            );
            rig.sharplight
                .1
                .connected(vec![offered(PREVIEW, true, false)]);
            assert_eq!(preview.ready(), Ok(()));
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
            let stream = preview.begin(Some("de"), sink).unwrap();
            assert!(stream.through_server());
            assert!(rig
                .sharplight
                .0
                .report(StreamUpdate::Final("Das ist ein".to_string())));
            assert!(rig
                .sharplight
                .0
                .report(StreamUpdate::Partial(" Test".to_string())));
            assert_eq!(
                *shown.lock().unwrap(),
                vec![
                    ("Das ist ein".to_string(), String::new()),
                    ("Das ist ein".to_string(), " Test".to_string()),
                ]
            );
            assert!(own.languages().is_empty(), "this computer shows nothing");
        }
    }
}
