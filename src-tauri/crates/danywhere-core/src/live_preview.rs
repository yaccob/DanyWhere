//! DanyWhere: where a recording's live preview comes from. A model that
//! streams shows words while the recording runs, and its stream also writes
//! the text that is inserted. With the setting
//! `live_preview_beside_model` a streaming model of its own shows the words
//! beside any other model: it runs in a speech engine of its own
//! ([`crate::speech_engine`], the helper `danywhere-live-host` on
//! Sharplight), and the dictation's model still writes the inserted text.
//!
//! This module decides ([`preview_source`]), says whether the preview's
//! model can show words now and why not ([`ModelPreview::ready`],
//! [`PreviewUnavailable`]), keeps the preview's text ([`PreviewText`]) and
//! holds the port the transcription feeds ([`PreviewEngine`]).
//!
//! The way back is silent and taken before anything shows: a dictation
//! whose preview can't run is planned as without the setting
//! (`dictation_start`), so it looks as it always did.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::settings::OverlayStyle;
use crate::speech_engine::{SpeechEngine, SpeechStream, StreamRequest, StreamUpdate};

/// The helper's file name (`.exe` on Windows) and the name of its folder
/// among the app's resources.
pub const LIVE_HOST: &str = "danywhere-live-host";

/// A full path to the helper, for trying one in Dev.
pub const LIVE_HOST_ENV: &str = "DANYWHERE_LIVE_HOST";

/// The catalog's model that shows the words: Nemotron Streaming 3.5, the
/// file the offer downloads.
pub const PREVIEW_MODEL_ID: &str =
    "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";

/// The languages the preview's model shows words for beside another model:
/// the two it was measured in (sidecar note
/// `qa/2026-12-07_0015_auftrag-live-vorschau-ueber-sharplight-einbauen.md`).
/// A dictation in another language, or without a fixed one, shows what it
/// showed before the setting.
pub const PREVIEW_LANGUAGES: [&str; 2] = ["de", "en"];

/// Where one recording's preview comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    /// No words show while it records.
    None,
    /// The dictation's model streams and shows its own words.
    OwnModel,
    /// The preview's model shows them, told the dictation's `language`.
    BesideModel { language: &'static str },
}

/// Where the preview of a dictation comes from: `beside_model` is its
/// profile's setting, `model_streams` what its model says,
/// `selected_language` the language it is dictated in and `ready` whether
/// the preview's model can show words now ([`PreviewEngine::ready`]).
///
/// A model that streams always shows its own words: its stream also writes
/// the inserted text, and the preview's model beside it would hold a
/// streaming model a second time (the same one, when the dictation's model
/// is the preview's). The preview's model runs only where its words are
/// seen (the live overlay), in a language it shows words for, and when it
/// can: everything else is the dictation as it was without the setting.
pub fn preview_source(
    beside_model: bool,
    overlay_style: OverlayStyle,
    model_streams: bool,
    selected_language: &str,
    ready: bool,
) -> PreviewSource {
    if model_streams {
        return PreviewSource::OwnModel;
    }
    if !beside_model || overlay_style != OverlayStyle::Live || !ready {
        return PreviewSource::None;
    }
    match preview_language(selected_language) {
        Some(language) => PreviewSource::BesideModel { language },
        None => PreviewSource::None,
    }
}

/// The language the preview's model is told for a dictation in
/// `selected_language` (a code such as `de`, `de-DE` or `en_US`); `None`
/// for a language it shows no words for, and for `auto`.
pub fn preview_language(selected_language: &str) -> Option<&'static str> {
    let primary = selected_language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    PREVIEW_LANGUAGES
        .iter()
        .copied()
        .find(|language| *language == primary.as_str())
}

/// Why the preview's model can't show a dictation's words now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewUnavailable {
    /// This computer doesn't run the helper: an Intel Mac, or a processor
    /// without the instructions the helper is built for.
    NotThisComputer,
    /// This build has no helper.
    NoHelper,
    /// The preview's model isn't downloaded.
    NoModel,
    /// The helper hasn't run with this model on this system yet: its first
    /// start compiles for half a minute, which no dictation should wait
    /// for. A preparation in the background does it.
    NotPrepared,
    /// The helper keeps failing to start or to load the model.
    Failing,
}

/// A preview's text as the overlay shows it: what is confirmed and, after
/// it, what may still change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewText {
    pub committed: String,
    pub tentative: String,
}

