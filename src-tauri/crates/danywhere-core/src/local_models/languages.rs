//! The languages the local model offer is judged by: the user's (what they
//! dictate in) and the prompts' (what the post-processing is told in), as
//! normalized codes that the catalog's measurements use.

use crate::settings::AppSettings;

/// Languages whose variants DanyWhere tells apart, each with the variant a
/// code without a region counts as; every other language drops its region.
///
/// Portuguese: the app's Portuguese is Brazilian throughout, and the speech
/// recognition names Portuguese mostly without a region, so `pt` counts as
/// `pt-BR` for the offer's numbers and the factory prompt's language (user,
/// 2026-12-05 00:36). A code with another region keeps it (`pt-PT`): a
/// variant with neither a translation nor numbers of its own.
const VARIANTS: &[(&str, &str)] = &[("pt", "pt-BR")];

/// English: what a user without any language counts as.
pub const ENGLISH: &str = "en";

/// What DanyWhere's factory prompts and the frame are written in.
pub const FACTORY_PROMPT_LANGUAGE: &str = ENGLISH;

/// A language code as the catalog writes it: the base language in lower
/// case (`zh-Hans` → `zh`, `de-AT` → `de`, `iw` → `he`); for a language of
/// `VARIANTS` with its region in upper case, and without one as its
/// default variant (`pt_pt` → `pt-PT`, `pt` → `pt-BR`). `None` for no
/// language (`auto`, blank, not a code).
///
/// The one place this mapping lives: the local model offer and the choice
/// of the factory prompt's language normalize so; the speech recognition
/// and the settings keep their codes.
pub fn normalize_language(code: &str) -> Option<String> {
    let code = code.trim().replace('_', "-");
    let mut subtags = code.split('-');
    let language = subtags.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&language.len()) || !language.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let language = crate::model_spec::canonical_language_code(&language).to_string();
    // The first two-letter subtag after the language (and a script such as
    // `Hans`) is the region.
    let region =
        subtags.find(|subtag| subtag.len() == 2 && subtag.chars().all(|c| c.is_ascii_alphabetic()));
    let Some((_, default)) = VARIANTS.iter().find(|(base, _)| *base == language) else {
        return Some(language);
    };
    Some(match region {
        Some(region) => format!("{language}-{}", region.to_ascii_uppercase()),
        None => default.to_string(),
    })
}

/// `codes` normalized, each once, in their order; English when none is a
/// language.
pub(super) fn normalized_or_english(codes: &[String]) -> Vec<String> {
    let mut languages = Vec::new();
    for language in codes.iter().filter_map(|code| normalize_language(code)) {
        push_once(&mut languages, language);
    }
    if languages.is_empty() {
        languages.push(ENGLISH.to_string());
    }
    languages
}

/// Adds `language` to `languages` unless it is there.
fn push_once<T: PartialEq>(languages: &mut Vec<T>, language: T) {
    if !languages.contains(&language) {
        languages.push(language);
    }
}

/// The languages a user dictates in, normalized and each once: those
/// picked in the setup (`spoken_languages`), else the transcription
/// language unless it is `auto` (`selected_language`), else the app's
/// language, else English.
pub fn user_languages(settings: &AppSettings) -> Vec<String> {
    languages_from(
        &settings.spoken_languages,
        &settings.selected_language,
        &settings.app_language,
    )
}

/// [`user_languages`] from the three settings.
pub fn languages_from(spoken: &[String], selected: &str, app: &str) -> Vec<String> {
    let mut languages = Vec::new();
    for language in spoken.iter().filter_map(|code| normalize_language(code)) {
        push_once(&mut languages, language);
    }
    if languages.is_empty() {
        let fallback = normalize_language(selected)
            .or_else(|| normalize_language(app))
            .unwrap_or_else(|| ENGLISH.to_string());
        languages.push(fallback);
    }
    languages
}

