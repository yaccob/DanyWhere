//! DanyWhere: the factory prompt "Improve Transcriptions"
//! ([`IMPROVE_TRANSCRIPTIONS`]) in the languages it was translated into, as
//! data: one file per language, `data/factory-prompts/<code>.txt` with a
//! normalized code (`local_models::languages::normalize_language`), which
//! the build script compiles in, so that a new language is only a file.
//!
//! `en.txt` is the English text the translations were made from. While it
//! differs from [`IMPROVE_TRANSCRIPTIONS`] (the English prompt changed and
//! nobody translated it again) no translation is used, and a test fails.
//!
//! The translations are the texts the full series of 2026-12-04 sent (the
//! pilot's five among them, unchanged), word for word; the catalog's numbers
//! for a prompt language other than English (`local_models`) are for exactly
//! these texts. Brazilian Portuguese keeps its region: `pt-BR.txt`, which
//! Portuguese without a region gets too. Which text a request gets
//! decides `local_models::prompt_choice`: only a local model gets a
//! translation, and only where it did better with it.

use crate::local_models::languages::ENGLISH;
use crate::prompt_frame::IMPROVE_TRANSCRIPTIONS;

mod files {
    include!(concat!(env!("OUT_DIR"), "/factory_prompt_files.rs"));
}

/// Whether `prompt` is the factory prompt as it came: a prompt the user
/// changed, even slightly, is their own.
pub fn is_factory(prompt: &str) -> bool {
    prompt.trim() == IMPROVE_TRANSCRIPTIONS.trim()
}

/// The text of `data/factory-prompts/<code>.txt`, without its final line
/// break.
fn file(code: &str) -> Option<&'static str> {
    files::FILES
        .iter()
        .find(|(file_code, _)| *file_code == code)
        .map(|(_, text)| text.trim_end_matches(['\n', '\r']))
}

/// Whether the translations were made from today's English text.
fn translations_current() -> bool {
    file(ENGLISH) == Some(IMPROVE_TRANSCRIPTIONS)
}

/// The factory prompt in `language` (a normalized code): the English text
/// for English, a translation into any other language that has one (while
/// it was made from today's English text), `None` for the rest.
pub fn in_language(language: &str) -> Option<&'static str> {
    if language == ENGLISH {
        return Some(IMPROVE_TRANSCRIPTIONS);
    }
    if !translations_current() {
        return None;
    }
    file(language)
}