impl PreviewText {
    /// Takes `update` into the text: the transcript is every confirmed text
    /// in a row, followed by the latest tentative one.
    pub fn apply(&mut self, update: StreamUpdate) {
        match update {
            StreamUpdate::Final(text) => {
                self.committed.push_str(&text);
                self.tentative.clear();
            }
            StreamUpdate::Partial(text) => self.tentative = text,
        }
    }
}

/// Where a preview's text goes each time it changes: the confirmed text,
/// then the tentative one.
pub type PreviewSink = Box<dyn Fn(&str, &str) + Send>;

/// The preview beside the dictation's model, as the transcription uses it.
pub trait PreviewEngine: Send + Sync {
    /// Whether a dictation's words can show now, or why not. Cheap, and it
    /// starts nothing: every dictation's start asks.
    fn ready(&self) -> Result<(), PreviewUnavailable>;

    /// Begins the preview of one recording spoken in `language`; `text`
    /// gets every change. Returns at once: a model that still loads shows
    /// the words a little later, none are lost. `None` when no preview can
    /// run now: the recording goes on without one.
    fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>>;

    /// Lets the preview's model go, as the dictation's model is let go
    /// after its time without use.
    fn unload(&self);
}

/// One recording's preview. Dropping it ends the preview: the recording is
/// over or cancelled, and nothing more is shown.
pub trait PreviewStream: Send {
    /// Takes the recording's next samples (16 kHz mono). Never waits.
    fn feed(&mut self, pcm: &[f32]);
}

/// What the preview's model needs of the computer and the app: whether it
/// can run here at all, and where its parts are now.
pub trait PreviewHost: Send + Sync {
    /// Whether this computer runs the helper (not an Intel Mac, a processor
    /// with the instructions it is built for).
    fn runs_here(&self) -> bool;
    /// Whether this build has the helper.
    fn has_helper(&self) -> bool;
    /// Where the preview's model is; `None` while it isn't downloaded.
    fn model(&self) -> Option<PathBuf>;
    /// Whether the helper has run with `model` on this system before, so
    /// that its start now takes a second and not half a minute.
    fn prepared(&self, model: &Path) -> bool;
}

/// The preview's model in a speech engine of its own.
pub struct ModelPreview {
    engine: Arc<dyn SpeechEngine>,
    host: Arc<dyn PreviewHost>,
}

impl ModelPreview {
    /// The preview that holds its model in `engine`, on what `host` says of
    /// the computer and the app. Nothing starts before the first dictation
    /// it previews.
    pub fn new(engine: Arc<dyn SpeechEngine>, host: Arc<dyn PreviewHost>) -> Self {
        Self { engine, host }
    }

    /// The model, when a dictation's words can show now; else why not. In
    /// the order a user can do something about it: nothing on another
    /// computer or build, a download for the model, waiting for the
    /// preparation.
    fn usable_model(&self) -> Result<PathBuf, PreviewUnavailable> {
        if !self.host.runs_here() {
            return Err(PreviewUnavailable::NotThisComputer);
        }
        if !self.host.has_helper() {
            return Err(PreviewUnavailable::NoHelper);
        }
        let model = self.host.model().ok_or(PreviewUnavailable::NoModel)?;
        if !self.host.prepared(&model) {
            return Err(PreviewUnavailable::NotPrepared);
        }
        if self.engine.failing() {
            return Err(PreviewUnavailable::Failing);
        }
        Ok(model)
    }
}

impl PreviewEngine for ModelPreview {
    fn ready(&self) -> Result<(), PreviewUnavailable> {
        self.usable_model().map(|_| ())
    }

    fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        let model = self.usable_model().ok()?;
        if !self.engine.load(&model) {
            return None;
        }
        let shown = Mutex::new(PreviewText::default());
        let stream = self.engine.begin_stream(
            &StreamRequest {
                language: Some(language.to_string()),
            },
            Box::new(move |update| {
                let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
                shown.apply(update);
                text(shown.committed.as_str(), shown.tentative.as_str());
            }),
        )?;
        Some(Box::new(ModelStream(stream)))
    }

    fn unload(&self) {
        self.engine.unload();
    }
}

/// One recording's preview in the engine.
struct ModelStream(Box<dyn SpeechStream>);

