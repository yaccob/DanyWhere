//! The languages the local model offer is judged by: the user's (what they
//! dictate in) and the prompts' (what the post-processing is told in), as
//! normalized codes that the catalog's measurements use.

use crate::settings::AppSettings;

/// Codes whose region names a language variant of its own that DanyWhere
/// measures apart from the base language; every other region is dropped.
/// The app's Portuguese is Brazilian throughout.
const DISTINCT_VARIANTS: &[&str] = &["pt-BR"];

/// English: what a user without any language counts as.
pub const ENGLISH: &str = "en";

/// What DanyWhere's factory prompts and the frame are written in.
pub const FACTORY_PROMPT_LANGUAGE: &str = ENGLISH;

/// A language code as the catalog writes it: the base language in lower
/// case (`zh-Hans` → `zh`, `de-AT` → `de`, `iw` → `he`), with the region
/// kept only for a variant DanyWhere measures on its own (`pt-BR`). `None`
/// for no language (`auto`, blank, not a code).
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
    if let Some(region) = region {
        let variant = format!("{language}-{}", region.to_ascii_uppercase());
        if DISTINCT_VARIANTS.contains(&variant.as_str()) {
            return Some(variant);
        }
    }
    Some(language)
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
fn push_once(languages: &mut Vec<String>, language: String) {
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

/// The language of a prompt with the text `prompt`: English for a factory
/// prompt left as it came, `own_language` for any other (normalized;
/// English when it is none). Until a language detector for text decides,
/// the caller says what the user's own prompts are written in.
pub fn prompt_language(prompt: &str, own_language: &str) -> String {
    if prompt.trim() == crate::prompt_frame::IMPROVE_TRANSCRIPTIONS.trim() {
        return FACTORY_PROMPT_LANGUAGE.to_string();
    }
    normalize_language(own_language).unwrap_or_else(|| FACTORY_PROMPT_LANGUAGE.to_string())
}

/// [`prompt_language`] of each prompt, each language once; English when
/// there is no prompt (the frame alone is English).
pub fn prompt_languages(prompts: &[&str], own_language: &str) -> Vec<String> {
    let mut languages = Vec::new();
    for prompt in prompts {
        push_once(&mut languages, prompt_language(prompt, own_language));
    }
    if languages.is_empty() {
        languages.push(FACTORY_PROMPT_LANGUAGE.to_string());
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

    /// Brazilian Portuguese is measured on its own; other Portuguese is `pt`.
    #[test]
    fn brazilian_portuguese_keeps_its_region() {
        assert_eq!(normalize_language("pt-BR").as_deref(), Some("pt-BR"));
        assert_eq!(normalize_language("pt_br").as_deref(), Some("pt-BR"));
        assert_eq!(normalize_language("pt").as_deref(), Some("pt"));
        assert_eq!(normalize_language("pt-PT").as_deref(), Some("pt"));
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

    #[test]
    fn a_factory_prompt_is_english_and_an_own_prompt_has_the_language_given() {
        let factory = crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;
        assert_eq!(prompt_language(factory, "de"), "en");
        assert_eq!(
            prompt_language("Korrigiere nur die Rechtschreibung.", "de"),
            "de"
        );
        assert_eq!(
            prompt_language(&format!("{factory} Always answer in German."), "de-AT"),
            "de",
            "a factory prompt the user changed is their own"
        );
        assert_eq!(prompt_language("Fix the spelling.", "auto"), "en");
    }

    #[test]
    fn the_prompt_languages_are_each_once_and_english_without_a_prompt() {
        let factory = crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;
        assert_eq!(
            prompt_languages(&[factory, "Mach es kürzer.", "Und förmlich."], "de"),
            codes(&["en", "de"])
        );
        assert_eq!(prompt_languages(&[], "de"), codes(&["en"]));
    }
}
