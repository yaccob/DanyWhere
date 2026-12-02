//! DanyWhere: the catalog's word on what a loaded model can do.
//!
//! Lives with the engine because it corrects the engine's own report
//! (`transcribe_cpp::Capabilities`); the catalog it consults is core.

/// Corrects the capabilities the engine reports for a loaded model with what
/// the catalog states for the same variant. The engine only sees the file;
/// for older files (e.g. the legacy Whisper `.bin`s) it guesses from the
/// architecture and can claim features the model was never trained for.
/// Variants the catalog does not know keep the engine's answer.
pub fn reconcile_capabilities(variant: &str, caps: &mut transcribe_cpp::Capabilities) {
    if let Some(known) = danywhere_core::catalog::known_capabilities(variant) {
        caps.supports_translate = known.translate;
        caps.supports_streaming = known.streaming;
        caps.supports_language_detect = known.language_detection;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_caps(translate: bool) -> transcribe_cpp::Capabilities {
        transcribe_cpp::Capabilities {
            native_sample_rate: 16000,
            languages: vec!["de".into(), "en".into()],
            translate_target_languages: Vec::new(),
            max_timestamp_kind: Default::default(),
            supports_language_detect: true,
            supports_translate: translate,
            supports_streaming: false,
            supports_spec_decode: false,
            max_audio_ms: 0,
        }
    }

    #[test]
    fn the_catalog_overrules_a_wrong_translate_claim() {
        // The engine claims translation for the legacy Whisper Turbo .bin; a
        // translate task then drops whole passages (reproduced 2026-10-24).
        let mut caps = engine_caps(true);
        reconcile_capabilities("whisper-large-v3-turbo", &mut caps);
        assert!(!caps.supports_translate);
    }

    #[test]
    fn catalogued_translation_support_is_kept() {
        let mut caps = engine_caps(true);
        reconcile_capabilities("whisper-medium", &mut caps);
        assert!(caps.supports_translate);
    }

    #[test]
    fn unknown_variants_keep_what_the_engine_reports() {
        let mut caps = engine_caps(true);
        let before = caps.clone();
        reconcile_capabilities("some-custom-model", &mut caps);
        assert_eq!(caps, before);
    }
}