impl PreviewStream for ModelStream {
    fn feed(&mut self, pcm: &[f32]) {
        self.0.feed(pcm);
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{PreviewEngine, PreviewHost, PreviewSink, PreviewStream, PreviewUnavailable};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    #[derive(Default)]
    struct Seen {
        unavailable: Option<PreviewUnavailable>,
        languages: Vec<String>,
        samples: usize,
        ended: usize,
        unloads: usize,
        sink: Option<PreviewSink>,
    }

    /// A preview engine that keeps what its streams were given, and shows
    /// text through the running stream's sink when a test tells it to.
    #[derive(Clone, Default)]
    pub struct RecordingPreview(Arc<Mutex<Seen>>);

    impl RecordingPreview {
        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// From now on the preview can't show words, for `reason`.
        pub fn make_unavailable(&self, reason: PreviewUnavailable) {
            self.seen().unavailable = Some(reason);
        }

        /// The language of every stream begun, in order.
        pub fn languages(&self) -> Vec<String> {
            self.seen().languages.clone()
        }

        /// The samples fed to all streams.
        pub fn samples(&self) -> usize {
            self.seen().samples
        }

        /// How many streams have ended.
        pub fn ended(&self) -> usize {
            self.seen().ended
        }

        /// How often the model was let go.
        pub fn unloads(&self) -> usize {
            self.seen().unloads
        }

        /// Shows `committed` and `tentative` as the running stream's engine
        /// would; whether a stream runs to show them.
        pub fn show(&self, committed: &str, tentative: &str) -> bool {
            match &self.seen().sink {
                Some(sink) => {
                    sink(committed, tentative);
                    true
                }
                None => false,
            }
        }
    }

    impl PreviewEngine for RecordingPreview {
        fn ready(&self) -> Result<(), PreviewUnavailable> {
            match self.seen().unavailable {
                Some(reason) => Err(reason),
                None => Ok(()),
            }
        }

        fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
            let mut seen = self.seen();
            if seen.unavailable.is_some() {
                return None;
            }
            seen.languages.push(language.to_string());
            seen.sink = Some(text);
            Some(Box::new(RecordingStream(Arc::clone(&self.0))))
        }

        fn unload(&self) {
            self.seen().unloads += 1;
        }
    }

    struct RecordingStream(Arc<Mutex<Seen>>);