/// The languages the factory prompt has a translation into, English not
/// counted, ordered by code.
pub fn translated_languages() -> Vec<&'static str> {
    files::FILES
        .iter()
        .map(|(code, _)| *code)
        .filter(|code| *code != ENGLISH)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    /// The translations follow the English text: when it changes, they have
    /// to be made and measured again (sidecar plan "Modellangebot nach
    /// Rechner und Sprache"), and `en.txt` becomes the new text.
    #[test]
    fn the_translations_were_made_from_todays_english_prompt() {
        assert_eq!(
            file(ENGLISH),
            Some(IMPROVE_TRANSCRIPTIONS),
            "IMPROVE_TRANSCRIPTIONS changed: translate data/factory-prompts again and measure"
        );
        assert!(translations_current());
    }

    /// Every language of the full series of 2026-12-04 but English has the
    /// translation it was measured with.
    #[test]
    fn the_measured_languages_have_a_translation() {
        assert_eq!(
            translated_languages(),
            ["ar", "de", "es", "fr", "he", "hu", "ja", "pl", "pt-BR", "ru", "sl", "uk", "zh"]
        );
        for code in translated_languages() {
            assert_eq!(
                crate::local_models::languages::normalize_language(code).as_deref(),
                Some(code),
                "a file's name is a normalized code"
            );
        }
    }

    /// What a translation keeps of the original: its placeholders and tags
    /// (none today), its numbered rules in their order, its lines and empty
    /// lines, the arrows of its examples and the numbers in them.
    fn outline(text: &str) -> Vec<String> {
        let placeholders = Regex::new(r"\$\{[^}]*\}").unwrap();
        let tags = Regex::new(r"</?[A-Za-z_][A-Za-z_0-9]*[^>]*>").unwrap();
        let rule = Regex::new(r"^(\d+)\.").unwrap();
        let digits = Regex::new(r"\d+").unwrap();
        let mut numbers: Vec<&str> = digits.find_iter(text).map(|m| m.as_str()).collect();
        numbers.sort_unstable();
        numbers.dedup();
        vec![
            format!(
                "placeholders {:?}",
                placeholders
                    .find_iter(text)
                    .map(|m| m.as_str())
                    .collect::<Vec<_>>()
            ),
            format!(
                "tags {:?}",
                tags.find_iter(text).map(|m| m.as_str()).collect::<Vec<_>>()
            ),
            format!(
                "lines {:?}",
                text.lines()
                    .map(|line| match rule.captures(line) {
                        Some(number) => format!("rule {}", &number[1]),
                        None if line.trim().is_empty() => "empty".to_string(),
                        None => "text".to_string(),
                    })
                    .collect::<Vec<_>>()
            ),
            format!("arrows {}", text.matches('→').count()),
            format!("numbers {numbers:?}"),
        ]
    }

    #[test]
    fn each_translation_has_the_originals_placeholders_and_outline() {
        let original = outline(IMPROVE_TRANSCRIPTIONS);
        assert_eq!(
            original[2],
            "lines [\"text\", \"rule 1\", \"rule 2\", \"rule 3\", \"rule 4\", \"empty\", \"text\", \"text\"]"
        );
        for code in translated_languages() {
            let text = in_language(code).unwrap_or_else(|| panic!("{code}"));
            assert_eq!(outline(text), original, "{code}");
            assert_ne!(text, IMPROVE_TRANSCRIPTIONS, "{code}");
            assert_eq!(text, text.trim(), "{code}: no blank at the ends");
            // The frame goes with it: a translation can't switch it off.
            assert!(!crate::prompt_frame::has_old_parts(text), "{code}");
        }
    }

    #[test]
    fn the_factory_prompt_in_a_language() {
        assert_eq!(in_language("en"), Some(IMPROVE_TRANSCRIPTIONS));
        assert!(in_language("de")
            .is_some_and(|text| text.starts_with("Bereinige das Transkript:\n1. ")));
        assert!(in_language("es").is_some_and(|text| text.contains("muletillas")));
        assert!(in_language("fr").is_some_and(|text| text.starts_with("Nettoie la transcription")));
        // Brazilian Portuguese keeps its region in the file's name and code
        // (`pt` is normalized to it); Portuguese of Portugal has no
        // translation.
        assert!(in_language("pt-BR").is_some_and(|text| text.starts_with("Limpe a transcrição")));
        assert_eq!(in_language("pt-PT"), None);
        assert_eq!(in_language("pt"), None, "a normalized code only");
        assert_eq!(in_language("it"), None, "not translated");
        assert_eq!(in_language("de-AT"), None, "a normalized code only");
    }

    #[test]
    fn only_the_factory_prompt_as_it_came_is_the_factory_prompt() {
        assert!(is_factory(IMPROVE_TRANSCRIPTIONS));
        assert!(is_factory(&format!("\n{IMPROVE_TRANSCRIPTIONS}  \n")));
        assert!(!is_factory(&format!(
            "{IMPROVE_TRANSCRIPTIONS} Always answer in German."
        )));
        assert!(!is_factory(in_language("de").unwrap_or("Bereinige")));
    }

    /// Every prompt language the catalog has numbers for has its text: the
    /// numbers are for the text the app sends.
    #[test]
    fn every_measured_prompt_language_has_its_text() {
        for measurement in &crate::local_models::bundled().measurements {
            assert!(
                in_language(&measurement.prompt).is_some(),
                "{} {}/{}",
                measurement.model,
                measurement.dictation,
                measurement.prompt
            );
        }
    }
}
