//! How the runs of one transcription are set up on the loaded model,
//! whichever engine holds it: the language and the task from what the model
//! advertises, the word lists where it takes them, and what is known of the
//! output's language.

use super::TranscriptionManager;
use crate::engine_types::{LoadedInfo, RunOptions, Task};
use crate::language_detection::speech::speech_head;
use crate::language_detection::{IdentifyError, Plan};
use danywhere_audio::audio_toolkit::OutputLanguageEvidence;
use danywhere_audio::recorder::create_smoothed_detector;
use danywhere_core::language_decision::{LanguageDecision, LanguageSource};
use danywhere_core::settings::AppSettings;
use log::{debug, info, warn};

/// How every run of one transcription (each chunk, or a whole clip) is
/// configured on the loaded model, and what post-processing needs to know.
pub(super) struct RunSetup {
    pub(super) run_options: RunOptions,
    /// The language every run uses, and how it was chosen.
    pub(super) language: LanguageDecision,
    pub(super) languages: Vec<String>,
    pub(super) applied_language_hint: Option<String>,
    pub(super) output_was_translated: bool,
    /// DanyWhere: the model takes the word lists as vocabulary
    /// (`LoadedInfo::supports_vocabulary`).
    pub(super) takes_vocabulary: bool,
}

impl RunSetup {
    /// The language the runs were in. When the model decided, the language
    /// it reported (if any).
    pub(super) fn spoken_language(
        &self,
        model_detected_language: Option<&str>,
    ) -> LanguageDecision {
        let mut decision = self.language.clone();
        if decision.language.is_none() {
            decision.language = model_detected_language
                .filter(|language| !language.is_empty() && *language != "auto")
                .map(str::to_string);
        }
        decision
    }

    /// What the output language is known to be, given the model's own
    /// detection when it reported one.
    pub(super) fn output_language(
        &self,
        settings: &AppSettings,
        model_detected_language: Option<String>,
    ) -> OutputLanguageEvidence {
        with_model_detected_language(
            resolve_output_language_evidence(
                settings,
                self.applied_language_hint.as_deref(),
                self.language.source == LanguageSource::Detected,
                &self.languages,
                self.output_was_translated,
            ),
            model_detected_language,
        )
    }
}

impl TranscriptionManager {
    /// How a transcription on `model_id` picks its language, decided before
    /// any audio. Computed fresh each time and never written back to
    /// settings, so the persisted intent survives switching models and back.
    pub(super) fn language_plan(
        &self,
        settings: &AppSettings,
        model_id: &str,
        info: &LoadedInfo,
    ) -> Plan {
        let model = self.model_manager.get_model_info(model_id);
        crate::language_detection::plan_for(
            settings,
            model.as_ref(),
            info.capabilities.supports_streaming,
            self.server_tells_language(model_id, false),
        )
    }

    /// What the language picker and the tray's language menu show for a
    /// transcription on `model_id` with `settings`: the language a server
    /// that runs it is told by the same answer as
    /// [`language_plan`](Self::language_plan)'s, for the next transcription.
    pub fn language_status(
        &self,
        settings: &AppSettings,
        model_id: &str,
    ) -> crate::language_detection::LanguageStatus {
        let model = self.model_manager.get_model_info(model_id);
        crate::language_detection::status_for(
            settings,
            model.as_ref(),
            self.model_manager.language_detector_ready(),
            self.server_tells_language(model_id, true),
        )
    }

    /// Resolves `plan` with the transcription's `audio` into the run setup
    /// every run of it uses. Detection runs only for a detect plan.
    pub(super) fn setup_for(
        &self,
        info: &LoadedInfo,
        settings: &AppSettings,
        plan: &Plan,
        audio: &[f32],
    ) -> RunSetup {
        // No VAD pass when the detector isn't there to use the speech.
        let identifier = self
            .host
            .language
            .as_ref()
            .filter(|identifier| plan.detects() && identifier.ready());
        let speech = if !plan.detects() {
            Some(Vec::new())
        } else {
            identifier.map(|_| self.detection_speech(settings, audio))
        };
        let language = plan.decide(speech.as_deref(), |speech, allowed| {
            identifier.map_or(Err(IdentifyError::Missing), |identifier| {
                self.work_step(crate::language_detection::identifier::LONGEST);
                identifier.identify(speech, allowed)
            })
        });
        info!(
            "Transcription language: {} ({:?})",
            language.intent(),
            language.source
        );
        run_setup(info, settings, language)
    }

