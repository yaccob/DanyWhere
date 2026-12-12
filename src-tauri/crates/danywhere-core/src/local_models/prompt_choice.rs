//! Which language DanyWhere's factory prompt goes out in, per dictation
//! (user, 2026-12-04 19:34, question 1 of the pilot's report, answer "a"):
//! one of DanyWhere's own models gets it in the dictation's language where
//! the catalog's numbers say that model did better with the translation
//! than with the English text; everything else keeps the English text.
//!
//! What was measured goes with the model that computes, on every way to it
//! (user, 2026-12-12, on 303, and 312 a): the local model on this computer,
//! and a server's own model, which a tester signed in to DanyWhere's server
//! is post-processed with whatever the profile's provider is
//! (`post_process_place::own_model`).
//!
//! The translation goes out only when all of this holds:
//!
//! - the model that computes is one of DanyWhere's own, not a provider's
//!   (a cloud provider, or one a server hands the job on to); a server's
//!   model counts as the catalog's model of the same id, a model of the
//!   catalog's or one of its server models (`Catalog::server_models`);
//! - a prompt of the request is the factory prompt as it came
//!   (`factory_prompts::is_factory`); a prompt the user changed or wrote
//!   stays as it is;
//! - the speech recognition named the dictation's language (the language it
//!   was set to or detected, `Transcription::language`), normalized as
//!   `languages::normalize_language` does: Portuguese without a region is
//!   Brazilian Portuguese;
//! - the factory prompt has a translation into it (`factory_prompts`);
//! - the catalog measured the model in that language with both prompts, and
//!   the translation did better ([`better_than_english`]): the model cleans
//!   up reliably with it alone, or, where both texts or neither do, with
//!   clean-up and instructions together.
//!
//! The frame and the spoken instruction's block stay English, as before.

use super::languages::{normalize_language, ENGLISH};
use super::{Catalog, Measurement};
use crate::post_process_place::OwnModel;
use crate::settings::{AppSettings, LOCAL_MODEL_PROVIDER_ID};
use std::borrow::Cow;
use std::fmt;

/// A model's shares with one prompt in one dictation language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shares {
    pub cleanup: f64,
    pub instructions: f64,
}

impl Shares {
    fn of(measurement: &Measurement) -> Self {
        Self {
            cleanup: measurement.cleanup,
            instructions: measurement.instructions,
        }
    }
}

/// Why the factory prompt goes out in the language it does.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// The model that computes is a provider's, not one of DanyWhere's own.
    NotOwnModel,
    /// No prompt of the request is the factory prompt as it came.
    NoFactoryPrompt,
    /// The speech recognition named no language for the dictation.
    LanguageUnknown,
    /// The dictation is English, the factory prompt's own language.
    English,
    /// The factory prompt has no translation into the dictation's language.
    NoTranslation,
    /// The model wasn't measured in the language with both prompts.
    NotMeasured,
    /// The model did better with the translation.
    TranslationBetter { translated: Shares, english: Shares },
    /// The model did as well or better with the English text.
    EnglishNotWorse { translated: Shares, english: Shares },
}

/// The language the factory prompt goes out in, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptChoice {
    /// A normalized code; `en` for the English text.
    pub language: String,
    /// The model of DanyWhere's own the request goes to, when it goes to
    /// one: the local model's id, or the server's model's.
    pub model: Option<String>,
    /// The dictation's language, normalized, when known.
    pub dictation: Option<String>,
    pub why: Why,
}

impl PromptChoice {
    fn english(model: Option<&str>, dictation: Option<String>, why: Why) -> Self {
        Self {
            language: ENGLISH.to_string(),
            model: model.map(str::to_string),
            dictation,
            why,
        }
    }

    /// Whether the factory prompt goes out translated.
    pub fn translated(&self) -> bool {
        self.language != ENGLISH
    }
}

