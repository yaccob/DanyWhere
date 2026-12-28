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

use once_cell::sync::Lazy;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::settings::OverlayStyle;
use crate::speech_engine::{Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamUpdate};

/// The helper's file name (`.exe` on Windows) and the name of its folder
/// among the app's resources.
pub const LIVE_HOST: &str = "danywhere-live-host";

/// A full path to the helper, for trying one in a debug or test build
/// (`crate::named_helper`).
pub const LIVE_HOST_ENV: &str = "DANYWHERE_LIVE_HOST";

/// The helper's Sharplight folder in the app's data: where its Sharplight
/// keeps what it compiled, and the app its markers of what is prepared.
pub const LIVE_HOST_HOME: &str = "sharplight-speech";

/// The catalog's model that shows the words: Nemotron Streaming 3.5, the
/// file the offer downloads.
pub const PREVIEW_MODEL_ID: &str =
    "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";

/// The languages the preview's model shows words for beside another model:
/// every language the catalog lists for it, as language identities (`es`
/// for `es-ES` and `es-US`). A dictation in another language shows what it
/// showed before the setting. Measured as a preview were German and English
/// only; for whole recordings through Sharplight, Spanish, French,
/// Portuguese and Russian came out with 3.5 to 7.4 % of the words wrong
/// (sidecar note `qa/2026-12-04_1835_auftrag-spracherkennung-nachmessen.md`),
/// and the inserted text comes from the dictation's model in any case.
pub static PREVIEW_LANGUAGES: Lazy<Vec<String>> =
    Lazy::new(|| crate::catalog::model_languages(PREVIEW_MODEL_ID));

/// The setting for a dictation whose language DanyWhere detects.
const AUTOMATIC: &str = "auto";

/// Where one recording's preview comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    /// No words show while it records.
    None,
    /// The dictation's model streams and shows its own words.
    OwnModel,
    /// The preview's model shows them, told the dictation's `language`;
    /// `None` leaves the language to the preview's model, which detects it.
    BesideModel { language: Option<&'static str> },
}

/// Where the preview of a dictation comes from: `beside_model` is its
/// profile's setting, `model_streams` what its model says,
/// `selected_language` the language it is dictated in, `spoken_languages`
/// the languages its profile names, and `ready` whether the preview's model
/// can show words now ([`PreviewEngine::ready`]).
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
    spoken_languages: &[String],
    ready: bool,
) -> PreviewSource {
    if model_streams {
        return PreviewSource::OwnModel;
    }
    if !beside_model || overlay_style != OverlayStyle::Live || !ready {
        return PreviewSource::None;
    }
    match preview_language(selected_language, spoken_languages) {
        Some(language) => PreviewSource::BesideModel { language },
        None => PreviewSource::None,
    }
}

/// What the preview's model is told for a dictation in `selected_language`
/// (a code such as `de`, `de-DE` or `en_US`, or `auto`) by a profile that
/// names `spoken_languages`: `Some(Some(language))` for a language it shows
/// words for, `Some(None)` when it finds the language itself, `None` when
/// the dictation gets no preview from it.
///
/// With `auto` the preview's model detects the language, which it does as
/// well as with the language named (measured for German and English). It
/// runs when one of the languages the profile names is one it shows words
/// for, whatever else the profile names; a profile that names none has not
/// said what it dictates in.
pub fn preview_language(
    selected_language: &str,
    spoken_languages: &[String],
) -> Option<Option<&'static str>> {
    if selected_language.trim().eq_ignore_ascii_case(AUTOMATIC) {
        let one_shown = spoken_languages
            .iter()
            .any(|language| shown_language(language).is_some());
        return one_shown.then_some(None);
    }
    shown_language(selected_language).map(Some)
}

/// The language of [`PREVIEW_LANGUAGES`] that `code` names (`de`, `de-DE`,
/// `en_US`, `no` for `nb`); only the primary language as a whole counts.
fn shown_language(code: &str) -> Option<&'static str> {
    let primary = code
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if primary.is_empty() {
        return None;
    }
    let identity = crate::catalog::language_identity(&primary);
    PREVIEW_LANGUAGES
        .iter()
        .find(|language| **language == identity)
        .map(String::as_str)
}