    impl PreviewStream for RecordingStream {
        fn feed(&mut self, pcm: &[f32]) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .samples += pcm.len();
        }
    }

    impl Drop for RecordingStream {
        fn drop(&mut self) {
            let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            seen.ended += 1;
            seen.sink = None;
        }
    }

    /// What a test says of the computer and the app: everything there until
    /// the test takes something away.
    #[derive(Clone)]
    pub struct FakeHost(Arc<Mutex<Facts>>);

    struct Facts {
        runs_here: bool,
        has_helper: bool,
        model: Option<PathBuf>,
        prepared: bool,
    }

    impl Default for FakeHost {
        fn default() -> Self {
            Self(Arc::new(Mutex::new(Facts {
                runs_here: true,
                has_helper: true,
                model: Some(PathBuf::from("/models/preview.gguf")),
                prepared: true,
            })))
        }
    }

    impl FakeHost {
        fn facts(&self) -> MutexGuard<'_, Facts> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub fn on_another_computer(&self) {
            self.facts().runs_here = false;
        }

        pub fn without_helper(&self) {
            self.facts().has_helper = false;
        }

        pub fn without_model(&self) {
            self.facts().model = None;
        }

        pub fn not_prepared(&self) {
            self.facts().prepared = false;
        }

        pub fn prepared_now(&self) {
            self.facts().prepared = true;
        }
    }

    impl PreviewHost for FakeHost {
        fn runs_here(&self) -> bool {
            self.facts().runs_here
        }

        fn has_helper(&self) -> bool {
            self.facts().has_helper
        }

        fn model(&self) -> Option<PathBuf> {
            self.facts().model.clone()
        }

        fn prepared(&self, _model: &Path) -> bool {
            self.facts().prepared
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{FakeHost, RecordingPreview};
    use super::*;
    use crate::speech_engine::testing::RecordingEngine;
    use std::sync::{Arc, Mutex};

    // preview_source

    /// A dictation with the setting on, the live overlay and a model that
    /// doesn't stream, while the preview's model can show words.
    fn beside_model(language: &str) -> PreviewSource {
        preview_source(true, OverlayStyle::Live, false, language, true)
    }

    #[test]
    fn the_previews_model_shows_a_german_or_english_dictation_beside_a_model_that_does_not_stream()
    {
        for language in ["de", "de-DE", "DE_at"] {
            assert_eq!(
                beside_model(language),
                PreviewSource::BesideModel { language: "de" },
                "{language}"
            );
        }
        for language in ["en", "en-US", "en-GB"] {
            assert_eq!(
                beside_model(language),
                PreviewSource::BesideModel { language: "en" },
                "{language}"
            );
        }
    }

    #[test]
    fn another_language_or_none_shows_what_it_showed_before() {
        // "den" and "eng" are no German or English codes: only the primary
        // language as a whole counts.
        for language in ["auto", "", "fr", "fr-FR", "zh-Hans", "den", "eng"] {
            assert_eq!(beside_model(language), PreviewSource::None, "{language:?}");
        }
    }

    #[test]
    fn without_the_setting_a_model_that_does_not_stream_has_no_preview() {
        assert_eq!(
            preview_source(false, OverlayStyle::Live, false, "de", true),
            PreviewSource::None
        );
    }

    #[test]
    fn the_setting_counts_in_every_build() {
        // The trial took its switch from the environment, and only in the
        // test builds: now the profile's setting decides, and nothing else.
        assert_eq!(
            preview_source(true, OverlayStyle::Live, false, "de", true),
            PreviewSource::BesideModel { language: "de" }
        );
    }

    #[test]
    fn a_preview_that_cannot_run_leaves_the_dictation_as_it_was() {
        // Decided before anything shows: no live overlay without words.
        assert_eq!(
            preview_source(true, OverlayStyle::Live, false, "de", false),
            PreviewSource::None
        );
    }

    #[test]
    fn a_model_that_streams_shows_its_own_preview_whatever_the_setting() {
        // So the streaming model is never loaded twice: once by the engine
        // that writes the text and once for the preview.
        for beside in [false, true] {
            for ready in [false, true] {
                for style in [
                    OverlayStyle::Live,
                    OverlayStyle::Minimal,
                    OverlayStyle::None,
                ] {
                    assert_eq!(
                        preview_source(beside, style, true, "de-DE", ready),
                        PreviewSource::OwnModel,
                        "{beside} {style:?} {ready}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_previews_model_runs_only_for_the_live_overlay() {
        // No one would see its words: it doesn't start.
        for style in [OverlayStyle::Minimal, OverlayStyle::None] {
            assert_eq!(
                preview_source(true, style, false, "de", true),
                PreviewSource::None,
                "{style:?}"
            );
        }
    }

    // PreviewText

    #[test]
    fn confirmed_text_is_appended_and_clears_the_tentative_text() {
        let mut text = PreviewText::default();
        text.apply(StreamUpdate::Partial("Heute".to_string()));
        text.apply(StreamUpdate::Final("Heute prüfen".to_string()));
        assert_eq!(
            text,
            PreviewText {
                committed: "Heute prüfen".to_string(),
                tentative: String::new(),
            }
        );
        // A later confirmed text keeps the space that separates it.
        text.apply(StreamUpdate::Final(" wir".to_string()));
        assert_eq!(text.committed, "Heute prüfen wir");
    }

    #[test]
    fn tentative_text_is_replaced_and_keeps_its_leading_space() {
        let mut text = PreviewText::default();
        text.apply(StreamUpdate::Final("Heute".to_string()));
        text.apply(StreamUpdate::Partial(" prü".to_string()));
        text.apply(StreamUpdate::Partial(" prüfen wir".to_string()));
        assert_eq!(
            text,
            PreviewText {
                committed: "Heute".to_string(),
                tentative: " prüfen wir".to_string(),
            }
        );
    }

    // ModelPreview

    fn preview() -> (ModelPreview, RecordingEngine, FakeHost) {
        let engine = RecordingEngine::default();
        let host = FakeHost::default();
        let preview = ModelPreview::new(Arc::new(engine.clone()), Arc::new(host.clone()));
        (preview, engine, host)
    }

    fn no_text() -> PreviewSink {
        Box::new(|_: &str, _: &str| {})
    }

    #[test]
    fn with_everything_there_the_preview_is_ready_and_has_started_nothing() {
        let (preview, engine, _host) = preview();
        assert_eq!(preview.ready(), Ok(()));
        assert!(engine.loads().is_empty(), "asking starts nothing");
    }

    #[test]
    fn the_preview_says_what_is_missing_first_what_the_user_cannot_change() {
        let (preview, engine, host) = preview();
        engine.fail();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::Failing));
        host.not_prepared();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NotPrepared));
        host.without_model();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NoModel));
        host.without_helper();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NoHelper));
        host.on_another_computer();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NotThisComputer));
    }

    #[test]
    fn a_preview_that_is_not_ready_begins_nothing_and_starts_nothing() {
        for missing in 0..5 {
            let (preview, engine, host) = preview();
            match missing {
                0 => host.on_another_computer(),
                1 => host.without_helper(),
                2 => host.without_model(),
                3 => host.not_prepared(),
                _ => engine.fail(),
            }
            assert!(preview.begin("de", no_text()).is_none(), "case {missing}");
            assert!(engine.loads().is_empty(), "case {missing}");
            assert!(engine.requests().is_empty(), "case {missing}");
        }
    }

    #[test]
    fn once_prepared_the_preview_is_ready() {
        let (preview, _engine, host) = preview();
        host.not_prepared();
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NotPrepared));
        host.prepared_now();
        assert_eq!(preview.ready(), Ok(()));
    }

    #[test]
    fn a_preview_loads_its_model_and_begins_a_stream_in_the_dictations_language() {
        let (preview, engine, _host) = preview();
        let mut stream = preview.begin("en", no_text()).expect("a preview begins");
        assert_eq!(
            engine.loads(),
            vec![std::path::PathBuf::from("/models/preview.gguf")]
        );
        assert_eq!(
            engine.requests(),
            vec![StreamRequest {
                language: Some("en".to_string())
            }]
        );
        stream.feed(&[0.25; 512]);
        stream.feed(&[0.25; 512]);
        assert_eq!(engine.samples(), 1024);
        drop(stream);
        assert_eq!(engine.ended(), 1, "the recording's end ends the stream");
    }

    #[test]
    fn the_engines_updates_show_as_confirmed_and_tentative_text() {
        let (preview, engine, _host) = preview();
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
        let _stream = preview.begin("de", sink).expect("a preview begins");
        assert!(engine.report(StreamUpdate::Partial("Heute".to_string())));
        assert!(engine.report(StreamUpdate::Final("Heute".to_string())));
        assert!(engine.report(StreamUpdate::Partial(" prüfen".to_string())));
        assert_eq!(
            *shown.lock().unwrap(),
            vec![
                (String::new(), "Heute".to_string()),
                ("Heute".to_string(), String::new()),
                ("Heute".to_string(), " prüfen".to_string()),
            ]
        );
    }

    #[test]
    fn each_recording_begins_with_an_empty_text() {
        let (preview, engine, _host) = preview();
        let shown = Arc::new(Mutex::new(Vec::new()));
        for word in ["Eins", "Zwei"] {
            let sink = {
                let shown = Arc::clone(&shown);
                Box::new(move |committed: &str, _: &str| {
                    shown.lock().unwrap().push(committed.to_string());
                })
            };
            let _stream = preview.begin("de", sink).expect("a preview begins");
            assert!(engine.report(StreamUpdate::Final(word.to_string())));
        }
        assert_eq!(
            *shown.lock().unwrap(),
            vec!["Eins".to_string(), "Zwei".to_string()]
        );
    }

    #[test]
    fn an_engine_that_does_not_start_gives_no_preview() {
        let (preview, engine, _host) = preview();
        engine.refuse_to_start();
        assert!(preview.begin("de", no_text()).is_none());
    }

    #[test]
    fn unloading_the_preview_lets_the_engines_model_go() {
        let (preview, engine, _host) = preview();
        preview.unload();
        assert_eq!(engine.unloads(), 1);
    }

    // The model and the fake

    #[test]
    fn the_preview_model_is_a_streaming_model_on_offer() {
        let model = crate::catalog::CATALOG
            .iter()
            .find(|descriptor| descriptor.id == PREVIEW_MODEL_ID)
            .expect("the catalog offers the preview's model under this id");
        assert_eq!(model.caps.supports_streaming, Some(true));
    }

    #[test]
    fn the_recording_preview_keeps_what_its_stream_was_given_and_shows_while_it_runs() {
        let preview = RecordingPreview::default();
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
        assert!(!preview.show("too", "early"), "no stream runs yet");

        let mut stream = preview.begin("de", sink).expect("the fake begins");
        stream.feed(&[0.0; 512]);
        stream.feed(&[0.0; 256]);
        assert!(preview.show("Heute", " prüfen"));
        drop(stream);
        assert!(!preview.show("too", "late"), "the stream has ended");

        assert_eq!(preview.languages(), vec!["de".to_string()]);
        assert_eq!(preview.samples(), 768);
        assert_eq!(preview.ended(), 1);
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), " prüfen".to_string())]
        );
    }

    #[test]
    fn a_recording_preview_made_unavailable_begins_nothing() {
        let preview = RecordingPreview::default();
        preview.make_unavailable(PreviewUnavailable::NoModel);
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NoModel));
        assert!(preview.begin("de", no_text()).is_none());
        assert!(preview.languages().is_empty());
    }
}