/// Whether the translation did better than the English text:
///
/// - Where the model cleans up reliably with only one of the two texts
///   ([`super::offer::cleans_up_reliably`], 13 of 16), that one. The
///   clean-up runs with every dictation, and the offer judges a model by the
///   text it is sent, so the other would make it unsuitable: Gemma 4 12B in
///   Slovenian, Brazilian Portuguese and Japanese cleans up 13 of 16 with the
///   translation and 12 with English, though it follows one instruction
///   fewer with it (user, 2026-12-04 23:14: 12B suitable in all 14 measured
///   languages).
/// - Else its shares of cleaned-up dictations and followed instructions
///   together are higher, so one dictation more cleaned up doesn't outweigh
///   far fewer instructions followed (Gemma 4 E4B in Japanese and Chinese in
///   the pilot). On a tie the English text stays.
pub fn better_than_english(translated: Shares, english: Shares) -> bool {
    let reliable = |shares: Shares| super::offer::cleans_up_reliably(shares.cleanup);
    if reliable(translated) != reliable(english) {
        return reliable(translated);
    }
    let sum = |shares: Shares| shares.cleanup + shares.instructions;
    sum(translated).total_cmp(&sum(english)).is_gt()
}

/// The language the factory prompt goes out in to the local model `model`
/// for a dictation in `dictation` (any code; `None`, `auto` or blank: not
/// known).
pub fn factory_prompt_language(
    catalog: &Catalog,
    model: &str,
    dictation: Option<&str>,
) -> PromptChoice {
    let Some(language) = dictation.and_then(normalize_language) else {
        return PromptChoice::english(Some(model), None, Why::LanguageUnknown);
    };
    let english = |why| PromptChoice::english(Some(model), Some(language.clone()), why);
    if language == ENGLISH {
        return english(Why::English);
    }
    if crate::factory_prompts::in_language(&language).is_none() {
        return english(Why::NoTranslation);
    }
    let (Some(translated), Some(original)) = (
        catalog.measurement(model, &language, &language),
        catalog.measurement(model, &language, ENGLISH),
    ) else {
        return english(Why::NotMeasured);
    };
    let (translated, original) = (Shares::of(translated), Shares::of(original));
    if better_than_english(translated, original) {
        PromptChoice {
            language: language.clone(),
            model: Some(model.to_string()),
            dictation: Some(language),
            why: Why::TranslationBetter {
                translated,
                english: original,
            },
        }
    } else {
        english(Why::EnglishNotWorse {
            translated,
            english: original,
        })
    }
}

/// The choice for one dictation with `settings` (its profile's values):
/// [`factory_prompt_language`] for the model of DanyWhere's own that
/// post-processes it (`post_process_place::own_model`: the local model the
/// settings choose, or the server's model), when a prompt of theirs is the
/// factory prompt as it came; English otherwise.
pub fn for_dictation(
    settings: &AppSettings,
    catalog: &Catalog,
    dictation: Option<&str>,
) -> PromptChoice {
    let model = match crate::post_process_place::own_model(settings) {
        None => {
            let dictation = dictation.and_then(normalize_language);
            return PromptChoice::english(None, dictation, Why::NotOwnModel);
        }
        Some(OwnModel::Local) => catalog
            .chosen(
                settings
                    .post_process_models
                    .get(LOCAL_MODEL_PROVIDER_ID)
                    .map(String::as_str),
            )
            .id
            .clone(),
        Some(OwnModel::Server { id }) => id,
    };
    let model = model.as_str();
    let has_factory_prompt = crate::prompt_library::requested(settings)
        .iter()
        .any(|prompt| crate::factory_prompts::is_factory(&prompt.prompt));
    if !has_factory_prompt {
        let dictation = dictation.and_then(normalize_language);
        return PromptChoice::english(Some(model), dictation, Why::NoFactoryPrompt);
    }
    factory_prompt_language(catalog, model, dictation)
}

