//! What becomes of a decoded text before anyone sees it: the Chinese script,
//! filler words and spacing, the live preview's script by the same rule, and
//! the word lists read back instead of speech.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::batch::RunOutcome;
use super::panic_payload_message;
use danywhere_audio::audio_toolkit::{
    detect_output_language, normalize_transcription_output, remove_filler_words,
    OutputLanguageEvidence,
};
use danywhere_core::chinese_script::{chinese_variety_for_text, convert_chinese_script};
use danywhere_core::settings::{AppSettings, ChineseScript};
use log::{debug, error};

/// One transcription's final text: its output language resolved, then
/// post-processed. DanyWhere: with what the word list replaced in it.
pub(super) fn finish_text(
    outcome: RunOutcome,
    settings: &AppSettings,
) -> (
    String,
    Vec<danywhere_core::dictation_context::WordReplacement>,
) {
    let RunOutcome {
        setup,
        text,
        model_detected_language,
        ..
    } = outcome;
    let output_language = setup.output_language(settings, model_detected_language);
    debug!("Output language evidence: {:?}", output_language);
    post_process_transcription_text_reporting(text, settings, &output_language, &setup.languages)
}

/// Whether `text` is the custom words read back instead of a transcript. A
/// model that takes them as a prompt can answer audio with no speech in it by
/// repeating the list, or the end of it, in order.
pub(super) fn echoes_vocabulary(text: &str, vocabulary: &[String]) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let said = words(text);
    // Walk the text once, finding the custom words in the order of the list.
    let (mut at, mut found, mut covered, mut terms) = (0, 0, 0, 0);
    for term in vocabulary.iter().map(|term| words(term)) {
        if term.is_empty() {
            continue;
        }
        terms += 1;
        if let Some(offset) = said[at..].windows(term.len()).position(|w| w == term) {
            at += offset + term.len();
            found += 1;
            covered += term.len();
        }
    }
    // A sentence that uses a few custom words is speech. Three or more of
    // them in list order, with next to nothing else, is the list. DanyWhere:
    // so is a list of two read back whole (2026-11-26, "DanyWhere, BeThLi"
    // from a second of the start sound); one word alone can be said.
    let needed = terms.clamp(2, 3);
    found >= needed && covered * 4 >= said.len() * 3
}

