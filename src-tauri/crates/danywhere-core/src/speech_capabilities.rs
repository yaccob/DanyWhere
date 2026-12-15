//! DanyWhere: what a loaded speech model can do, in DanyWhere's own words
//! ([`Capabilities`]), and the port that settles it once the model is loaded
//! ([`CapabilityCheck`]).
//!
//! An engine reads what a model can do from its file, and for older files
//! (the legacy Whisper `.bin`s) it guesses from the architecture: it can
//! claim features the model was never trained for. The catalog knows the
//! models, so it has the last word wherever it knows the variant
//! ([`CatalogCheck`]). The engine supervisor asks the port after every load
//! of the transcription worker (transcribe.cpp); whoever reports a model's
//! capabilities without transcribe.cpp later asks the same port.

use serde::{Deserialize, Serialize};

/// What a loaded speech model can do, as the transcription reads it: which
/// languages it writes, and whether it translates, streams and detects the
/// language spoken. Nothing else of an engine's report is read anywhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// The languages the model writes, by the codes the model names them.
    pub languages: Vec<String>,
    /// It translates into English.
    pub supports_translate: bool,
    /// It decodes a recording while it runs (its own stream).
    pub supports_streaming: bool,
    /// It finds the language spoken itself.
    pub supports_language_detect: bool,
}

/// The port that says what a loaded model can do: what its engine
/// `reported`, settled for the model's `variant` (the id the engine reads
/// from the file).
pub trait CapabilityCheck: Send + Sync {
    fn settle(&self, variant: &str, reported: Capabilities) -> Capabilities;
}

/// The catalog's word on a loaded model: for a variant the catalog knows,
/// its translation, streaming and language detection replace the engine's
/// claims; the languages stay the engine's. A variant the catalog doesn't
/// know (a file of the person's own) keeps the engine's answer.
#[derive(Debug, Clone, Copy, Default)]
pub struct CatalogCheck;

impl CapabilityCheck for CatalogCheck {
    fn settle(&self, variant: &str, mut reported: Capabilities) -> Capabilities {
        if let Some(known) = crate::catalog::known_capabilities(variant) {
            reported.supports_translate = known.translate;
            reported.supports_streaming = known.streaming;
            reported.supports_language_detect = known.language_detection;
        }
        reported
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_caps(translate: bool) -> Capabilities {
        Capabilities {
            languages: vec!["de".into(), "en".into()],
            supports_language_detect: true,
            supports_translate: translate,
            supports_streaming: false,
        }
    }

    #[test]
    fn the_catalog_overrules_a_wrong_translate_claim() {
        // The engine claims translation for the legacy Whisper Turbo .bin; a
        // translate task then drops whole passages (reproduced 2026-10-24).
        let caps = CatalogCheck.settle("whisper-large-v3-turbo", engine_caps(true));
        assert!(!caps.supports_translate);
    }

    #[test]
    fn catalogued_translation_support_is_kept() {
        let caps = CatalogCheck.settle("whisper-medium", engine_caps(true));
        assert!(caps.supports_translate);
    }

    #[test]
    fn unknown_variants_keep_what_the_engine_reports() {
        let before = engine_caps(true);
        let caps = CatalogCheck.settle("some-custom-model", before.clone());
        assert_eq!(caps, before);
    }

    #[test]
    fn the_catalog_leaves_the_engines_languages() {
        let caps = CatalogCheck.settle("whisper-medium", engine_caps(false));
        assert_eq!(caps.languages, vec!["de".to_string(), "en".to_string()]);
    }
}