    /// The first window of speech in `audio`: silence is always cut out by
    /// VAD first, whatever `vad_enabled` says, so the window is all speech.
    fn detection_speech(&self, settings: &AppSettings, audio: &[f32]) -> Vec<f32> {
        create_smoothed_detector()
            .and_then(|mut vad| {
                speech_head(
                    &mut vad,
                    audio,
                    settings.language_detection_window_samples(),
                )
            })
            .unwrap_or_else(|e| {
                warn!("Language detection: VAD failed: {e:#}");
                Vec::new()
            })
    }
}

/// The loaded model's live capabilities (cheap GGUF-metadata reads) are the
/// source of truth, not the ModelManager copy; translate is gated on what the
/// model advertises.
pub(super) fn run_setup(
    info: &LoadedInfo,
    settings: &AppSettings,
    language: LanguageDecision,
) -> RunSetup {
    let model_supports_translate = info.capabilities.supports_translate;
    let languages = info.capabilities.languages.clone();
    debug!(
        "Speech model '{}' on '{}': vocabulary={}, translate={}, languages={:?}",
        danywhere_core::model_choice::for_log(&settings.selected_model),
        info.backend,
        info.supports_vocabulary,
        model_supports_translate,
        languages
    );

    let run_plan = run_plan_for(
        settings.translate_to_english,
        language.intent(),
        &languages,
        model_supports_translate,
    );
    let output_was_translated = run_plan.target_language.as_deref() == Some("en");
    let applied_language_hint = run_plan.language.clone();
    if applied_language_hint.is_none()
        && matches!(
            language.source,
            LanguageSource::Detected | LanguageSource::Fallback
        )
    {
        if let Some(chosen) = &language.language {
            warn!(
                "Language '{}' isn't one the loaded model advertises ({:?}); it runs without a language",
                chosen, languages
            );
        }
    }
    // The model wasn't told a language, so record what it reports instead.
    let language = if applied_language_hint.is_none() && language.language.is_some() {
        LanguageDecision {
            language: None,
            source: LanguageSource::Model,
        }
    } else {
        language
    };

    let run_options = RunOptions {
        task: run_plan.task,
        language: run_plan.language,
        target_language: run_plan.target_language,
        vocabulary: vocabulary_for_model(info.supports_vocabulary, settings),
        only_here: danywhere_core::model_choice::only_here(&settings.selected_model),
    };

    debug!(
        "Run: task={:?}, language={:?}, vocabulary_terms={}",
        run_options.task,
        run_options.language,
        run_options.vocabulary.len()
    );

    RunSetup {
        run_options,
        language,
        languages,
        applied_language_hint,
        output_was_translated,
        takes_vocabulary: info.supports_vocabulary,
    }
}

/// Resolve how confidently Handy knows the language of the text produced by a
/// transcription run. The UI language is deliberately not part of this
/// decision.
pub(super) fn resolve_output_language_evidence(
    settings: &AppSettings,
    applied_language_hint: Option<&str>,
    detected: bool,
    supported_languages: &[String],
    translated_to_english: bool,
) -> OutputLanguageEvidence {
    if translated_to_english {
        return OutputLanguageEvidence::TranslatedToEnglish;
    }

    // Stored language intent is only evidence when this specific engine run
    // actually received the hint. Some multilingual engines (notably Parakeet
    // V3) always auto-detect and ignore the selection, and a requested hint is
    // dropped when the loaded model does not advertise it (`run_plan_for`).
    if let Some(language) = applied_language_hint.filter(|lang| !lang.is_empty() && *lang != "auto")
    {
        if detected {
            return OutputLanguageEvidence::Detected(language.to_string());
        }
        if settings.selected_language != "auto"
            && danywhere_core::model_spec::canonical_language_code(&settings.selected_language)
                == danywhere_core::model_spec::canonical_language_code(language)
        {
            return OutputLanguageEvidence::UserSelected(language.to_string());
        }

        // The engine may have required a concrete fallback even though the
        // user's persisted language was auto or unsupported.
        return OutputLanguageEvidence::ModelConstrained(language.to_string());
    }

    // A single-language model has a known output language without needing a
    // selectable language hint.
    if let [language] = supported_languages {
        return OutputLanguageEvidence::ModelConstrained(language.clone());
    }

    OutputLanguageEvidence::Unknown
}

