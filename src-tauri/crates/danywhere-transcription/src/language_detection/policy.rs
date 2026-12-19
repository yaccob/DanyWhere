//! Which language a transcription runs in. Ported from `autoLanguagePolicy`
//! in `@handy-computer/models`, plus Handy's single-language and Always rules.

use serde::Serialize;
use specta::Type;

use crate::model::{effective_language, supported_code};
use danywhere_core::model_spec::canonical_language_code;
use danywhere_core::settings::LanguageDetectionMode;

use danywhere_core::language_decision::LanguageSource;

/// What a model does with languages, from its catalog or probed capabilities.
pub struct ModelLanguages<'a> {
    /// The model's own codes; empty when language-agnostic or unknown.
    pub languages: &'a [String],
    /// The model detects the language itself.
    pub detects: bool,
    pub streaming: bool,
    /// DanyWhere: the engine that holds the model wants it told the language
    /// wherever the app can tell it, although it detects the language
    /// itself: its own detection gets languages wrong (a server's map says
    /// so, `danywhere_core::speech_model_map`).
    pub needs_language: bool,
}

/// How a transcription picks its language, decided before any audio.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// One language, no detection.
    Fixed {
        language: String,
        source: LanguageSource,
    },
    /// The model's own detection.
    Native,
    /// Handy's detector chooses between `languages` (the model's codes, in
    /// preference order); `allowed` holds the detector's label for each.
    Detect {
        languages: Vec<String>,
        allowed: Vec<String>,
        fallback: DetectFallback,
    },
}

/// What a detect plan uses when detection can't decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectFallback {
    /// The first preferred language.
    FirstLanguage,
    /// The model's own detection.
    Native,
}

/// How Auto works for a model and the languages the person speaks.
#[derive(Debug, Clone, PartialEq)]
pub enum AutoLanguage {
    /// The model detects the language itself.
    Native,
    /// The model has one language, or one of theirs fits it.
    Single(String),
    /// The detector chooses between these.
    Detect {
        languages: Vec<String>,
        allowed: Vec<String>,
    },
    /// The detector can't identify `undetectable`, which the model supports.
    /// `compatible` is every spoken language the model supports.
    Undetectable {
        compatible: Vec<String>,
        undetectable: Vec<String>,
    },
    /// None of the spoken languages fit the model.
    NoMatch,
}

/// The detector's label for `language` (`he` → `iw`), if it has one.
pub fn detector_label(labels: &[String], language: &str) -> Option<String> {
    let identity = canonical_language_code(&language.to_ascii_lowercase()).to_string();
    labels
        .iter()
        .find(|label| canonical_language_code(&label.to_ascii_lowercase()) == identity)
        .cloned()
}

/// Spoken languages this model supports, as its own codes, in preference
/// order, one per language.
fn compatible_preferences(languages: &[String], preferred: &[String]) -> Vec<String> {
    let mut compatible: Vec<String> = Vec::new();
    for preference in preferred {
        if let Some(code) = supported_code(preference, languages) {
            let identity = canonical_language_code(code);
            if !compatible
                .iter()
                .any(|c| canonical_language_code(c) == identity)
            {
                compatible.push(code.clone());
            }
        }
    }
    compatible
}

/// The model has more than one language.
fn is_multilingual(languages: &[String]) -> bool {
    languages
        .iter()
        .skip(1)
        .any(|l| canonical_language_code(l) != canonical_language_code(&languages[0]))
}

/// Whether Auto on this model needs Handy's detector, whatever the person
/// speaks (`requiresLanguageDetector`).
pub fn requires_language_detector(model: &ModelLanguages) -> bool {
    !model.detects && is_multilingual(model.languages)
}