/// Why the preview's model can't show a dictation's words now. The settings
/// say so under the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewUnavailable {
    /// This computer doesn't run the helper: an Intel Mac, or a processor
    /// without the instructions the helper is built for.
    NotThisComputer,
    /// This build has no helper.
    NoHelper,
    /// The dictation's language is none the preview's model shows words
    /// for ([`PREVIEW_LANGUAGES`]).
    OtherLanguage,
    /// The preview's model isn't downloaded.
    NoModel,
    /// The helper hasn't run with this model on this system yet: its first
    /// start compiles for half a minute, which no dictation should wait
    /// for. A preparation in the background does it.
    NotPrepared,
    /// The helper keeps failing to start or to load the model.
    Failing,
}

/// Why a dictation in `selected_language`, by a profile that names
/// `spoken_languages`, gets no words from the preview's model, for the
/// settings to say under the switch; `None` when it does. `ready` is the
/// preview's own answer ([`PreviewEngine::ready`]).
///
/// What a user can do nothing about comes first (the computer, the build),
/// then the language, then what a download or a little waiting changes: no
/// one should download the model for a language it shows no words for.
pub fn why_no_preview(
    selected_language: &str,
    spoken_languages: &[String],
    ready: Result<(), PreviewUnavailable>,
) -> Option<PreviewUnavailable> {
    let other_language = preview_language(selected_language, spoken_languages).is_none();
    match ready {
        Err(reason @ (PreviewUnavailable::NotThisComputer | PreviewUnavailable::NoHelper)) => {
            Some(reason)
        }
        _ if other_language => Some(PreviewUnavailable::OtherLanguage),
        ready => ready.err(),
    }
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

    /// Begins the preview of one recording spoken in `language` (`None`:
    /// the preview's model finds it); `text` gets every change. Returns at
    /// once: a model that still loads shows the words a little later, none
    /// are lost. `None` when no preview can run now: the recording goes on
    /// without one.
    fn begin(&self, language: Option<&str>, text: PreviewSink) -> Option<Box<dyn PreviewStream>>;

    /// DanyWhere: whether a preview begun now would hand the recording to
    /// a server (`speech_server::PreviewThroughServer`). Cheap, and it
    /// starts nothing: a hold shortcut alone's recording asks it before
    /// it holds the audio back until its hold time.
    fn goes_to_server(&self) -> bool {
        false
    }

    /// DanyWhere: this computer's own preview, where this one may hand a
    /// recording to a server (`speech_server::PreviewThroughServer`): a
    /// recording this computer transcribes is previewed with it alone.
    /// `None` where this preview asks no server.
    fn on_this_computer(&self) -> Option<&dyn PreviewEngine> {
        None
    }

    /// Has the preview's model run once without showing anything, so that
    /// it is in memory again before the next dictation
    /// ([`SpeechEngine::rewarm`]). Asked for when something large was loaded
    /// beside it (the local post-processing model): on a computer short of
    /// memory that pages the idle preview's model out, and the next
    /// dictation's first words would wait until it is read back. While a
    /// recording's preview runs it waits for that recording's end; a
    /// preview that holds no model has nothing to do. Returns at once.
    fn rewarm(&self);

    /// Lets the preview's model go, as the dictation's model is let go
    /// after its time without use.
    fn unload(&self);
}

/// One recording's preview. Dropping it ends the preview: the recording is
/// over or cancelled, and nothing more is shown.
pub trait PreviewStream: Send {
    /// Takes the recording's next samples (16 kHz mono). Never waits.
    fn feed(&mut self, pcm: &[f32]);

    /// Whether the recording's samples leave this computer for a DanyWhere
    /// server, which shows the words (`speech_server`); History says so of
    /// the dictation. Not so for a preview of this computer's own.
    fn through_server(&self) -> bool {
        false
    }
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
    /// A rewarm asked for while a recording's preview ran: made up for when
    /// that preview ends ([`PreviewEngine::rewarm`]). Its lock is held while
    /// the engine is asked and while a preview ends, so that neither misses
    /// the other.
    owed: Arc<Mutex<bool>>,
}