/// Upgrade [`OutputLanguageEvidence::Unknown`] with the language the model
/// itself detected during the run (audio-based LID, e.g. Whisper in auto
/// mode). Stronger evidence resolved before the run is never overridden.
fn with_model_detected_language(
    evidence: OutputLanguageEvidence,
    detected: Option<String>,
) -> OutputLanguageEvidence {
    match (evidence, detected) {
        (OutputLanguageEvidence::Unknown, Some(language))
            if !language.is_empty() && language != "auto" =>
        {
            OutputLanguageEvidence::ModelDetected(language)
        }
        (evidence, _) => evidence,
    }
}

/// Custom words for the run's `vocabulary`, in priority order: the active
/// additional word list, then the global one. Empty for models that take no
/// vocabulary and rely on fuzzy correction instead.
fn vocabulary_for_model(supports_vocabulary: bool, settings: &AppSettings) -> Vec<String> {
    if supports_vocabulary {
        danywhere_core::word_lists::merged_vocabulary(settings)
    } else {
        Vec::new()
    }
}

struct RunPlan {
    task: Task,
    language: Option<String>,
    target_language: Option<String>,
}

/// Build the language and task of a run, shared by batch and live streaming
/// paths.
fn run_plan_for(
    translate_to_english: bool,
    effective_language: &str,
    model_languages: &[String],
    model_supports_translate: bool,
) -> RunPlan {
    let requested_language = match effective_language {
        "auto" => None,
        other => Some(other.to_string()),
    };
    // Only pass a language the loaded model actually advertises; otherwise
    // auto-detect rather than failing. Language-agnostic models report an empty
    // list, so they always stay on auto.
    let language = requested_language.filter(|lang| model_languages.iter().any(|l| l == lang));
    let (task, target_language) = translation_task(
        translate_to_english,
        model_supports_translate,
        language.as_deref(),
    );

    RunPlan {
        task,
        language,
        target_language,
    }
}

