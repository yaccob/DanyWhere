//! DanyWhere: where a recording's live preview comes from (a trial, user,
//! 2026-12-06). So far only a model that streams shows words while the
//! recording runs, and its stream also writes the text that is inserted.
//! The trial adds a second way: a streaming model of its own in a helper
//! process (`danywhere-live-host`, on Sharplight) shows the words, whatever
//! model the dictation uses, and that model still writes the inserted text.
//!
//! This module decides ([`PreviewChoice::choose`], [`preview_source`]),
//! keeps the preview's text ([`PreviewText`]) and holds the port
//! ([`PreviewEngine`]). The transcription adapter runs the helper
//! (`danywhere_transcription::preview_host`) and feeds it beside the
//! dictation's model (`transcription::preview`).
//!
//! Only the test builds (Dev, NoAX) honour the switch, as with
//! [`crate::test_audio`]: the helper is built against a Sharplight state
//! that is in no published version, so no release can ship it.

use crate::settings::OverlayStyle;
use crate::test_audio::TEST_BUILD_IDENTIFIERS;

/// The switch: [`HELPER_VALUE`] takes the preview from the helper process.
pub const LIVE_PREVIEW_ENV: &str = "DANYWHERE_LIVE_PREVIEW";

/// The switch's value for the helper process.
pub const HELPER_VALUE: &str = "sharplight";

/// The absolute path of the helper's executable (`danywhere-live-host`).
pub const LIVE_PREVIEW_HOST_ENV: &str = "DANYWHERE_LIVE_PREVIEW_HOST";

/// Optional: the absolute path of the GGUF file the helper loads, instead
/// of the installed [`PREVIEW_MODEL_ID`].
pub const LIVE_PREVIEW_MODEL_ENV: &str = "DANYWHERE_LIVE_PREVIEW_MODEL";

/// The catalog's model the helper loads: Nemotron Streaming 3.5, the file
/// the offer downloads.
pub const PREVIEW_MODEL_ID: &str =
    "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";

/// The languages the helper shows a preview for. Sharplight's Nemotron
/// needs its language named, and the trial was measured in these two only.
pub const HELPER_LANGUAGES: [&str; 2] = ["de", "en"];

/// Which engine a build shows its previews with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewChoice {
    /// The dictation's own model, when it streams: the way of every
    /// release.
    #[default]
    OwnModel,
    /// A streaming model of its own in the helper process, beside whatever
    /// model the dictation uses.
    Helper,
}

impl PreviewChoice {
    /// What a build with bundle `identifier` makes of the switch's `value`:
    /// the helper only in a test build, and only when the switch names it.
    pub fn choose(identifier: &str, value: Option<&str>) -> PreviewChoice {
        let names_helper =
            value.is_some_and(|value| value.trim().eq_ignore_ascii_case(HELPER_VALUE));
        if names_helper && TEST_BUILD_IDENTIFIERS.contains(&identifier) {
            PreviewChoice::Helper
        } else {
            PreviewChoice::OwnModel
        }
    }
}

/// Where one recording's preview comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    /// No words show while it records.
    None,
    /// The dictation's model streams and shows its own words.
    OwnModel,
    /// The helper shows them, told the dictation's `language`.
    Helper { language: &'static str },
}

/// Where the preview of a dictation comes from: `model_streams` is what its
/// model says, `selected_language` the language it is dictated in.
///
/// A model that streams always shows its own words: its stream also writes
/// the inserted text, and the helper beside it would hold a streaming model
/// a second time (the same one, when the dictation's model is the
/// preview's). The helper runs only where its words are seen (the live
/// overlay) and only in a language it was measured in.
pub fn preview_source(
    choice: PreviewChoice,
    overlay_style: OverlayStyle,
    model_streams: bool,
    selected_language: &str,
) -> PreviewSource {
    if model_streams {
        return PreviewSource::OwnModel;
    }
    if choice != PreviewChoice::Helper || overlay_style != OverlayStyle::Live {
        return PreviewSource::None;
    }
    match helper_language(selected_language) {
        Some(language) => PreviewSource::Helper { language },
        None => PreviewSource::None,
    }
}

/// The language the helper is told for a dictation in `selected_language`
/// (a code such as `de`, `de-DE` or `en_US`); `None` for a language it
/// shows no preview for, and for `auto`: Sharplight's Nemotron doesn't
/// find the language by itself.
fn helper_language(selected_language: &str) -> Option<&'static str> {
    let primary = selected_language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    HELPER_LANGUAGES
        .iter()
        .copied()
        .find(|language| *language == primary.as_str())
}

/// One change of a preview's text, as the helper's engine reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewUpdate {
    /// Confirmed text, to append; it keeps the whitespace that separates it
    /// from what came before.
    Final(String),
    /// The whole text after the last confirmed one; it may still change.
    Partial(String),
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
    pub fn apply(&mut self, update: PreviewUpdate) {
        match update {
            PreviewUpdate::Final(text) => {
                self.committed.push_str(&text);
                self.tentative.clear();
            }
            PreviewUpdate::Partial(text) => self.tentative = text,
        }
    }
}

/// Where a preview's text goes each time it changes: the confirmed text,
/// then the tentative one.
pub type PreviewSink = Box<dyn Fn(&str, &str) + Send>;

/// A preview engine beside the dictation's model.
pub trait PreviewEngine: Send + Sync {
    /// Begins the preview of one recording spoken in `language`; `text`
    /// gets every change. `None` when no preview can run now (the engine
    /// or its model is missing): the recording goes on without one.
    fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>>;
}