impl ModelPreview {
    /// The preview that holds its model in `engine`, on what `host` says of
    /// the computer and the app. Nothing starts before the first dictation
    /// it previews.
    pub fn new(engine: Arc<dyn SpeechEngine>, host: Arc<dyn PreviewHost>) -> Self {
        Self {
            engine,
            host,
            owed: Arc::default(),
        }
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

    fn begin(&self, language: Option<&str>, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        let model = self.usable_model().ok()?;
        if !self.engine.load(&model) {
            return None;
        }
        let shown = Mutex::new(PreviewText::default());
        let stream = self.engine.begin_stream(
            &StreamRequest {
                language: language.map(str::to_string),
            },
            Box::new(move |update| {
                let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
                shown.apply(update);
                text(shown.committed.as_str(), shown.tentative.as_str());
            }),
        )?;
        Some(Box::new(ModelStream {
            stream: Some(stream),
            engine: Arc::clone(&self.engine),
            owed: Arc::clone(&self.owed),
        }))
    }

    fn rewarm(&self) {
        let mut owed = self.owed.lock().unwrap_or_else(PoisonError::into_inner);
        // While a recording's preview runs the model is in use and the
        // engine leaves it alone: what the load beside it pushed out comes
        // due once that preview has ended.
        *owed = self.engine.rewarm() == Rewarm::Streaming;
    }

    fn unload(&self) {
        self.engine.unload();
    }
}

/// One recording's preview in the engine.
struct ModelStream {
    /// `None` only while it is dropped.
    stream: Option<Box<dyn SpeechStream>>,
    engine: Arc<dyn SpeechEngine>,
    owed: Arc<Mutex<bool>>,
}

impl PreviewStream for ModelStream {
    fn feed(&mut self, pcm: &[f32]) {
        if let Some(stream) = self.stream.as_mut() {
            stream.feed(pcm);
        }
    }
}

impl Drop for ModelStream {
    fn drop(&mut self) {
        let mut owed = self.owed.lock().unwrap_or_else(PoisonError::into_inner);
        // The stream first: the engine warms nothing up beside it.
        self.stream = None;
        if std::mem::take(&mut *owed) {
            let _ = self.engine.rewarm();
        }
    }
}

/// Whether the preview beside the model is switched on anywhere: in the
/// values in use, the defaults or a profile. Nothing is prepared for it
/// while it is off everywhere (`danywhere_transcription::speech_prepare`).
pub fn wanted_anywhere(settings: &crate::settings::AppSettings) -> bool {
    settings.live_preview_beside_model
        || crate::profiles::default_values(settings).live_preview_beside_model
        || settings
            .profiles
            .iter()
            .any(|profile| profile.values.live_preview_beside_model)
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{PreviewEngine, PreviewHost, PreviewSink, PreviewStream, PreviewUnavailable};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    #[derive(Default)]
    struct Seen {
        unavailable: Option<PreviewUnavailable>,
        languages: Vec<Option<String>>,
        samples: usize,
        ended: usize,
        unloads: usize,
        rewarms: usize,
        sink: Option<PreviewSink>,
        through_server: bool,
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

        /// From now on its streams say that they run in a DanyWhere server,
        /// which gets the recording for them.
        pub fn run_in_a_server(&self) {
            self.seen().through_server = true;
        }

        /// The language of every stream begun, in order; `None` for one
        /// left to the preview's model.
        pub fn languages(&self) -> Vec<Option<String>> {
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

        /// How often the model was asked to run once again.
        pub fn rewarms(&self) -> usize {
            self.seen().rewarms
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

        fn begin(
            &self,
            language: Option<&str>,
            text: PreviewSink,
        ) -> Option<Box<dyn PreviewStream>> {
            let mut seen = self.seen();
            if seen.unavailable.is_some() {
                return None;
            }
            seen.languages.push(language.map(str::to_string));
            seen.sink = Some(text);
            Some(Box::new(RecordingStream(Arc::clone(&self.0))))
        }

        fn goes_to_server(&self) -> bool {
            self.seen().through_server
        }

        fn rewarm(&self) {
            self.seen().rewarms += 1;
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

        fn through_server(&self) -> bool {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .through_server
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

    #[test]
    fn the_preview_is_wanted_when_the_defaults_or_a_profile_have_it_on() {
        let factory = crate::settings::get_default_settings();
        assert!(wanted_anywhere(&factory), "on out of the box");

        let mut off = factory.clone();
        off.live_preview_beside_model = false;
        let mut off_defaults = crate::profiles::default_values(&off);
        off_defaults.live_preview_beside_model = false;
        off.default_values = Some(off_defaults);
        assert!(!wanted_anywhere(&off), "off everywhere");

        let mut in_use = off.clone();
        in_use.live_preview_beside_model = true;
        assert!(wanted_anywhere(&in_use));

        let mut by_default = off.clone();
        let mut defaults = crate::profiles::default_values(&by_default);
        defaults.live_preview_beside_model = true;
        by_default.default_values = Some(defaults);
        assert!(wanted_anywhere(&by_default));

        let mut in_a_profile = off.clone();
        let work = crate::profiles::profile_for_test(&in_a_profile, "work", "Work", |values| {
            values.live_preview_beside_model = true;
        });
        in_a_profile.profiles.push(work);
        assert!(wanted_anywhere(&in_a_profile));
    }
    use crate::speech_engine::testing::RecordingEngine;
    use std::sync::{Arc, Mutex};

    // preview_source

    /// A dictation with the setting on, the live overlay and a model that
    /// doesn't stream, while the preview's model can show words.
    fn beside_model(language: &str) -> PreviewSource {
        preview_source(true, OverlayStyle::Live, false, language, &[], true)
    }

    fn spoken(languages: &[&str]) -> Vec<String> {
        languages
            .iter()
            .map(|language| language.to_string())
            .collect()
    }

    #[test]
    fn the_previews_model_shows_a_german_or_english_dictation_beside_a_model_that_does_not_stream()
    {
        for language in ["de", "de-DE", "DE_at"] {
            assert_eq!(
                beside_model(language),
                PreviewSource::BesideModel {
                    language: Some("de")
                },
                "{language}"
            );
        }
        for language in ["en", "en-US", "en-GB"] {
            assert_eq!(
                beside_model(language),
                PreviewSource::BesideModel {
                    language: Some("en")
                },
                "{language}"
            );
        }
    }

    #[test]
    fn the_previews_languages_are_the_ones_the_catalog_lists_for_its_model() {
        // Nemotron Streaming 3.5: 28 languages, some in two variants
        // (`es-US`, `es-ES`), each once.
        assert_eq!(PREVIEW_LANGUAGES.len(), 28, "{:?}", &PREVIEW_LANGUAGES[..]);
        for language in ["de", "en", "es", "fr", "it", "pt", "nb", "zh", "et"] {
            assert!(
                PREVIEW_LANGUAGES.iter().any(|shown| *shown == language),
                "{language}"
            );
        }
        assert!(!PREVIEW_LANGUAGES.iter().any(|shown| *shown == "sl"));
    }

    #[test]
    fn a_dictation_in_any_of_its_languages_is_previewed_in_that_language() {
        for (language, told) in [
            ("es", "es"),
            ("es-ES", "es"),
            ("es_MX", "es"),
            ("fr-FR", "fr"),
            ("no", "nb"),
            ("zh-Hans", "zh"),
        ] {
            assert_eq!(
                beside_model(language),
                PreviewSource::BesideModel {
                    language: Some(told)
                },
                "{language}"
            );
        }
    }

    #[test]
    fn another_language_or_none_shows_what_it_showed_before() {
        // "den" and "eng" are no German or English codes: only the primary
        // language as a whole counts. Slovenian is none of the model's.
        for language in ["", "sl", "sl-SI", "den", "eng"] {
            assert_eq!(beside_model(language), PreviewSource::None, "{language:?}");
        }
    }

    #[test]
    fn an_automatic_dictation_is_previewed_when_its_profile_speaks_only_languages_it_shows() {
        // The preview's model finds the language itself: it is told none.
        for languages in [&["de"][..], &["en-US"], &["de", "en"], &["en", "de-AT"]] {
            for automatic in ["auto", "Auto", " auto "] {
                assert_eq!(
                    preview_source(
                        true,
                        OverlayStyle::Live,
                        false,
                        automatic,
                        &spoken(languages),
                        true
                    ),
                    PreviewSource::BesideModel { language: None },
                    "{automatic:?} {languages:?}"
                );
            }
        }
    }

    #[test]
    fn an_automatic_dictation_is_previewed_when_its_profile_speaks_one_of_its_languages() {
        // A profile that also names a language the model doesn't know still
        // gets the preview: the inserted text comes from the dictation's
        // model in any case.
        for languages in [
            &["de", "en", "es"][..],
            &["fr"],
            &["de", "fr"],
            &["sl", "de"],
        ] {
            assert_eq!(
                preview_source(
                    true,
                    OverlayStyle::Live,
                    false,
                    "auto",
                    &spoken(languages),
                    true
                ),
                PreviewSource::BesideModel { language: None },
                "{languages:?}"
            );
        }
    }

    #[test]
    fn an_automatic_dictation_in_other_languages_or_unknown_ones_shows_what_it_showed_before() {
        // A profile without languages has not said what it speaks.
        for languages in [&[][..], &["sl"], &["sl", "xx"]] {
            assert_eq!(
                preview_source(
                    true,
                    OverlayStyle::Live,
                    false,
                    "auto",
                    &spoken(languages),
                    true
                ),
                PreviewSource::None,
                "{languages:?}"
            );
        }
    }

    #[test]
    fn a_fixed_language_counts_whatever_the_profile_speaks() {
        assert_eq!(
            preview_source(
                true,
                OverlayStyle::Live,
                false,
                "de",
                &spoken(&["fr", "pl"]),
                true
            ),
            PreviewSource::BesideModel {
                language: Some("de")
            }
        );
    }

    #[test]
    fn without_the_setting_a_model_that_does_not_stream_has_no_preview() {
        assert_eq!(
            preview_source(false, OverlayStyle::Live, false, "de", &[], true),
            PreviewSource::None
        );
    }

    #[test]
    fn the_setting_counts_in_every_build() {
        // The trial took its switch from the environment, and only in the
        // test builds: now the profile's setting decides, and nothing else.
        assert_eq!(
            preview_source(true, OverlayStyle::Live, false, "de", &[], true),
            PreviewSource::BesideModel {
                language: Some("de")
            }
        );
    }

    #[test]
    fn a_preview_that_cannot_run_leaves_the_dictation_as_it_was() {
        // Decided before anything shows: no live overlay without words.
        assert_eq!(
            preview_source(true, OverlayStyle::Live, false, "de", &[], false),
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
                        preview_source(beside, style, true, "de-DE", &[], ready),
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
                preview_source(true, style, false, "de", &[], true),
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
            assert!(
                preview.begin(Some("de"), no_text()).is_none(),
                "case {missing}"
            );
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
        let mut stream = preview
            .begin(Some("en"), no_text())
            .expect("a preview begins");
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
        let _stream = preview.begin(Some("de"), sink).expect("a preview begins");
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
            let _stream = preview.begin(Some("de"), sink).expect("a preview begins");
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
        assert!(preview.begin(Some("de"), no_text()).is_none());
    }

    #[test]
    fn a_preview_without_a_language_leaves_it_to_the_model() {
        let (preview, engine, _host) = preview();
        let _stream = preview.begin(None, no_text()).expect("a preview begins");
        assert_eq!(engine.requests(), vec![StreamRequest { language: None }]);
    }

    #[test]
    fn unloading_the_preview_lets_the_engines_model_go() {
        let (preview, engine, _host) = preview();
        preview.unload();
        assert_eq!(engine.unloads(), 1);
    }

    // Something large loaded beside the preview's model (the local
    // post-processing model on a Mac with 16 GB) pages it out, and the next
    // dictation's first words then wait 2 to 7 s for it. The preview has
    // its model run once in between, never beside a recording's preview.

    #[test]
    fn warming_the_preview_up_again_has_its_held_model_run_once() {
        let (preview, engine, _host) = preview();
        drop(
            preview
                .begin(Some("de"), no_text())
                .expect("a preview begins"),
        );
        preview.rewarm();
        assert_eq!(engine.rewarms(), 1);
    }

    #[test]
    fn a_preview_that_holds_no_model_has_nothing_to_warm_up_again() {
        let (preview, engine, _host) = preview();
        preview.rewarm();
        assert_eq!(engine.rewarms(), 0);
        assert!(engine.loads().is_empty(), "and it starts nothing for it");
        // Nothing is owed either: the first recording's end warms nothing.
        drop(
            preview
                .begin(Some("de"), no_text())
                .expect("a preview begins"),
        );
        assert_eq!(engine.rewarms(), 0);
    }

    #[test]
    fn warming_up_again_waits_for_the_end_of_a_running_recordings_preview() {
        let (preview, engine, _host) = preview();
        let stream = preview
            .begin(Some("de"), no_text())
            .expect("a preview begins");
        preview.rewarm();
        assert_eq!(engine.rewarms(), 0, "nothing cuts into the running preview");
        drop(stream);
        assert_eq!(engine.rewarms(), 1, "made up for when the recording ended");
        // Once: the next recording's end owes nothing.
        drop(
            preview
                .begin(Some("de"), no_text())
                .expect("a preview begins"),
        );
        assert_eq!(engine.rewarms(), 1);
    }

    #[test]
    fn asked_again_before_the_recording_ends_the_preview_is_warmed_up_once() {
        let (preview, engine, _host) = preview();
        let stream = preview
            .begin(Some("de"), no_text())
            .expect("a preview begins");
        preview.rewarm();
        preview.rewarm();
        drop(stream);
        assert_eq!(engine.rewarms(), 1);
    }

    #[test]
    fn a_model_let_go_before_the_recording_ended_is_not_warmed_up_again() {
        let (preview, engine, _host) = preview();
        let stream = preview
            .begin(Some("de"), no_text())
            .expect("a preview begins");
        preview.rewarm();
        preview.unload();
        drop(stream);
        assert_eq!(engine.rewarms(), 0);
    }

    // why_no_preview

    #[test]
    fn a_language_the_preview_shows_no_words_for_is_said_so() {
        // Else someone who dictates in Slovenian switches it on and nothing
        // happens, without a word.
        for (selected, languages) in [
            ("sl", &[][..]),
            ("sl-SI", &["de"]),
            ("auto", &["sl"]),
            ("auto", &[]),
        ] {
            assert_eq!(
                why_no_preview(selected, &spoken(languages), Ok(())),
                Some(PreviewUnavailable::OtherLanguage),
                "{selected} {languages:?}"
            );
        }
    }

    #[test]
    fn a_dictation_that_gets_its_preview_has_nothing_to_say() {
        assert_eq!(why_no_preview("de", &[], Ok(())), None);
        assert_eq!(why_no_preview("auto", &spoken(&["de", "en"]), Ok(())), None);
        assert_eq!(why_no_preview("es", &[], Ok(())), None);
        assert_eq!(
            why_no_preview("auto", &spoken(&["de", "en", "es"]), Ok(())),
            None
        );
    }

    #[test]
    fn the_computer_and_the_build_come_before_the_language_and_the_language_before_the_rest() {
        let slovenian = |ready| why_no_preview("sl", &[], ready);
        for first in [
            PreviewUnavailable::NotThisComputer,
            PreviewUnavailable::NoHelper,
        ] {
            assert_eq!(slovenian(Err(first)), Some(first));
        }
        // No one should download the model, or wait for its preparation,
        // for a language it shows no words for.
        for later in [
            PreviewUnavailable::NoModel,
            PreviewUnavailable::NotPrepared,
            PreviewUnavailable::Failing,
        ] {
            assert_eq!(
                slovenian(Err(later)),
                Some(PreviewUnavailable::OtherLanguage),
                "{later:?}"
            );
            // In a language it shows, that reason is the one to say.
            assert_eq!(why_no_preview("en", &[], Err(later)), Some(later));
        }
    }

    #[test]
    fn the_reason_goes_to_the_frontend_in_snake_case() {
        for (reason, name) in [
            (PreviewUnavailable::NotThisComputer, "not_this_computer"),
            (PreviewUnavailable::NoHelper, "no_helper"),
            (PreviewUnavailable::OtherLanguage, "other_language"),
            (PreviewUnavailable::NoModel, "no_model"),
            (PreviewUnavailable::NotPrepared, "not_prepared"),
            (PreviewUnavailable::Failing, "failing"),
        ] {
            assert_eq!(
                serde_json::to_value(reason).unwrap(),
                serde_json::json!(name)
            );
        }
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

        let mut stream = preview.begin(Some("de"), sink).expect("the fake begins");
        stream.feed(&[0.0; 512]);
        stream.feed(&[0.0; 256]);
        assert!(preview.show("Heute", " prüfen"));
        drop(stream);
        assert!(!preview.show("too", "late"), "the stream has ended");

        assert_eq!(preview.languages(), vec![Some("de".to_string())]);
        assert_eq!(preview.samples(), 768);
        assert_eq!(preview.ended(), 1);
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), " prüfen".to_string())]
        );
    }

    #[test]
    fn the_recording_preview_counts_how_often_it_was_warmed_up_again() {
        let preview = RecordingPreview::default();
        assert_eq!(preview.rewarms(), 0);
        preview.rewarm();
        preview.rewarm();
        assert_eq!(preview.rewarms(), 2);
    }

    #[test]
    fn a_recording_preview_made_unavailable_begins_nothing() {
        let preview = RecordingPreview::default();
        preview.make_unavailable(PreviewUnavailable::NoModel);
        assert_eq!(preview.ready(), Err(PreviewUnavailable::NoModel));
        assert!(preview.begin(Some("de"), no_text()).is_none());
        assert!(preview.languages().is_empty());
    }
}
