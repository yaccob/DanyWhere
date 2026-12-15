//! The language a model is told: the user's language intent resolved
//! against the languages the model hears.

use danywhere_core::model_spec::{base_language, canonical_language_code, recognition_language};

/// Resolve the user's persisted language *intent* (`"auto"` or a language code)
/// into the language a given model will actually use.
///
/// The canonical coercion used on every transcription path: computed at the
/// point of use and **never written back** to settings, so the user's last
/// explicit intent survives switching to an incompatible model and back.
///
/// Matching is base-aware ([`base_language`]) and returns the model's own
/// *concrete* code, so a bare intent (`en`) resolves to the exact string the
/// engine's prompt table expects (`en-US`) for models that advertise full
/// BCP-47 locales.
///
/// `preferred_languages` (`spoken_languages`) only matters when the model can't
/// detect and the intent isn't usable: a single spoken language beats English.
pub fn effective_language(
    intent: &str,
    preferred_languages: &[String],
    supported_languages: &[String],
    supports_language_detection: bool,
) -> String {
    if supported_languages.is_empty() {
        return intent.to_string();
    }

    if intent != "auto" {
        if let Some(code) = supported_code(intent, supported_languages) {
            return code.clone();
        }
    }

    if supports_language_detection {
        return "auto".to_string();
    }

    // Model can't auto-detect and the intent isn't usable: fall back to a
    // concrete language so we never hand the engine "auto". The one language
    // they speak, if the model hears it; else English; else the model's first.
    if let [only] = preferred_languages {
        if let Some(code) = supported_code(only, supported_languages) {
            return code.clone();
        }
    }
    if let Some(en) = supported_languages
        .iter()
        .find(|language| base_language(language) == "en")
    {
        return en.clone();
    }
    recognition_language(&supported_languages[0]).to_string()
}

/// The model's own code for `language`, if it hears it.
pub(crate) fn supported_code<'a>(
    language: &str,
    supported_languages: &'a [String],
) -> Option<&'a String> {
    // Exact base first, then aliases: with both `no` and `nb` listed, `nb` must pick `nb`.
    supported_languages
        .iter()
        .find(|code| base_language(code) == base_language(language))
        .or_else(|| {
            supported_languages
                .iter()
                .find(|code| canonical_language_code(code) == canonical_language_code(language))
        })
}

#[cfg(test)]
mod tests {
    use super::super::test_support::catalog_model;
    use super::*;
    use danywhere_core::model_spec::{canonicalize_supported_languages, DiskStatus};

    #[test]
    fn test_effective_language_falls_back_to_canonical_chinese() {
        let languages = vec!["zh-Hant".to_string()];

        assert_eq!(effective_language("auto", &[], &languages, false), "zh");
    }

    #[test]
    fn test_effective_language_falls_back_to_the_one_preferred_language() {
        let languages = vec!["en".to_string(), "es-ES".to_string(), "de".to_string()];
        let spanish = vec!["es".to_string()];
        let several = vec!["es".to_string(), "de".to_string()];
        let unheard = vec!["ja".to_string()];

        // A model that must be told: the one language they speak.
        assert_eq!(
            effective_language("auto", &spanish, &languages, false),
            "es-ES"
        );
        // Several, or one the model doesn't hear: the English fallback.
        assert_eq!(
            effective_language("auto", &several, &languages, false),
            "en"
        );
        assert_eq!(
            effective_language("auto", &unheard, &languages, false),
            "en"
        );
        // A model that detects stays on auto; a usable intent still wins.
        assert_eq!(
            effective_language("auto", &spanish, &languages, true),
            "auto"
        );
        assert_eq!(effective_language("de", &spanish, &languages, false), "de");
    }

    #[test]
    fn test_effective_language_resolves_bare_intent_to_concrete_locale() {
        // A model advertising full BCP-47 locales (e.g. Nemotron Streaming):
        // a bare intent must resolve to the exact code the engine expects, not
        // be handed back as the bare form the prompt table may not contain.
        let languages = vec![
            "en-US".to_string(),
            "en-GB".to_string(),
            "es-ES".to_string(),
            "zh-CN".to_string(),
            "ja-JP".to_string(),
        ];

        assert_eq!(effective_language("en", &[], &languages, true), "en-US");
        assert_eq!(effective_language("es", &[], &languages, true), "es-ES");
        // `zh`/`ja` have no bare entry in this model's table; resolve to locale.
        assert_eq!(effective_language("zh", &[], &languages, true), "zh-CN");
        assert_eq!(effective_language("ja", &[], &languages, true), "ja-JP");
        // An unsupported intent still auto-detects when the model can.
        assert_eq!(effective_language("fr", &[], &languages, true), "auto");
    }

    #[test]
    fn nemotron_streaming_resolves_a_language_to_its_own_variant() {
        // The offered model whose languages carry a region. The picker saves
        // a bare language and the engine wants the model's exact code; of two
        // variants of one language the catalog's first is taken.
        let info = catalog_model("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/")
            .to_model_info(&DiskStatus::default());
        let languages = &info.supported_languages;
        assert_eq!(languages.len(), 32);
        assert!(info.supports_language_selection);
        assert!(info.supports_language_detection);
        for (intent, code) in [
            ("de", "de-DE"),
            ("en", "en-US"),
            ("es", "es-US"),
            ("fr", "fr-FR"),
            ("pt", "pt-BR"),
            ("zh", "zh-CN"),
            ("zh-Hant", "zh-CN"),
            ("no", "nb-NO"),
            ("hu", "hu-HU"),
        ] {
            assert_eq!(
                effective_language(intent, &[], languages, true),
                code,
                "{intent}"
            );
        }
        // A language it doesn't hear, such as Slovenian or Hebrew, is left to
        // its own detection, like Auto.
        for intent in ["auto", "sl", "he"] {
            assert_eq!(
                effective_language(intent, &[], languages, true),
                "auto",
                "{intent}"
            );
        }
    }

    #[test]
    fn test_effective_language_preserves_intent_across_model_code_variants() {
        assert_eq!(
            effective_language("no", &[], &["nb".to_string()], true),
            "nb"
        );
        assert_eq!(
            effective_language("nb", &[], &["no".to_string()], true),
            "no"
        );
        assert_eq!(
            effective_language("tl", &[], &["fil".to_string()], true),
            "fil"
        );
        assert_eq!(
            effective_language("fil", &[], &["tl".to_string()], true),
            "tl"
        );
        assert_eq!(
            effective_language("jv", &[], &["jw".to_string()], true),
            "jw"
        );
        assert_eq!(
            effective_language("he", &[], &["iw".to_string()], true),
            "iw"
        );
    }

    #[test]
    fn test_effective_language_prefers_exact_norwegian_code() {
        let languages = vec!["no".to_string(), "nb".to_string()];

        assert_eq!(effective_language("nb", &[], &languages, true), "nb");
        assert_eq!(effective_language("no", &[], &languages, true), "no");
    }

    #[test]
    fn test_canonicalize_supported_languages_collapses_chinese_scripts() {
        let languages = canonicalize_supported_languages(
            vec!["en", "zh", "zh-Hans", "zh-Hant", "yue"]
                .into_iter()
                .map(String::from)
                .collect(),
        );

        assert_eq!(languages, vec!["en", "zh", "yue"]);
    }
}