/// `settings` with every factory prompt as it came in the library in the
/// language `choice` picked, so that the request and History's step carry
/// the text that goes out; `settings` themselves when it is English.
pub fn localized<'a>(settings: &'a AppSettings, choice: &PromptChoice) -> Cow<'a, AppSettings> {
    let text = match crate::factory_prompts::in_language(&choice.language) {
        Some(text) if choice.translated() => text,
        _ => return Cow::Borrowed(settings),
    };
    let mut localized = settings.clone();
    for prompt in &mut localized.post_process_prompts {
        if crate::factory_prompts::is_factory(&prompt.prompt) {
            prompt.prompt = text.to_string();
        }
    }
    Cow::Owned(localized)
}

/// The language a dictation with `settings` is expected in before the
/// speech recognition ran, for the warm-up, which reads the prompt while
/// the user speaks: the language the transcription is set to, else the
/// first the user picked in the setup; `None` when neither names one.
pub fn expected_dictation_language(settings: &AppSettings) -> Option<String> {
    normalize_language(&settings.selected_language).or_else(|| {
        settings
            .spoken_languages
            .iter()
            .find_map(|code| normalize_language(code))
    })
}

impl fmt::Display for PromptChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let language = self.dictation.as_deref().unwrap_or("?");
        let model = self.model.as_deref().unwrap_or("?");
        let pair = |shares: &Shares| {
            format!(
                "cleanup {:.2}, instructions {:.2}",
                shares.cleanup, shares.instructions
            )
        };
        match &self.why {
            Why::NotOwnModel => write!(
                f,
                "factory prompt in en: a provider's model, not one of DanyWhere's own"
            ),
            Why::NoFactoryPrompt => write!(
                f,
                "factory prompt in en: no prompt is the factory prompt as it came"
            ),
            Why::LanguageUnknown => {
                write!(f, "factory prompt in en: the dictation's language is unknown")
            }
            Why::English => write!(f, "factory prompt in en: the dictation is English"),
            Why::NoTranslation => write!(
                f,
                "factory prompt in en: no translation into {language} for {model}"
            ),
            Why::NotMeasured => write!(
                f,
                "factory prompt in en: {model} not measured in {language} with both prompts"
            ),
            Why::TranslationBetter {
                translated,
                english,
            } => write!(
                f,
                "factory prompt in {}: {model} did better with it in {language} ({} against {} with en)",
                self.language,
                pair(translated),
                pair(english)
            ),
            Why::EnglishNotWorse {
                translated,
                english,
            } => write!(
                f,
                "factory prompt in en: {model} did as well or better with it in {language} ({} against {} with {language})",
                pair(english),
                pair(translated)
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{bundled, parse};
    use super::*;
    use crate::factory_prompts;
    use crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;
    use crate::prompt_library::{self, PromptOrderEntry};
    use crate::settings::{get_default_settings, LLMPrompt};

    const FACTORY_ID: &str = "default_improve_transcriptions";

    /// Settings that post-process with `provider` and `model`, with the
    /// factory prompt active.
    fn with(provider: &str, model: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = provider.to_string();
        settings
            .post_process_models
            .insert(provider.to_string(), model.to_string());
        settings.post_process_prompt_order = vec![PromptOrderEntry::new(FACTORY_ID, true)];
        settings
    }

    fn own_prompt(settings: &mut AppSettings, text: &str) -> String {
        let id = "prompt_1795300000002".to_string();
        settings.post_process_prompts.push(LLMPrompt {
            id: id.clone(),
            name: "Eigener".to_string(),
            prompt: text.to_string(),
        });
        id
    }

    fn sent_texts(settings: &AppSettings) -> Vec<String> {
        prompt_library::requested(settings)
            .iter()
            .map(|prompt| prompt.prompt.clone())
            .collect()
    }

    fn language(choice: &PromptChoice) -> &str {
        choice.language.as_str()
    }

    /// Spanish with Gemma 4 12B gets the translation: it cleaned up 16 of 16
    /// dictations with it, 10 with English, and followed 11 of 12
    /// instructions with either.
    #[test]
    fn spanish_with_gemma_4_12b_gets_the_translation() {
        let choice = factory_prompt_language(bundled(), "gemma-4-12b", Some("es"));
        assert_eq!(language(&choice), "es");
        assert_eq!(
            choice.why,
            Why::TranslationBetter {
                translated: Shares {
                    cleanup: 1.0,
                    instructions: 0.9167
                },
                english: Shares {
                    cleanup: 0.625,
                    instructions: 0.9167
                },
            }
        );
        assert!(choice.translated());
    }

    /// The full series' choice per model and dictation language
    /// ([`better_than_english`]): the text with which alone the model cleans
    /// up reliably (Gemma 4 12B in Slovenian, Brazilian Portuguese and
    /// Japanese, Gemma 4 E4B in Russian: 13 of 16 with the translation, 12
    /// with English); else the translation where cleaned-up dictations and
    /// followed instructions together did better with it.
    #[test]
    fn each_model_gets_what_it_did_better_with_in_each_measured_language() {
        for (dictation, twelve_b, e4b) in [
            ("en", "en", "en"),
            ("de", "en", "de"),
            ("es", "es", "es"),
            ("fr", "fr", "fr"),
            ("pl", "pl", "pl"),
            ("ru", "en", "ru"),
            ("uk", "en", "uk"),
            ("hu", "hu", "hu"),
            ("sl", "sl", "sl"),
            ("pt-BR", "pt-BR", "en"),
            ("ar", "ar", "ar"),
            ("he", "he", "he"),
            ("ja", "ja", "ja"),
            ("zh", "zh", "zh"),
        ] {
            for (model, expected) in [("gemma-4-12b", twelve_b), ("gemma-4-e4b", e4b)] {
                let choice = factory_prompt_language(bundled(), model, Some(dictation));
                assert_eq!(language(&choice), expected, "{model} {dictation}: {choice}");
            }
        }
        // German with 12B: 16 of 16 cleaned up and 11 of 12 followed with
        // either text, so the English one stays.
        let german = factory_prompt_language(bundled(), "gemma-4-12b", Some("de"));
        assert!(
            matches!(german.why, Why::EnglishNotWorse { .. }),
            "{german}"
        );
    }

    fn shares(cleanup: f64, instructions: f64) -> Shares {
        Shares {
            cleanup,
            instructions,
        }
    }

    #[test]
    fn better_is_more_cleanup_and_instructions_together_and_a_tie_stays_english() {
        // One dictation more cleaned up doesn't outweigh far fewer
        // instructions, while neither text cleans up reliably.
        assert!(!better_than_english(
            shares(0.75, 0.1667),
            shares(0.6875, 0.4167)
        ));
        assert!(better_than_english(
            shares(0.6875, 0.4167),
            shares(0.75, 0.1667)
        ));
        assert!(!better_than_english(shares(1.0, 0.1), shares(0.875, 0.9)));
        assert!(better_than_english(shares(0.875, 0.9), shares(1.0, 0.1)));
        // Equal clean-up: the instructions decide.
        assert!(better_than_english(shares(1.0, 0.5833), shares(1.0, 0.5)));
        assert!(!better_than_english(shares(1.0, 0.5), shares(1.0, 0.5833)));
        assert!(!better_than_english(shares(1.0, 0.5), shares(1.0, 0.5)));
    }

    /// Where only one of the two texts cleans up reliably (13 of 16,
    /// `offer::cleans_up_reliably`), that one, whatever the instructions:
    /// the offer judges a model by the text it is sent, and the other would
    /// make it unsuitable. Gemma 4 12B in Slovenian: 13 of 16 cleaned up and
    /// 7 of 12 followed with the translation, 12 and 8 with English.
    #[test]
    fn the_text_with_which_alone_the_model_cleans_up_reliably_wins() {
        assert!(better_than_english(
            shares(0.8125, 0.5833),
            shares(0.75, 0.6667)
        ));
        assert!(!better_than_english(shares(0.75, 1.0), shares(0.8125, 0.0)));
        // Both reliable: the sum, as before.
        assert!(!better_than_english(
            shares(0.875, 0.1667),
            shares(0.8125, 0.4167)
        ));
        assert!(better_than_english(
            shares(0.8125, 0.4167),
            shares(0.875, 0.1667)
        ));
    }

    /// A test catalog with one model "m" and the measurements given as
    /// `(dictation, prompt, instructions, cleanup)`.
    fn catalog_with(measured: &[(&str, &str, f64, f64)]) -> Catalog {
        let mut text = String::from(
            "stand_ins = [\"en\"]\n[[model]]\nid = \"m\"\nname = \"m\"\nfamily = \"test\"\n\
             repo = \"test/m\"\nrevision = \"0000000000000000000000000000000000000000\"\n\
             file = \"m.gguf\"\n\
             sha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\n\
             download_bytes = 5000000000\nmemory_bytes = 6000000000\nmin_memory_gib = 15\n",
        );
        for (dictation, prompt, instructions, cleanup) in measured {
            text.push_str(&format!(
                "[[measurement]]\nmodel = \"m\"\ndictation = \"{dictation}\"\nprompt = \"{prompt}\"\n\
                 instructions = {instructions:?}\ncleanup = {cleanup:?}\nseconds = 1.0\n\
                 source = \"test\"\n"
            ));
        }
        parse(&text).unwrap_or_else(|problems| panic!("{problems}"))
    }

    /// Without both numbers, the English text: one prompt measured is no
    /// comparison, and a stand-in's numbers are none for this language.
    #[test]
    fn without_numbers_for_both_prompts_it_stays_english() {
        let only_english = catalog_with(&[("es", "en", 0.1, 0.1)]);
        let choice = factory_prompt_language(&only_english, "m", Some("es"));
        assert_eq!((language(&choice), &choice.why), ("en", &Why::NotMeasured));
        let only_translated = catalog_with(&[("es", "es", 0.9, 1.0)]);
        assert_eq!(
            factory_prompt_language(&only_translated, "m", Some("es")).why,
            Why::NotMeasured
        );
        let stand_in = catalog_with(&[("en", "en", 0.1, 0.1), ("de", "de", 0.9, 1.0)]);
        assert_eq!(
            factory_prompt_language(&stand_in, "m", Some("es")).why,
            Why::NotMeasured
        );
        assert_eq!(
            factory_prompt_language(bundled(), "unknown-model", Some("es")).why,
            Why::NotMeasured
        );
    }

    #[test]
    fn a_tie_keeps_the_english_text() {
        let tie = catalog_with(&[("es", "en", 0.5, 1.0), ("es", "es", 0.5, 1.0)]);
        let choice = factory_prompt_language(&tie, "m", Some("es"));
        assert_eq!(language(&choice), "en");
        assert!(matches!(choice.why, Why::EnglishNotWorse { .. }));
    }

    #[test]
    fn an_unknown_language_english_or_one_without_a_translation_stays_english() {
        for unknown in [None, Some("auto"), Some(""), Some("  ")] {
            let choice = factory_prompt_language(bundled(), "gemma-4-12b", unknown);
            assert_eq!(
                (language(&choice), &choice.why),
                ("en", &Why::LanguageUnknown),
                "{unknown:?}"
            );
        }
        let english = factory_prompt_language(bundled(), "gemma-4-12b", Some("en-US"));
        assert_eq!((language(&english), &english.why), ("en", &Why::English));
        // Italian has numbers nowhere and no translation.
        let italian = factory_prompt_language(bundled(), "gemma-4-12b", Some("it"));
        assert_eq!(
            (language(&italian), &italian.why),
            ("en", &Why::NoTranslation)
        );
        // Numbers without a translation are no reason either.
        let measured_elsewhere = catalog_with(&[("it", "en", 0.1, 0.1), ("it", "it", 0.9, 1.0)]);
        assert_eq!(
            factory_prompt_language(&measured_elsewhere, "m", Some("it")).why,
            Why::NoTranslation
        );
    }

    /// The speech recognition's codes come normalized: `es-MX` is Spanish,
    /// `zh-Hans` Chinese.
    #[test]
    fn the_dictations_language_is_normalized() {
        let mexican = factory_prompt_language(bundled(), "gemma-4-12b", Some("es-MX"));
        assert_eq!(
            (language(&mexican), mexican.dictation.as_deref()),
            ("es", Some("es"))
        );
        let chinese = factory_prompt_language(bundled(), "gemma-4-12b", Some("zh-Hans"));
        assert_eq!(language(&chinese), "zh");
    }

    /// Portuguese without a region, the code the speech recognition names
    /// for most models, counts as Brazilian Portuguese (user, 2026-12-05
    /// 00:36): Gemma 4 12B gets the text of `pt-BR.txt` (13 of 16 cleaned up
    /// and 11 of 12 followed with it, 12 and 12 with English), Gemma 4 E4B
    /// the English text, as for `pt-BR`. Portuguese of Portugal has neither
    /// a translation nor numbers of its own.
    #[test]
    fn portuguese_without_a_region_gets_the_brazilian_text() {
        for code in ["pt", "PT", "pt_BR", "pt-br", "pt-BR"] {
            let choice = factory_prompt_language(bundled(), "gemma-4-12b", Some(code));
            assert_eq!(
                (language(&choice), choice.dictation.as_deref(), &choice.why),
                (
                    "pt-BR",
                    Some("pt-BR"),
                    &Why::TranslationBetter {
                        translated: shares(0.8125, 0.9167),
                        english: shares(0.75, 1.0),
                    }
                ),
                "{code}"
            );
            let choice = factory_prompt_language(bundled(), "gemma-4-e4b", Some(code));
            assert_eq!(
                (language(&choice), choice.dictation.as_deref()),
                ("en", Some("pt-BR")),
                "{code}"
            );
            assert!(
                matches!(choice.why, Why::EnglishNotWorse { .. }),
                "{code}: {choice}"
            );
        }
        for model in ["gemma-4-12b", "gemma-4-e4b"] {
            let choice = factory_prompt_language(bundled(), model, Some("pt-PT"));
            assert_eq!(
                (language(&choice), choice.dictation.as_deref(), &choice.why),
                ("en", Some("pt-PT"), &Why::NoTranslation),
                "{model}"
            );
        }
    }

    /// A dictation the speech recognition names `pt` goes out to Gemma 4 12B
    /// with the factory prompt of `pt-BR.txt`.
    #[test]
    fn a_portuguese_dictation_sends_the_brazilian_text() {
        let settings = with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b");
        let choice = for_dictation(&settings, bundled(), Some("pt"));
        assert_eq!(language(&choice), "pt-BR", "{choice}");
        let brazilian = factory_prompts::in_language("pt-BR").expect("pt-BR.txt");
        assert!(brazilian.starts_with("Limpe a transcrição"));
        assert_eq!(sent_texts(&localized(&settings, &choice)), [brazilian]);
    }

    #[test]
    fn a_cloud_provider_gets_the_english_text() {
        let settings = with("openai", "gpt-5-mini");
        let choice = for_dictation(&settings, bundled(), Some("es"));
        assert_eq!((language(&choice), &choice.why), ("en", &Why::NotOwnModel));
        assert!(matches!(localized(&settings, &choice), Cow::Borrowed(_)));
        // Nor through a server that hands the job on to it.
        let mut forwarded = with("openai", "gpt-5-mini");
        forwarded.server_address = "wss://server.example:8443".to_string();
        forwarded.server_post_processing =
            crate::post_process_place::ServerPostProcessing::Forward;
        let choice = for_dictation(&forwarded, bundled(), Some("es"));
        assert_eq!((language(&choice), &choice.why), ("en", &Why::NotOwnModel));
    }

    /// A tester signed in to DanyWhere's Sharplight server, with the
    /// factory's provider in the profile, post-processed by `model` there.
    fn on_sharplight(model: &str) -> AppSettings {
        let mut settings = with("openai", "gpt-5-mini");
        settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
        settings.server_post_processing =
            crate::post_process_place::ServerPostProcessing::Model {
                id: model.to_string(),
            };
        settings
    }

    // User, 2026-12-12, on 303 and 312 a: what was measured goes with the
    // model that computes, on the server's way as on this computer's.
    #[test]
    fn the_server_s_model_gets_the_translation_its_numbers_call_for() {
        // Gemma 4 26B-A4B, measured at the server: Spanish and Japanese
        // with their own text, cleaned up reliably only with it in Japanese.
        for (code, why_english) in [("es", shares(0.875, 0.8333)), ("ja", shares(0.75, 1.0))] {
            let settings = on_sharplight("gemma-4-26b-a4b");
            let choice = for_dictation(&settings, bundled(), Some(code));
            assert_eq!(language(&choice), code, "{choice}");
            assert_eq!(choice.model.as_deref(), Some("gemma-4-26b-a4b"));
            assert!(
                matches!(&choice.why, Why::TranslationBetter { english, .. } if *english == why_english),
                "{choice}"
            );
            let text = factory_prompts::in_language(code).expect("translated");
            assert_eq!(sent_texts(&localized(&settings, &choice)), [text]);
        }
        // Not measured there in German: the English text, no guess from 12B.
        let choice = for_dictation(&on_sharplight("gemma-4-26b-a4b"), bundled(), Some("de"));
        assert_eq!((language(&choice), &choice.why), ("en", &Why::NotMeasured));
        // Gemma 4 12B at the server is the catalog's 12B: its numbers.
        let at_server = for_dictation(&on_sharplight("gemma-4-12b"), bundled(), Some("es"));
        let here = for_dictation(
            &with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b"),
            bundled(),
            Some("es"),
        );
        assert_eq!(at_server, here);
        // A model the catalog doesn't know: nothing measured.
        let choice = for_dictation(&on_sharplight("qwen-3.5-9b"), bundled(), Some("es"));
        assert_eq!(
            (language(&choice), choice.model.as_deref(), &choice.why),
            ("en", Some("qwen-3.5-9b"), &Why::NotMeasured)
        );
        // With the server switched off the profile's provider computes.
        let mut off = on_sharplight("gemma-4-26b-a4b");
        off.server_enabled = false;
        let choice = for_dictation(&off, bundled(), Some("es"));
        assert_eq!((language(&choice), &choice.why), ("en", &Why::NotOwnModel));
    }

    /// Hungarian with a prompt of one's own: it goes out as it is.
    #[test]
    fn an_own_prompt_stays_as_it_is() {
        let mut settings = with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b");
        let own = own_prompt(&mut settings, "Javítsd ki a helyesírást.");
        settings.post_process_prompt_order = vec![PromptOrderEntry::new(&own, true)];
        let choice = for_dictation(&settings, bundled(), Some("hu"));
        assert_eq!(
            (language(&choice), &choice.why),
            ("en", &Why::NoFactoryPrompt)
        );
        assert_eq!(
            sent_texts(&localized(&settings, &choice)),
            ["Javítsd ki a helyesírást."]
        );
        // The factory prompt the user changed is their own too.
        let mut changed = with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b");
        changed.post_process_prompts[0].prompt = format!("{IMPROVE_TRANSCRIPTIONS} Kurz.");
        assert_eq!(
            for_dictation(&changed, bundled(), Some("hu")).why,
            Why::NoFactoryPrompt
        );
    }

    /// Spanish with Gemma 4 12B: the request's factory prompt is the
    /// Spanish text, under its own name and id, an own prompt next to it
    /// stays as it is.
    #[test]
    fn the_local_model_gets_the_translation_in_the_library() {
        let mut settings = with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b");
        let own = own_prompt(&mut settings, "Hazlo más formal.");
        settings.post_process_prompt_order = vec![
            PromptOrderEntry::new(FACTORY_ID, true),
            PromptOrderEntry::new(&own, true),
        ];
        let choice = for_dictation(&settings, bundled(), Some("es"));
        assert_eq!(language(&choice), "es", "{choice}");
        assert_eq!(choice.model.as_deref(), Some("gemma-4-12b"));
        let sent = localized(&settings, &choice);
        let spanish = factory_prompts::in_language("es").expect("a Spanish text");
        assert_eq!(sent_texts(&sent), [spanish, "Hazlo más formal."]);
        let names: Vec<_> = prompt_library::requested(&sent)
            .iter()
            .map(|prompt| (prompt.id.clone(), prompt.name.clone()))
            .collect();
        let before: Vec<_> = prompt_library::requested(&settings)
            .iter()
            .map(|prompt| (prompt.id.clone(), prompt.name.clone()))
            .collect();
        assert_eq!(names, before);
        // The settings themselves don't change.
        assert_eq!(sent_texts(&settings)[0], IMPROVE_TRANSCRIPTIONS);
    }

    /// A blank stored model stands for the catalog's first, Gemma 4 12B;
    /// Gemma 4 E4B in Brazilian Portuguese keeps the English text.
    #[test]
    fn the_model_is_the_one_the_settings_choose() {
        let blank = with(LOCAL_MODEL_PROVIDER_ID, "  ");
        let choice = for_dictation(&blank, bundled(), Some("es"));
        assert_eq!(
            (language(&choice), choice.model.as_deref()),
            ("es", Some("gemma-4-12b"))
        );
        let e4b = with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-e4b");
        let choice = for_dictation(&e4b, bundled(), Some("pt-BR"));
        assert_eq!(
            (language(&choice), choice.model.as_deref()),
            ("en", Some("gemma-4-e4b"))
        );
        assert!(matches!(localized(&e4b, &choice), Cow::Borrowed(_)));
    }

    #[test]
    fn the_choice_says_why_in_the_log() {
        let choice = for_dictation(
            &with(LOCAL_MODEL_PROVIDER_ID, "gemma-4-12b"),
            bundled(),
            Some("he"),
        );
        assert_eq!(
            choice.to_string(),
            "factory prompt in he: gemma-4-12b did better with it in he \
             (cleanup 1.00, instructions 0.92 against cleanup 0.81, instructions 0.83 with en)"
        );
        let cloud = for_dictation(&with("openai", "gpt-5-mini"), bundled(), Some("es"));
        assert_eq!(
            cloud.to_string(),
            "factory prompt in en: a provider's model, not one of DanyWhere's own"
        );
    }

    #[test]
    fn the_warm_up_expects_the_set_language_else_the_first_picked() {
        let mut settings = get_default_settings();
        settings.selected_language = "de".to_string();
        settings.spoken_languages = vec!["ja".to_string()];
        assert_eq!(
            expected_dictation_language(&settings).as_deref(),
            Some("de")
        );
        settings.selected_language = "auto".to_string();
        assert_eq!(
            expected_dictation_language(&settings).as_deref(),
            Some("ja")
        );
        settings.spoken_languages = vec!["zh-Hans".to_string(), "de".to_string()];
        assert_eq!(
            expected_dictation_language(&settings).as_deref(),
            Some("zh")
        );
        settings.spoken_languages = vec![];
        assert_eq!(expected_dictation_language(&settings), None);
    }

    /// Portuguese set or picked counts as Brazilian Portuguese for the
    /// warm-up too, so it reads the text the dictation will send.
    #[test]
    fn the_warm_up_expects_brazilian_portuguese_for_portuguese() {
        let mut settings = get_default_settings();
        settings.selected_language = "pt".to_string();
        assert_eq!(
            expected_dictation_language(&settings).as_deref(),
            Some("pt-BR")
        );
        settings.selected_language = "auto".to_string();
        settings.spoken_languages = vec!["pt".to_string()];
        assert_eq!(
            expected_dictation_language(&settings).as_deref(),
            Some("pt-BR")
        );
    }
}