/// One recording's preview. Dropping it ends the preview: the recording is
/// over or cancelled, and nothing more is shown.
pub trait PreviewStream: Send {
    /// Takes the recording's next samples (16 kHz mono).
    fn feed(&mut self, pcm: &[f32]);
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{PreviewEngine, PreviewSink, PreviewStream};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    #[derive(Default)]
    struct Seen {
        languages: Vec<String>,
        samples: usize,
        ended: usize,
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
        fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
            let mut seen = self.seen();
            seen.languages.push(language.to_string());
            seen.sink = Some(text);
            Some(Box::new(RecordingStream(Arc::clone(&self.0))))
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
}

#[cfg(test)]
mod tests {
    use super::testing::RecordingPreview;
    use super::*;
    use std::sync::{Arc, Mutex};

    const DEV: &str = "com.pais.handy.dev";
    const NOAX: &str = "com.pais.handy.noax";
    const RELEASE: &str = "com.yaccob.danywhere";

    // PreviewChoice::choose

    #[test]
    fn the_test_builds_take_the_helper_when_the_switch_names_it() {
        for identifier in [DEV, NOAX] {
            for value in ["sharplight", " Sharplight ", "SHARPLIGHT"] {
                assert_eq!(
                    PreviewChoice::choose(identifier, Some(value)),
                    PreviewChoice::Helper,
                    "{identifier} with {value:?}"
                );
            }
        }
    }

    #[test]
    fn the_release_ignores_the_switch() {
        assert_eq!(
            PreviewChoice::choose(RELEASE, Some("sharplight")),
            PreviewChoice::OwnModel
        );
    }

    #[test]
    fn without_the_switch_or_with_another_value_the_model_shows_its_own_preview() {
        for value in [None, Some(""), Some("transcribe.cpp"), Some("1")] {
            assert_eq!(
                PreviewChoice::choose(DEV, value),
                PreviewChoice::OwnModel,
                "{value:?}"
            );
        }
    }

    // preview_source

    fn helper_for(language: &str) -> PreviewSource {
        preview_source(PreviewChoice::Helper, OverlayStyle::Live, false, language)
    }

    #[test]
    fn the_helper_shows_a_german_or_english_dictation_beside_a_model_that_does_not_stream() {
        for language in ["de", "de-DE", "DE_at"] {
            assert_eq!(
                helper_for(language),
                PreviewSource::Helper { language: "de" },
                "{language}"
            );
        }
        for language in ["en", "en-US", "en-GB"] {
            assert_eq!(
                helper_for(language),
                PreviewSource::Helper { language: "en" },
                "{language}"
            );
        }
    }

    #[test]
    fn another_language_or_none_gets_no_preview_from_the_helper() {
        // "den" and "eng" are no German or English codes: only the primary
        // language as a whole counts.
        for language in ["auto", "", "fr", "fr-FR", "zh-Hans", "den", "eng"] {
            assert_eq!(helper_for(language), PreviewSource::None, "{language:?}");
        }
    }

    #[test]
    fn a_model_that_streams_shows_its_own_preview_whatever_the_switch() {
        // So the streaming model is never loaded twice: once by the engine
        // that writes the text and once by the helper.
        for choice in [PreviewChoice::OwnModel, PreviewChoice::Helper] {
            for style in [
                OverlayStyle::Live,
                OverlayStyle::Minimal,
                OverlayStyle::None,
            ] {
                assert_eq!(
                    preview_source(choice, style, true, "de-DE"),
                    PreviewSource::OwnModel,
                    "{choice:?} {style:?}"
                );
            }
        }
    }

    #[test]
    fn the_helper_runs_only_for_the_live_overlay() {
        assert_eq!(
            preview_source(PreviewChoice::Helper, OverlayStyle::Live, false, "de"),
            PreviewSource::Helper { language: "de" }
        );
        // No one would see its words: the helper doesn't start.
        for style in [OverlayStyle::Minimal, OverlayStyle::None] {
            assert_eq!(
                preview_source(PreviewChoice::Helper, style, false, "de"),
                PreviewSource::None,
                "{style:?}"
            );
        }
    }

    #[test]
    fn without_the_switch_a_model_that_does_not_stream_has_no_preview() {
        assert_eq!(
            preview_source(PreviewChoice::OwnModel, OverlayStyle::Live, false, "de"),
            PreviewSource::None
        );
    }

    // PreviewText

    #[test]
    fn confirmed_text_is_appended_and_clears_the_tentative_text() {
        let mut text = PreviewText::default();
        text.apply(PreviewUpdate::Partial("Heute".to_string()));
        text.apply(PreviewUpdate::Final("Heute prüfen".to_string()));
        assert_eq!(
            text,
            PreviewText {
                committed: "Heute prüfen".to_string(),
                tentative: String::new(),
            }
        );
        // A later confirmed text keeps the space that separates it.
        text.apply(PreviewUpdate::Final(" wir".to_string()));
        assert_eq!(text.committed, "Heute prüfen wir");
    }

    #[test]
    fn tentative_text_is_replaced_and_keeps_its_leading_space() {
        let mut text = PreviewText::default();
        text.apply(PreviewUpdate::Final("Heute".to_string()));
        text.apply(PreviewUpdate::Partial(" prü".to_string()));
        text.apply(PreviewUpdate::Partial(" prüfen wir".to_string()));
        assert_eq!(
            text,
            PreviewText {
                committed: "Heute".to_string(),
                tentative: " prüfen wir".to_string(),
            }
        );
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

        let mut stream = preview.begin("de", sink).expect("the fake always begins");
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
}