/// What a prompt is written in, as the offer judges a model with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptLanguage {
    /// DanyWhere's factory prompt as it came: a local model gets it in the
    /// language `prompt_choice` picks for the model and the dictation
    /// language, the English text or its translation.
    Factory,
    /// Any other prompt, written in this language (normalized when judged;
    /// English when it is none).
    Written(String),
}

/// The language of a prompt with the text `prompt`: the factory prompt's
/// for the factory prompt left as it came (`factory_prompts::is_factory`),
/// `own_language` for any other. Until a language detector for text
/// decides, the caller says what the user's own prompts are written in.
pub fn prompt_language(prompt: &str, own_language: &str) -> PromptLanguage {
    if crate::factory_prompts::is_factory(prompt) {
        return PromptLanguage::Factory;
    }
    PromptLanguage::Written(
        normalize_language(own_language).unwrap_or_else(|| FACTORY_PROMPT_LANGUAGE.to_string()),
    )
}

/// [`prompt_language`] of each prompt, each once; English when there is no
/// prompt (the frame alone is English).
pub fn prompt_languages(prompts: &[&str], own_language: &str) -> Vec<PromptLanguage> {
    let mut languages = Vec::new();
    for prompt in prompts {
        push_once(&mut languages, prompt_language(prompt, own_language));
    }
    if languages.is_empty() {
        languages.push(PromptLanguage::Written(FACTORY_PROMPT_LANGUAGE.to_string()));
    }
    languages
}

/// The language the user's own prompts are written in, until a language
/// detector for text decides whether it needs one (plan 2.6: the pilot
/// shows whether the prompt's language matters): the app's language. The
/// one place to change.
pub fn own_prompt_language(settings: &AppSettings) -> String {
    settings.app_language.clone()
}

/// The values a dictation may take: the defaults' and each profile's, each
/// on top of `settings`.
fn layers(settings: &AppSettings) -> Vec<AppSettings> {
    let defaults = crate::profiles::default_values(settings);
    std::iter::once(&defaults)
        .chain(settings.profiles.iter().map(|profile| &profile.values))
        .map(|values| crate::app_profiles::with_values(settings, Some(values)))
        .collect()
}

/// The languages the user dictates in, over the defaults and every
/// profile ([`user_languages`] of each), each once in their order: a model
/// offered for the computer should serve every one of them.
pub fn offer_user_languages(settings: &AppSettings) -> Vec<String> {
    let mut languages = Vec::new();
    for layer in layers(settings) {
        for language in user_languages(&layer) {
            push_once(&mut languages, language);
        }
    }
    languages
}