/// Decide a run's task + translation target from settings.
///
/// "Translate to English" only fires where the model advertises translation,
/// and then names its target: without one a model may take the *source* for it.
/// An English source is skipped entirely — en→en is not a real translation, and
/// it's reachable by default since auto-detect-less models coerce intent to "en".
///
/// Returns `(task, target_language)` ready to drop into `RunOptions`.
fn translation_task(
    translate_to_english: bool,
    model_supports_translate: bool,
    source_language: Option<&str>,
) -> (Task, Option<String>) {
    let translate_to_en =
        translate_to_english && model_supports_translate && source_language != Some("en");
    if translate_to_en {
        (Task::Translate, Some("en".to_string()))
    } else {
        (Task::Transcribe, None)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{languages, with_work_list};
    use super::*;

    #[test]
    fn norwegian_alias_is_recorded_as_user_selected_evidence() {
        let settings = AppSettings {
            selected_language: "no".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("nb"),
            false,
            &languages(&["nb"]),
            false,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::UserSelected("nb".to_string())
        );
    }

    #[test]
    fn model_detected_language_upgrades_unknown_evidence_only() {
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, Some("en".to_string())),
            OutputLanguageEvidence::ModelDetected("en".to_string())
        );
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, Some("auto".to_string())),
            OutputLanguageEvidence::Unknown
        );
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, None),
            OutputLanguageEvidence::Unknown
        );
        assert_eq!(
            with_model_detected_language(
                OutputLanguageEvidence::UserSelected("pt".to_string()),
                Some("en".to_string())
            ),
            OutputLanguageEvidence::UserSelected("pt".to_string())
        );
    }

    #[test]
    fn auto_language_uses_single_language_model_as_evidence() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let evidence =
            resolve_output_language_evidence(&settings, None, false, &languages(&["en"]), false);

        assert_eq!(
            evidence,
            OutputLanguageEvidence::ModelConstrained("en".to_string())
        );
    }

    #[test]
    fn unsupported_explicit_language_uses_model_fallback_as_evidence() {
        let settings = AppSettings {
            selected_language: "pt".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("en"),
            false,
            &languages(&["en", "de"]),
            false,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::ModelConstrained("en".to_string())
        );
    }

    #[test]
    fn an_unapplied_language_is_not_output_evidence() {
        let settings = AppSettings {
            selected_language: "en".to_string(),
            ..Default::default()
        };
        let supported = languages(&[]);
        let plan = run_plan_for(false, "en", &supported, false);

        assert_eq!(plan.language, None);
        assert_eq!(
            resolve_output_language_evidence(
                &settings,
                plan.language.as_deref(),
                false,
                &supported,
                false,
            ),
            OutputLanguageEvidence::Unknown
        );
    }

    #[test]
    fn translated_output_is_treated_as_english() {
        let settings = AppSettings {
            selected_language: "pt".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("pt"),
            false,
            &languages(&["en", "pt"]),
            true,
        );

        assert_eq!(evidence, OutputLanguageEvidence::TranslatedToEnglish);
    }

    #[test]
    fn run_plan_for_skips_english_translation() {
        let plan = run_plan_for(true, "en", &languages(&["en", "es"]), true);

        assert!(matches!(plan.task, Task::Transcribe));
        assert_eq!(plan.language.as_deref(), Some("en"));
        assert_eq!(plan.target_language, None);
    }

    #[test]
    fn run_plan_for_translates_supported_non_english() {
        let plan = run_plan_for(true, "es", &languages(&["en", "es"]), true);

        assert!(matches!(plan.task, Task::Translate));
        assert_eq!(plan.language.as_deref(), Some("es"));
        assert_eq!(plan.target_language.as_deref(), Some("en"));
    }

    #[test]
    fn run_plan_for_requires_model_translation_support() {
        let plan = run_plan_for(true, "es", &languages(&["en", "es"]), false);

        assert!(matches!(plan.task, Task::Transcribe));
        assert_eq!(plan.language.as_deref(), Some("es"));
        assert_eq!(plan.target_language, None);
    }

    #[test]
    fn the_model_gets_the_active_word_list_before_the_global_one() {
        let settings = with_work_list(&["Sayuri", "Jira"], &["Jira", "Confluence"], true);
        assert_eq!(
            vocabulary_for_model(true, &settings),
            vec!["Jira", "Confluence", "Sayuri"]
        );
        let inactive = with_work_list(&["Sayuri"], &["Jira"], false);
        assert_eq!(vocabulary_for_model(true, &inactive), vec!["Sayuri"]);
        assert!(vocabulary_for_model(false, &settings).is_empty());
    }

    /// A loaded model with or without `Feature::Vocabulary`.
    fn loaded_info(supports_vocabulary: bool) -> LoadedInfo {
        LoadedInfo {
            arch: "test".to_string(),
            variant: "test".to_string(),
            backend: "cpu".to_string(),
            device: "cpu".to_string(),
            on_gpu: false,
            capabilities: crate::engine_types::Capabilities {
                languages: languages(&["en"]),
                supports_language_detect: true,
                supports_translate: false,
                supports_streaming: false,
            },
            supports_vocabulary,
        }
    }

    /// DanyWhere: whether the model took the word lists goes with every
    /// run's setup, so the transcription can say it (`word_list_check`).
    #[test]
    fn the_run_setup_says_whether_the_model_takes_the_word_lists() {
        let settings = with_work_list(&["Sayuri"], &[], false);
        let language = || LanguageDecision {
            language: Some("en".to_string()),
            source: LanguageSource::Selected,
        };
        let whisper = run_setup(&loaded_info(true), &settings, language());
        assert!(whisper.takes_vocabulary);
        assert_eq!(whisper.run_options.vocabulary, vec!["Sayuri"]);
        let parakeet = run_setup(&loaded_info(false), &settings, language());
        assert!(!parakeet.takes_vocabulary);
        assert!(parakeet.run_options.vocabulary.is_empty());
        // Without words the model still takes vocabulary: no candidates
        // either way.
        let without_words = run_setup(&loaded_info(true), &AppSettings::default(), language());
        assert!(without_words.takes_vocabulary);
    }
}