pub fn auto_language(
    model: &ModelLanguages,
    preferred: &[String],
    labels: &[String],
) -> AutoLanguage {
    if model.detects {
        return AutoLanguage::Native;
    }
    if !is_multilingual(model.languages) {
        return AutoLanguage::Single(effective_language(
            "auto",
            preferred,
            model.languages,
            false,
        ));
    }
    let compatible = compatible_preferences(model.languages, preferred);
    let allowed: Vec<Option<String>> = compatible
        .iter()
        .map(|language| detector_label(labels, language))
        .collect();
    match compatible.len() {
        0 => AutoLanguage::NoMatch,
        1 => AutoLanguage::Single(compatible[0].clone()),
        _ if allowed.iter().any(Option::is_none) => AutoLanguage::Undetectable {
            undetectable: compatible
                .iter()
                .zip(&allowed)
                .filter(|(_, label)| label.is_none())
                .map(|(language, _)| language.clone())
                .collect(),
            compatible,
        },
        _ => AutoLanguage::Detect {
            languages: compatible,
            allowed: allowed.into_iter().flatten().collect(),
        },
    }
}

/// The plan for one transcription. `intent` is the persisted selection
/// (`"auto"` or a code); an explicit language the model supports always wins.
pub fn plan(
    intent: &str,
    preferred: &[String],
    model: &ModelLanguages,
    mode: LanguageDetectionMode,
    labels: &[String],
) -> Plan {
    if model.languages.is_empty() {
        // Language-agnostic or unknown: the engine decides, and a concrete
        // intent is passed on to be gated against the loaded model.
        return match intent {
            "auto" => Plan::Native,
            language => Plan::Fixed {
                language: language.to_string(),
                source: LanguageSource::Selected,
            },
        };
    }
    if intent != "auto" {
        if let Some(code) = supported_code(intent, model.languages) {
            return Plan::Fixed {
                language: code.clone(),
                source: LanguageSource::Selected,
            };
        }
    }

    match auto_language(model, preferred, labels) {
        AutoLanguage::Native => {
            // DanyWhere: a model that is to be told the language is planned
            // for as "Always" plans: one spoken language is told, between
            // several the detector chooses, and the model's own detection
            // stays where neither can say it.
            let told = mode == LanguageDetectionMode::Always || model.needs_language;
            if told && !model.streaming {
                let unrestricted = ModelLanguages {
                    detects: false,
                    ..*model
                };
                match auto_language(&unrestricted, preferred, labels) {
                    AutoLanguage::Detect { languages, allowed } => {
                        return Plan::Detect {
                            languages,
                            allowed,
                            fallback: DetectFallback::Native,
                        };
                    }
                    // Limited to one language, Auto is that language.
                    AutoLanguage::Single(language) => {
                        return Plan::Fixed {
                            language,
                            source: LanguageSource::Selected,
                        };
                    }
                    _ => {}
                }
            }
            Plan::Native
        }
        AutoLanguage::Single(language) => Plan::Fixed {
            source: if is_multilingual(model.languages) {
                LanguageSource::Selected
            } else {
                LanguageSource::Model
            },
            language,
        },
        AutoLanguage::Detect { languages, allowed } => Plan::Detect {
            languages,
            allowed,
            fallback: DetectFallback::FirstLanguage,
        },
        AutoLanguage::Undetectable { compatible, .. } => Plan::Fixed {
            language: compatible[0].clone(),
            source: LanguageSource::Fallback,
        },
        AutoLanguage::NoMatch => Plan::Fixed {
            language: effective_language("auto", preferred, model.languages, false),
            source: LanguageSource::Fallback,
        },
    }
}