/// The prompts' languages the local model is judged by ([`prompt_language`]
/// with [`own_prompt_language`]): the prompts of the defaults and profiles
/// that post-process with the provider `local_provider`; while none does
/// (the setup is about to offer it), the defaults', with the prompt that
/// finishing the setup turns on where they have none active
/// (`post_process_setup::make_usable`), as a rule the factory prompt.
///
/// The setup asks for the offer before it finishes: a fresh user has no
/// prompt active, and the English frame alone would judge the model by
/// numbers it never runs with (with it Gemma 4 12B cleans up 10 to 12 of 16
/// in eight of the 14 measured languages, with the factory prompt as it
/// then goes out at least 13).
pub fn offer_prompt_languages(settings: &AppSettings, local_provider: &str) -> Vec<PromptLanguage> {
    let mut judged = layers(settings);
    let uses_local = |layer: &AppSettings| {
        layer.post_process_mode.allows() && layer.post_process_provider_id == local_provider
    };
    if judged.iter().any(uses_local) {
        judged.retain(uses_local);
    } else {
        // The defaults come first.
        judged.truncate(1);
        if let Some(defaults) = judged.first_mut() {
            if let Some(order) = crate::post_process_setup::prompt_order_once_usable(defaults) {
                defaults.post_process_prompt_order = order;
            }
        }
    }
    let own = own_prompt_language(settings);
    let mut languages = Vec::new();
    for layer in &judged {
        let texts: Vec<&str> = crate::prompt_library::requested(layer)
            .iter()
            .map(|prompt| prompt.prompt.as_str())
            .collect();
        for language in prompt_languages(&texts, &own) {
            push_once(&mut languages, language);
        }
    }
    if languages.is_empty() {
        languages.push(PromptLanguage::Written(FACTORY_PROMPT_LANGUAGE.to_string()));
    }
    languages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|code| code.to_string()).collect()
    }

    #[test]
    fn a_code_is_its_base_language_in_lower_case() {
        for (code, normalized) in [
            ("de", "de"),
            ("de-AT", "de"),
            ("de_DE", "de"),
            ("EN-us", "en"),
            ("zh-Hans", "zh"),
            ("zh-Hant", "zh"),
            ("zh-TW", "zh"),
            ("zh-Hant-HK", "zh"),
            ("ja", "ja"),
            ("iw", "he"),
            (" fr ", "fr"),
        ] {
            assert_eq!(
                normalize_language(code).as_deref(),
                Some(normalized),
                "{code}"
            );
        }
    }

    /// Portuguese without a region, the code the speech recognition names
    /// for most models, counts as Brazilian Portuguese (user, 2026-12-05
    /// 00:36); Portuguese with another region stays a variant of its own.
    #[test]
    fn portuguese_without_a_region_counts_as_brazilian() {
        for code in [
            "pt",
            "PT",
            " pt ",
            "pt-BR",
            "pt_BR",
            "pt-br",
            "pt_br",
            "PT-br",
            "pt-Latn-BR",
        ] {
            assert_eq!(
                normalize_language(code).as_deref(),
                Some("pt-BR"),
                "{code:?}"
            );
        }
        for code in ["pt-PT", "pt_PT", "pt-pt"] {
            assert_eq!(
                normalize_language(code).as_deref(),
                Some("pt-PT"),
                "{code:?}"
            );
        }
    }

    /// Portuguese picked in the setup, set for the transcription or as the
    /// app's language counts as Brazilian Portuguese, each once.
    #[test]
    fn portuguese_picked_in_the_setup_counts_as_brazilian() {
        assert_eq!(
            languages_from(&codes(&["pt", "pt-BR", "pt-PT"]), "auto", "en"),
            codes(&["pt-BR", "pt-PT"])
        );
        assert_eq!(languages_from(&[], "pt", "en"), codes(&["pt-BR"]));
        assert_eq!(languages_from(&[], "auto", "pt"), codes(&["pt-BR"]));
    }

    #[test]
    fn no_language_is_none() {
        for code in ["auto", "", "  ", "-", "d", "deutsch", "1a"] {
            assert_eq!(normalize_language(code), None, "{code:?}");
        }
    }

    #[test]
    fn the_user_dictates_in_the_languages_picked_in_the_setup() {
        assert_eq!(
            languages_from(&codes(&["de", "zh-Hans", "de-AT", "pt-BR"]), "ja", "fr"),
            codes(&["de", "zh", "pt-BR"]),
            "normalized, each once, in their order; the others don't count"
        );
    }

    #[test]
    fn without_a_pick_the_transcription_language_then_the_app_language_count() {
        assert_eq!(languages_from(&[], "ja", "fr"), codes(&["ja"]));
        assert_eq!(languages_from(&[], "auto", "fr-CA"), codes(&["fr"]));
        assert_eq!(
            languages_from(&codes(&["auto"]), "auto", "zh-TW"),
            codes(&["zh"]),
            "a pick that is no language counts as none"
        );
        assert_eq!(languages_from(&[], "auto", ""), codes(&["en"]));
    }

    #[test]
    fn the_user_languages_come_from_the_settings() {
        let mut settings = AppSettings {
            spoken_languages: vec![],
            selected_language: "auto".to_string(),
            app_language: "es".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(user_languages(&settings), codes(&["es"]));
        settings.selected_language = "uk".to_string();
        assert_eq!(user_languages(&settings), codes(&["uk"]));
        settings.spoken_languages = codes(&["de", "ja"]);
        assert_eq!(user_languages(&settings), codes(&["de", "ja"]));
    }

    fn written(code: &str) -> PromptLanguage {
        PromptLanguage::Written(code.to_string())
    }

    /// The factory prompt's language is the one it goes out in, which
    /// depends on the model and the dictation (`prompt_choice`).
    #[test]
    fn a_factory_prompt_is_the_factory_prompt_and_an_own_prompt_has_the_language_given() {
        let factory = crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;
        assert_eq!(prompt_language(factory, "de"), PromptLanguage::Factory);
        assert_eq!(
            prompt_language("Korrigiere nur die Rechtschreibung.", "de"),
            written("de")
        );
        assert_eq!(
            prompt_language(&format!("{factory} Always answer in German."), "de-AT"),
            written("de"),
            "a factory prompt the user changed is their own"
        );
        assert_eq!(prompt_language("Fix the spelling.", "auto"), written("en"));
    }

    #[test]
    fn the_prompt_languages_are_each_once_and_english_without_a_prompt() {
        let factory = crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;
        assert_eq!(
            prompt_languages(&[factory, "Mach es kürzer.", "Und förmlich."], "de"),
            [PromptLanguage::Factory, written("de")]
        );
        assert_eq!(prompt_languages(&[], "de"), [written("en")]);
    }

    #[test]
    fn an_own_prompt_is_in_the_app_language() {
        let settings = AppSettings {
            app_language: "fr-CA".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(own_prompt_language(&settings), "fr-CA");
    }

    fn values_of(settings: &AppSettings) -> crate::profiles::ProfileValues {
        crate::profiles::ProfileValues::from_settings(settings)
    }

    /// Someone dictating German by default and Japanese in a profile is
    /// offered a model for both.
    #[test]
    fn the_offer_counts_the_languages_of_the_defaults_and_every_profile() {
        let mut settings = AppSettings {
            spoken_languages: codes(&["de"]),
            selected_language: "auto".to_string(),
            app_language: "en".to_string(),
            ..AppSettings::default()
        };
        settings.default_values = Some(values_of(&settings));
        let japanese = crate::profiles::ProfileValues {
            spoken_languages: codes(&["ja-JP", "de"]),
            ..values_of(&settings)
        };
        settings.profiles = vec![crate::profiles::Profile::new(
            "profile_1795300000001",
            "Japan",
            japanese,
        )];
        assert_eq!(offer_user_languages(&settings), codes(&["de", "ja"]));
        settings.profiles.clear();
        assert_eq!(offer_user_languages(&settings), codes(&["de"]));
    }

    /// The prompts of the places that post-process with the local model
    /// count; while none does, the defaults', with the prompt a finished
    /// setup turns on where they have none active.
    #[test]
    fn the_prompts_of_the_places_with_the_local_model_count() {
        use crate::prompt_library::PromptOrderEntry;
        let mut settings = AppSettings {
            app_language: "de".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(
            offer_prompt_languages(&settings, "local"),
            [PromptLanguage::Factory],
            "no place uses it: the defaults' have no active prompt, so the factory prompt \
             the finished setup turns on"
        );
        settings.post_process_prompt_order = vec![PromptOrderEntry::new(
            &settings.post_process_prompts[0].id.clone(),
            true,
        )];
        assert_eq!(
            offer_prompt_languages(&settings, "local"),
            [PromptLanguage::Factory],
            "no place uses it: the defaults' factory prompt"
        );
        settings.post_process_prompt_order.clear();
        settings
            .post_process_prompts
            .push(crate::settings::LLMPrompt {
                id: "prompt_1795300000002".to_string(),
                name: "Kurz".to_string(),
                prompt: "Mach es kürzer.".to_string(),
            });
        let local_own = crate::profiles::ProfileValues {
            post_process_provider_id: "local".to_string(),
            post_process_prompt_order: vec![PromptOrderEntry::new("prompt_1795300000002", true)],
            ..values_of(&settings)
        };
        settings.profiles = vec![crate::profiles::Profile::new(
            "profile_1795300000001",
            "Lokal",
            local_own,
        )];
        assert_eq!(
            offer_prompt_languages(&settings, "local"),
            [written("de")],
            "only the profile with the local model, its own prompt in the app's language"
        );
        settings.default_values = Some(crate::profiles::ProfileValues {
            post_process_provider_id: "local".to_string(),
            ..values_of(&settings)
        });
        assert_eq!(
            offer_prompt_languages(&settings, "local"),
            [written("en"), written("de")],
            "the defaults use it with no active prompt: the frame alone, English"
        );
    }

    fn requested_ids(settings: &AppSettings) -> Vec<String> {
        let defaults = crate::post_process_setup::with_defaults(settings);
        crate::prompt_library::requested(&defaults)
            .iter()
            .map(|prompt| prompt.id.clone())
            .collect()
    }

    /// The setup asks for the offer with the settings as stored, before
    /// finishing it turns the factory prompt on (`make_usable`; the setup
    /// downloads the model it suggests and applies it only then): a fresh
    /// user is judged with that prompt already, as after the setup.
    #[test]
    fn a_fresh_setup_is_judged_with_the_prompt_finishing_it_turns_on() {
        let fresh = AppSettings {
            spoken_languages: codes(&["ja"]),
            app_language: "de".to_string(),
            ..AppSettings::default()
        };
        assert!(
            requested_ids(&fresh).is_empty(),
            "a fresh user has no prompt active"
        );
        let mut finished = fresh.clone();
        crate::post_process_setup::make_usable(&mut finished).unwrap();
        assert_eq!(
            requested_ids(&finished),
            ["default_improve_transcriptions"],
            "finishing the setup turns the factory prompt on"
        );
        assert_eq!(
            offer_prompt_languages(&finished, "local"),
            [PromptLanguage::Factory]
        );
        assert_eq!(
            offer_prompt_languages(&fresh, "local"),
            offer_prompt_languages(&finished, "local"),
            "before finishing, the offer judges with the prompt finishing turns on"
        );
    }

    /// What finishing the setup turns on counts as written: a factory prompt
    /// the user changed is their own, and without the factory prompt the
    /// library's first is turned on. An active prompt stays as it is.
    #[test]
    fn the_prompt_finishing_turns_on_counts_as_written() {
        use crate::prompt_library::PromptOrderEntry;
        let mut changed = AppSettings {
            app_language: "de".to_string(),
            ..AppSettings::default()
        };
        changed.post_process_prompts[0].prompt = "Korrigiere nur die Rechtschreibung.".to_string();
        assert_eq!(
            offer_prompt_languages(&changed, "local"),
            [written("de")],
            "the factory prompt the user changed, in the app's language"
        );

        let mut without_factory = AppSettings {
            app_language: "fr".to_string(),
            ..AppSettings::default()
        };
        without_factory.post_process_prompts = vec![crate::settings::LLMPrompt {
            id: "prompt_1795300000002".to_string(),
            name: "Court".to_string(),
            prompt: "Raccourcis le texte.".to_string(),
        }];
        without_factory.post_process_prompt_order =
            crate::prompt_library::default_order(&without_factory.post_process_prompts);
        let mut finished = without_factory.clone();
        crate::post_process_setup::make_usable(&mut finished).unwrap();
        assert_eq!(requested_ids(&finished), ["prompt_1795300000002"]);
        assert_eq!(
            offer_prompt_languages(&without_factory, "local"),
            [written("fr")],
            "the library's first, which finishing turns on"
        );

        let mut own_active = AppSettings {
            app_language: "en".to_string(),
            ..AppSettings::default()
        };
        own_active
            .post_process_prompts
            .push(crate::settings::LLMPrompt {
                id: "prompt_1795300000003".to_string(),
                name: "Spelling".to_string(),
                prompt: "Fix the spelling only.".to_string(),
            });
        own_active.post_process_prompt_order =
            vec![PromptOrderEntry::new("prompt_1795300000003", true)];
        assert_eq!(
            offer_prompt_languages(&own_active, "local"),
            [written("en")],
            "an active prompt of one's own stays; finishing turns nothing on"
        );
    }
}