// DanyWhere: the app uses `post_process_transcription_text_reporting`; the
// tests keep this shorter form.
#[cfg(test)]
fn post_process_transcription_text(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> String {
    post_process_transcription_text_reporting(raw, settings, output_language, supported_languages).0
}

/// DanyWhere: [`post_process_transcription_text`], also reporting what the
/// word list replaced (`dictation_context` tells the LLM). Since Handy's
/// fuzzy replacement no longer runs (it turned correct words into list
/// entries, "Bild" into "Build"), the list replaces nothing and the report is
/// empty; History keeps what it replaced in older entries.
pub(crate) fn post_process_transcription_text_reporting(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> (
    String,
    Vec<danywhere_core::dictation_context::WordReplacement>,
) {
    let text =
        post_process_transcription_text_inner(raw, settings, output_language, supported_languages);
    (text, Vec::new())
}

fn post_process_transcription_text_inner(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> String {
    fail_open_text_transform(raw, |raw| {
        // Last-resort language evidence: confidence-gated detection from the
        // transcribed text itself, constrained to the model's languages. Only
        // consulted when it can change the outcome (built-in gated fillers).
        let output_language = match output_language {
            OutputLanguageEvidence::Unknown
                if settings.filler_word_removal_enabled
                    && settings.custom_filler_words.is_none() =>
            {
                match detect_output_language(&raw, supported_languages) {
                    Some(language) => {
                        debug!("Text-based language detection resolved '{}'", language);
                        OutputLanguageEvidence::TextDetected(language)
                    }
                    None => OutputLanguageEvidence::Unknown,
                }
            }
            other => other.clone(),
        };

        // Decided from the text, since mixed Mandarin/English is often
        // detected as English; Japanese is never rewritten.
        let raw = match chinese_variety_for_text(&raw, &output_language) {
            Some(variety) => convert_chinese_script(&raw, variety, settings.chinese_script),
            None => raw,
        };

        // DanyWhere: no fuzzy replacement by the word lists here any more;
        // only a model that takes them as vocabulary uses them.
        let without_fillers = remove_filler_words(
            &raw,
            &output_language,
            &settings.custom_filler_words,
            settings.filler_word_removal_enabled,
        );

        let text = normalize_transcription_output(&without_fillers);
        // Short, wordless clips often come back as just "." or "?".
        if text.chars().any(char::is_alphanumeric) {
            text
        } else {
            String::new()
        }
    })
}

/// Converts live-preview text into the configured Chinese script as it
/// streams, by the same rule as the final paste so the two agree.
pub(super) struct PreviewScript {
    script: ChineseScript,
    output_language: OutputLanguageEvidence,
}

impl PreviewScript {
    pub(super) fn new(script: ChineseScript, output_language: &OutputLanguageEvidence) -> Self {
        Self {
            script,
            output_language: output_language.clone(),
        }
    }

    /// Converts the model's raw committed/tentative text. Always fed the raw
    /// text, never a previous conversion.
    pub(super) fn convert(&self, committed: &str, tentative: &str) -> (String, String) {
        let text = format!("{committed}{tentative}");
        match chinese_variety_for_text(&text, &self.output_language) {
            Some(variety) => (
                convert_chinese_script(committed, variety, self.script),
                convert_chinese_script(tentative, variety, self.script),
            ),
            None => (committed.to_string(), tentative.to_string()),
        }
    }
}

/// Optional text cleanup must never discard a successful model result. The
/// transform is pure and owns its input, so recovering the untouched text is
/// safe even if a bug in custom-word or filler filtering unwinds.
fn fail_open_text_transform<F>(raw: String, transform: F) -> String
where
    F: FnOnce(String) -> String,
{
    let fallback = raw.clone();
    match catch_unwind(AssertUnwindSafe(|| transform(raw))) {
        Ok(processed) => processed,
        Err(payload) => {
            error!(
                "Optional transcription text post-processing panicked: {}; using the raw transcription",
                // DanyWhere: without what it quoted of the transcript.
                danywhere_core::panic_log::without_quoted(&panic_payload_message(payload.as_ref()))
            );
            fallback
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::run_setup::resolve_output_language_evidence;
    use super::super::testing::{languages, with_work_list};
    use super::*;

    #[test]
    fn optional_text_transform_falls_back_to_raw_text_after_panic() {
        let raw = "原始轉錄。".to_string();
        let result = fail_open_text_transform(raw.clone(), |_| {
            panic!("simulated optional cleanup failure")
        });

        assert_eq!(result, raw);
    }

    #[test]
    fn the_word_lists_never_replace_words_after_transcription() {
        // DanyWhere: Handy's fuzzy replacement (edit distance and Soundex)
        // turned correct words into list entries, "Bild" into "Build" and
        // "dann eher" into "DanyWhere"; a model without vocabulary now keeps
        // the text as it heard it, a misheard name too.
        let settings = AppSettings {
            custom_words: vec!["Build".to_string(), "DanyWhere".to_string()],
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let evidence = OutputLanguageEvidence::UserSelected("de".to_string());
        for said in [
            "Schau dir das Bild an.",
            "Das wird dann eher verwirrend.",
            "Ich nutze Deniware.",
        ] {
            let (text, replaced) = post_process_transcription_text_reporting(
                said.to_string(),
                &settings,
                &evidence,
                &languages(&["de"]),
            );
            assert_eq!(text, said);
            assert!(replaced.is_empty(), "{said}: {replaced:?}");
        }

        // Nor does the active additional list.
        let text = post_process_transcription_text(
            "we pay with chargebee".to_string(),
            &with_work_list(&[], &["ChargeBee"], true),
            &OutputLanguageEvidence::UserSelected("en".to_string()),
            &languages(&["en"]),
        );
        assert_eq!(text, "we pay with chargebee");
    }

    #[test]
    fn non_chinese_output_is_never_converted() {
        let settings = AppSettings {
            chinese_script: ChineseScript::TraditionalTw,
            ..Default::default()
        };
        for evidence in [
            OutputLanguageEvidence::ModelDetected("ja".to_string()),
            OutputLanguageEvidence::UserSelected("en".to_string()),
            OutputLanguageEvidence::TranslatedToEnglish,
        ] {
            let result = post_process_transcription_text(
                "学校に行きます".to_string(),
                &settings,
                &evidence,
                &languages(&["zh", "ja", "en"]),
            );

            assert_eq!(result, "学校に行きます", "{evidence:?}");
        }
    }

    #[test]
    fn mixed_chinese_english_detected_as_english_is_converted() {
        // #2239: Whisper tags mixed Mandarin/English runs as English.
        let settings = AppSettings {
            chinese_script: ChineseScript::TraditionalTw,
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let result = post_process_transcription_text(
            "欸我跟你说，我今天早上本来想要去咖啡厅工作，结果一打开电脑就发现，Oh my god, I forgot to charge my laptop last night.".to_string(),
            &settings,
            &OutputLanguageEvidence::ModelDetected("en".to_string()),
            &languages(&["zh", "en", "ja"]),
        );

        assert_eq!(
            result,
            "欸我跟你說，我今天早上本來想要去咖啡廳工作，結果一打開電腦就發現，Oh my god, I forgot to charge my laptop last night."
        );
    }

    #[test]
    fn preview_converts_mixed_text_but_not_japanese() {
        let preview = PreviewScript::new(
            ChineseScript::TraditionalTw,
            &OutputLanguageEvidence::Unknown,
        );
        assert_eq!(
            preview.convert("我跟你说，", "I forgot my laptop"),
            ("我跟你說，".to_string(), "I forgot my laptop".to_string())
        );
        assert_eq!(
            preview.convert("学校に", "行きます"),
            ("学校に".to_string(), "行きます".to_string())
        );
    }

    #[test]
    fn auto_detected_chinese_text_is_converted() {
        let settings = AppSettings {
            chinese_script: ChineseScript::Simplified,
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let result = post_process_transcription_text(
            "我們今天下午一起去學校圖書館看書，然後再去吃晚飯。".to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["zh", "en", "ja"]),
        );

        assert_eq!(result, "我们今天下午一起去学校图书馆看书，然后再去吃晚饭。");
    }

    #[test]
    fn portuguese_transcription_does_not_use_english_ui_filler_words() {
        let settings = AppSettings {
            app_language: "en".to_string(),
            selected_language: "pt-BR".to_string(),
            ..Default::default()
        };
        let supported = languages(&["en", "pt"]);
        let evidence =
            resolve_output_language_evidence(&settings, Some("pt"), false, &supported, false);

        let result = post_process_transcription_text(
            "eu vi um carro".to_string(),
            &settings,
            &evidence,
            &supported,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::UserSelected("pt".to_string())
        );
        assert_eq!(result, "eu vi um carro");
    }

    #[test]
    fn auto_language_without_detection_skips_gated_filler_removal() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };
        let evidence = resolve_output_language_evidence(
            &settings,
            None,
            false,
            &languages(&["en", "pt"]),
            false,
        );

        // Too short for a reliable text detection, so the gated "um" must
        // survive; the universal "uhm" is removed regardless.
        let result = post_process_transcription_text(
            "um uhm ok".to_string(),
            &settings,
            &evidence,
            &languages(&["en", "pt"]),
        );

        assert_eq!(evidence, OutputLanguageEvidence::Unknown);
        assert_eq!(result, "um ok");
    }

    #[test]
    fn unknown_evidence_with_confident_text_detection_removes_gated_fillers() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let result = post_process_transcription_text(
            "um so the weather forecast said it would probably rain throughout the whole weekend"
                .to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["en", "pt", "es", "de"]),
        );

        assert_eq!(
            result,
            "so the weather forecast said it would probably rain throughout the whole weekend"
        );
    }

    #[test]
    fn unknown_evidence_with_portuguese_text_preserves_um() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let result = post_process_transcription_text(
            "eu vi um carro na rua ontem de manhã quando fui ao mercado".to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["en", "pt", "es", "de"]),
        );

        assert_eq!(
            result,
            "eu vi um carro na rua ontem de manhã quando fui ao mercado"
        );
    }

    #[test]
    fn ignored_user_language_is_not_output_evidence() {
        let settings = AppSettings {
            // Parakeet V3 ignores language hints and auto-detects even when a
            // selection from the previously active model remains persisted.
            selected_language: "en".to_string(),
            ..Default::default()
        };
        let supported = languages(&["en", "de", "pt"]);

        let evidence = resolve_output_language_evidence(&settings, None, false, &supported, false);
        assert_eq!(evidence, OutputLanguageEvidence::Unknown);

        let result = post_process_transcription_text(
            "eu vi um carro".to_string(),
            &settings,
            &evidence,
            &supported,
        );
        assert_eq!(result, "eu vi um carro");
    }

    #[test]
    fn custom_words_read_back_are_not_a_transcript() {
        let words = [
            "Handy",
            "Qwen",
            "VRAM",
            "Claude",
            "Opus",
            "Codex",
            "GPT-6.1 Sol",
        ]
        .map(String::from);

        // The shapes Qwen3-ASR returned for recordings of room noise (#2498).
        for echo in [
            "Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol.",
            "手 Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol.",
            // Only the end of the list, as with a long one.
            "Claude Opus Codex GPT-6.1 Sol",
            // With a word of its own in front.
            "Ich bin ein Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol",
        ] {
            assert!(echoes_vocabulary(echo, &words), "{echo}");
        }

        for speech in [
            "",
            "Okay.",
            "I asked Claude to compare Opus and Codex on my Handy fork.",
            // Too few of them to tell from someone saying them.
            "Claude Opus",
            "GPT-6.1 Sol",
            // Not the order of the list.
            "Codex, Opus, Claude",
        ] {
            assert!(!echoes_vocabulary(speech, &words), "{speech}");
        }
        assert!(!echoes_vocabulary("Handy Qwen VRAM", &[]));
    }

    /// DanyWhere: a list of two custom words read back whole is the list
    /// too (2026-11-26: Dev's text section before a spoken instruction, a
    /// second of the start sound, came back as "DanyWhere, BeThLi", its two
    /// custom words, and went to History and the provider as the dictation).
    #[test]
    fn a_short_list_read_back_whole_is_not_a_transcript() {
        let two = ["DanyWhere", "BeThLi"].map(String::from);
        for echo in [
            "DanyWhere, BeThLi",
            "DanyWhere, BeThLi.",
            "danywhere bethli",
        ] {
            assert!(echoes_vocabulary(echo, &two), "{echo}");
        }
        for speech in [
            "DanyWhere",
            "BeThLi",
            // Not the order of the list.
            "BeThLi, DanyWhere",
            "Ich habe DanyWhere und BeThLi heute weiterentwickelt.",
        ] {
            assert!(!echoes_vocabulary(speech, &two), "{speech}");
        }
        // One custom word alone is something someone can say.
        let one = ["DanyWhere"].map(String::from);
        assert!(!echoes_vocabulary("DanyWhere", &one));
    }
}