/// What the language picker shows: the language a transcription will run in,
/// or Auto when it's decided per transcription. Derived from [`plan`], so it
/// can't disagree with what transcription does.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LanguageStatus {
    /// The language they picked.
    Selected { language: String },
    /// Decided per transcription: the model's own detection, or Handy's.
    Auto,
    /// Auto needs Handy's detector, which isn't downloaded; `fallback` (the
    /// first preferred language) is used until it is.
    DetectorMissing { fallback: String },
    /// Auto can't work here; `language` is used instead.
    AutoUnavailable {
        language: String,
        reason: AutoUnavailableReason,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutoUnavailableReason {
    /// Only one of their languages (or only one at all) fits the model.
    OneLanguage,
    /// The detector can't identify these spoken languages.
    Undetectable { languages: Vec<String> },
    /// None of their languages fit the model.
    NoMatch,
    /// DanyWhere: the model finds the language itself, but the server that
    /// runs it wants it told (`ModelLanguages::needs_language`): it gets
    /// their one language that fits it.
    ServerTellsLanguage,
}

pub fn status(
    intent: &str,
    preferred: &[String],
    model: &ModelLanguages,
    mode: LanguageDetectionMode,
    labels: &[String],
    detector_ready: bool,
) -> LanguageStatus {
    let explicit = intent != "auto"
        && (model.languages.is_empty() || supported_code(intent, model.languages).is_some());
    match plan(intent, preferred, model, mode, labels) {
        Plan::Native => LanguageStatus::Auto,
        Plan::Detect {
            languages,
            fallback: DetectFallback::FirstLanguage,
            ..
        } if !detector_ready => LanguageStatus::DetectorMissing {
            fallback: languages[0].clone(),
        },
        Plan::Detect { .. } => LanguageStatus::Auto,
        Plan::Fixed { language, .. } if explicit => LanguageStatus::Selected { language },
        Plan::Fixed { language, .. } => LanguageStatus::AutoUnavailable {
            reason: match auto_language(model, preferred, labels) {
                AutoLanguage::Undetectable { undetectable, .. } => {
                    AutoUnavailableReason::Undetectable {
                        languages: undetectable,
                    }
                }
                AutoLanguage::NoMatch => AutoUnavailableReason::NoMatch,
                // DanyWhere: the model finds the language itself, and is
                // told one only because the server wants it told.
                AutoLanguage::Native if model.needs_language => {
                    AutoUnavailableReason::ServerTellsLanguage
                }
                _ => AutoUnavailableReason::OneLanguage,
            },
            language,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AutoUnavailableReason::{NoMatch, OneLanguage, Undetectable};
    use DetectFallback::{FirstLanguage, Native};
    use LanguageDetectionMode::{Always, WhenNeeded};
    use LanguageSource::{Fallback, Model, Selected};

    fn codes(list: &str) -> Vec<String> {
        list.split_whitespace().map(String::from).collect()
    }

    const LABELS: &str = "de en es fr iw ja zh";

    fn model(languages: &[String], detects: bool, streaming: bool) -> ModelLanguages<'_> {
        ModelLanguages {
            languages,
            detects,
            streaming,
            needs_language: false,
        }
    }

    /// A model that detects the language itself, held by an engine that
    /// wants it told the language (Qwen3-ASR on DanyWhere's server).
    fn told(languages: &[String]) -> ModelLanguages<'_> {
        ModelLanguages {
            needs_language: true,
            ..model(languages, true, false)
        }
    }

    fn plan_on(
        model: &ModelLanguages,
        intent: &str,
        spoken: &str,
        mode: LanguageDetectionMode,
    ) -> Plan {
        plan(intent, &codes(spoken), model, mode, &codes(LABELS))
    }

    fn fixed(language: &str, source: LanguageSource) -> Plan {
        Plan::Fixed {
            language: language.into(),
            source,
        }
    }

    fn detect(languages: &str, allowed: &str, fallback: DetectFallback) -> Plan {
        Plan::Detect {
            languages: codes(languages),
            allowed: codes(allowed),
            fallback,
        }
    }

    #[test]
    fn needs_the_detector_only_without_native_multilingual_detection() {
        let (multi, one) = (codes("en de"), codes("en"));
        assert!(requires_language_detector(&model(&multi, false, false)));
        assert!(!requires_language_detector(&model(&multi, true, false)));
        assert!(!requires_language_detector(&model(&one, false, false)));
    }

    #[test]
    fn plans_the_language_without_native_detection() {
        let languages = codes("en he fr yue");
        let canary = model(&languages, false, false);
        // The spoken languages it supports, in order, as the detector's labels.
        let both = detect("he en", "iw en", FirstLanguage);
        assert_eq!(plan_on(&canary, "auto", "he ja en", WhenNeeded), both);
        assert_eq!(
            plan_on(&canary, "auto", "ja fr", WhenNeeded),
            fixed("fr", Selected)
        );
        assert_eq!(
            plan_on(&canary, "auto", "yue en", WhenNeeded),
            fixed("yue", Fallback)
        );
        assert_eq!(
            plan_on(&canary, "auto", "ja", WhenNeeded),
            fixed("en", Fallback)
        );
        assert_eq!(
            plan_on(&canary, "fr", "he en", Always),
            fixed("fr", Selected)
        );

        let english = codes("en");
        let parakeet = model(&english, false, false);
        assert_eq!(
            plan_on(&parakeet, "auto", "de en", Always),
            fixed("en", Model)
        );
    }

    #[test]
    fn native_detection_is_kept_unless_always_and_not_streaming() {
        let languages = codes("en de");
        let whisper = model(&languages, true, false);
        let always = detect("en de", "en de", Native);
        assert_eq!(plan_on(&whisper, "auto", "en de", WhenNeeded), Plan::Native);
        assert_eq!(plan_on(&whisper, "auto", "en de", Always), always);
        assert_eq!(plan_on(&whisper, "auto", "en", WhenNeeded), Plan::Native);
        assert_eq!(
            plan_on(&whisper, "auto", "en ja", Always),
            fixed("en", Selected)
        );
        let streaming = model(&languages, true, true);
        assert_eq!(plan_on(&streaming, "auto", "en de", Always), Plan::Native);
        assert_eq!(plan_on(&streaming, "auto", "en", Always), Plan::Native);
    }

    // DanyWhere: Qwen3-ASR on a Sharplight server took Chinese for English
    // when Auto left the language to it (the coordinator's probe of
    // 2026-12-11). Marked `needs_language`, Auto plans for it as "Always"
    // does: one spoken language is told, between several DanyWhere's
    // detector chooses, and where that can't decide the model's own
    // detection stays, as before.
    #[test]
    fn a_model_that_needs_its_language_told_gets_one_where_auto_can_say_it() {
        let languages = codes("en de ja zh fr");
        let qwen = told(&languages);
        for mode in [WhenNeeded, Always] {
            // One spoken language: told.
            assert_eq!(
                plan_on(&qwen, "auto", "zh", mode),
                fixed("zh", Selected),
                "{mode:?}"
            );
            // One of theirs the model has: told.
            assert_eq!(
                plan_on(&qwen, "auto", "ko zh", mode),
                fixed("zh", Selected),
                "{mode:?}"
            );
            // Several: DanyWhere's detector chooses among them, and the
            // model's own detection where it can't.
            assert_eq!(
                plan_on(&qwen, "auto", "ja en", mode),
                detect("ja en", "ja en", Native),
                "{mode:?}"
            );
            // A chosen language is told as before.
            assert_eq!(
                plan_on(&qwen, "fr", "ja en", mode),
                fixed("fr", Selected),
                "{mode:?}"
            );
            // None of theirs fits: its own detection, as before.
            assert_eq!(plan_on(&qwen, "auto", "ko", mode), Plan::Native, "{mode:?}");
        }
        // Without the mark nothing changes.
        let qwen_here = model(&languages, true, false);
        assert_eq!(plan_on(&qwen_here, "auto", "zh", WhenNeeded), Plan::Native);
        // A stream keeps its own detection: the detector needs the whole
        // recording.
        let streaming = ModelLanguages {
            streaming: true,
            ..told(&languages)
        };
        assert_eq!(plan_on(&streaming, "auto", "zh", WhenNeeded), Plan::Native);
    }

    #[test]
    fn the_picker_says_which_language_a_model_that_needs_one_is_told() {
        let languages = codes("en de ja zh fr");
        let qwen = told(&languages);
        let labels = codes(LABELS);
        assert_eq!(
            status("auto", &codes("zh"), &qwen, WhenNeeded, &labels, true),
            LanguageStatus::AutoUnavailable {
                language: "zh".into(),
                reason: AutoUnavailableReason::ServerTellsLanguage,
            }
        );
        // So it is with "Always" and with one of theirs the model has.
        assert_eq!(
            status("auto", &codes("ko zh"), &qwen, Always, &labels, true),
            LanguageStatus::AutoUnavailable {
                language: "zh".into(),
                reason: AutoUnavailableReason::ServerTellsLanguage,
            }
        );
        // "Always" without the mark keeps saying why as before.
        let whisper = model(&languages, true, false);
        assert_eq!(
            status("auto", &codes("zh"), &whisper, Always, &labels, true),
            LanguageStatus::AutoUnavailable {
                language: "zh".into(),
                reason: OneLanguage,
            }
        );
        // Between several it is Auto, whether or not the detector is there:
        // without it the model's own detection decides.
        for ready in [true, false] {
            assert_eq!(
                status("auto", &codes("ja en"), &qwen, WhenNeeded, &labels, ready),
                LanguageStatus::Auto
            );
        }
    }

    // Nemotron Streaming as the catalog describes it: 32 variants with a
    // region, its own detection, a live preview.
    #[test]
    fn nemotron_streaming_takes_a_chosen_language_and_detects_the_rest_itself() {
        let nemotron = danywhere_core::catalog::CATALOG
            .iter()
            .find(|d| {
                d.id.starts_with("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/")
            })
            .expect("Nemotron Streaming is on offer");
        let languages = nemotron.caps.languages.clone().expect("it lists languages");
        let streaming = model(
            &languages,
            nemotron.caps.supports_language_detect == Some(true),
            nemotron.caps.supports_streaming == Some(true),
        );
        let labels = codes(LABELS);

        // A chosen language it hears runs as its own variant.
        assert_eq!(
            plan_on(&streaming, "de", "de en", WhenNeeded),
            fixed("de-DE", Selected)
        );
        assert_eq!(
            plan_on(&streaming, "en", "de en", Always),
            fixed("en-US", Selected)
        );
        // Auto is its own detection, also with "Always": DanyWhere's detector
        // needs the whole recording, which a live preview doesn't have.
        for mode in [WhenNeeded, Always] {
            assert_eq!(plan_on(&streaming, "auto", "de en", mode), Plan::Native);
            assert_eq!(plan_on(&streaming, "auto", "de", mode), Plan::Native);
        }
        // A language it doesn't hear (Slovenian) is not refused: its own
        // detection picks among the languages it has, and the picker says Auto.
        assert_eq!(plan_on(&streaming, "sl", "sl", WhenNeeded), Plan::Native);
        assert_eq!(plan_on(&streaming, "auto", "sl", WhenNeeded), Plan::Native);
        assert_eq!(
            status("sl", &codes("sl"), &streaming, WhenNeeded, &labels, true),
            LanguageStatus::Auto
        );
        assert_eq!(
            status("de", &codes("de en"), &streaming, WhenNeeded, &labels, true),
            LanguageStatus::Selected {
                language: "de-DE".into()
            }
        );
    }

    #[test]
    fn status_shows_what_transcription_does() {
        let languages = codes("en de fr yue");
        let canary = model(&languages, false, false);
        let labels = codes(LABELS);
        let auto = |spoken: &str, ready| {
            status("auto", &codes(spoken), &canary, WhenNeeded, &labels, ready)
        };
        let unavailable = |language: &str, reason| LanguageStatus::AutoUnavailable {
            language: language.into(),
            reason,
        };
        let missing = LanguageStatus::DetectorMissing {
            fallback: "de".into(),
        };
        let undetectable = Undetectable {
            languages: codes("yue"),
        };
        assert_eq!(auto("de en", true), LanguageStatus::Auto);
        assert_eq!(auto("de en", false), missing);
        assert_eq!(auto("fr ja", true), unavailable("fr", OneLanguage));
        assert_eq!(auto("yue en", true), unavailable("yue", undetectable));
        assert_eq!(auto("ja", true), unavailable("en", NoMatch));
    }
}
