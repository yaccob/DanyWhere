//! DanyWhere: whether a dictation on this computer may ask a spoken-language
//! detector, so that one has to be on disk: what a model's download brings
//! along ([`model_needs_detector`]), and what an installation fetches by
//! itself when the detector it has goes ([`detector_needed`]).

use danywhere_core::model_spec::ModelInfo;
use danywhere_core::profiles::{default_values, ProfileValues};
use danywhere_core::settings::AppSettings;

use super::policy::requires_language_detector;
use super::{model_languages, plan_for};

/// Whether Auto needs a detector with `model`, which doesn't find the
/// language itself.
pub fn model_needs_detector(model: &ModelInfo) -> bool {
    requires_language_detector(&model_languages(
        Some(model),
        model.supports_streaming,
        false,
    ))
}

/// Whether a dictation on this computer may ask a detector: one of the
/// `models` that are downloaded doesn't find the language itself, or the
/// defaults or a profile have the detector choose for a downloaded model
/// that does (Auto, detected always, between several languages the person
/// speaks: [`plan_for`]). Nothing here asks for one while every dictation is
/// a server's, without a model on this computer.
pub fn detector_needed(settings: &AppSettings, models: &[ModelInfo]) -> bool {
    let downloaded = || models.iter().filter(|model| model.is_downloaded);
    downloaded().any(model_needs_detector)
        || chosen_values(settings).any(|values| {
            let mut chosen = settings.clone();
            values.apply_to(&mut chosen);
            downloaded()
                .find(|model| {
                    model.id == danywhere_core::model_choice::model_of(&chosen.selected_model)
                })
                .is_some_and(|model| {
                    plan_for(&chosen, Some(model), model.supports_streaming, false).detects()
                })
        })
}

/// The values dictations run with: those in use, the defaults' and every
/// profile's.
fn chosen_values(settings: &AppSettings) -> impl Iterator<Item = ProfileValues> + '_ {
    [
        ProfileValues::from_settings(settings),
        default_values(settings),
    ]
    .into_iter()
    .chain(
        settings
            .profiles
            .iter()
            .map(|profile| profile.values.clone()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::catalog::CATALOG;
    use danywhere_core::model_spec::DiskStatus;
    use danywhere_core::profiles::profile_for_test;
    use danywhere_core::settings::{get_default_settings, LanguageDetectionMode};

    const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
    const CANARY: &str = "handy-computer/canary-1b-v2-gguf/";

    /// The catalog's model whose id begins with `prefix`.
    fn model(prefix: &str, is_downloaded: bool) -> ModelInfo {
        let descriptor = CATALOG
            .iter()
            .find(|model| model.id.starts_with(prefix))
            .unwrap_or_else(|| panic!("the catalog has {prefix}"));
        descriptor.to_model_info(&DiskStatus {
            is_downloaded,
            ..DiskStatus::default()
        })
    }

    /// Someone who speaks German and English and dictates with the model
    /// whose id begins with `prefix`, the language on Auto.
    fn on_auto(prefix: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.selected_model = model(prefix, true).id;
        settings.selected_language = "auto".to_string();
        settings.spoken_languages = vec!["de".to_string(), "en".to_string()];
        settings
    }

    #[test]
    fn a_downloaded_model_that_cant_tell_the_language_needs_a_detector() {
        assert!(model_needs_detector(&model(CANARY, true)));
        assert!(!model_needs_detector(&model(ULTRA, true)));
        // Whatever is chosen now: its own download brings one along too.
        let settings = on_auto(ULTRA);
        let here = [model(ULTRA, true), model(CANARY, true)];
        assert!(detector_needed(&settings, &here));
        // On offer, but not here.
        let here = [model(ULTRA, true), model(CANARY, false)];
        assert!(!detector_needed(&settings, &here));
    }

    #[test]
    fn auto_with_a_model_that_tells_the_language_needs_one_only_when_always_asked() {
        let here = [model(ULTRA, true)];
        let mut settings = on_auto(ULTRA);
        settings.language_detection = LanguageDetectionMode::WhenNeeded;
        assert!(!detector_needed(&settings, &here));

        settings.language_detection = LanguageDetectionMode::Always;
        assert!(detector_needed(&settings, &here));

        // Nothing to choose: one language, spoken or selected.
        let mut one = settings.clone();
        one.spoken_languages = vec!["de".to_string()];
        assert!(!detector_needed(&one, &here));
        let mut german = settings.clone();
        german.selected_language = "de".to_string();
        assert!(!detector_needed(&german, &here));
    }

    #[test]
    fn one_profile_that_asks_a_detector_is_enough() {
        let here = [model(ULTRA, true)];
        let mut settings = on_auto(ULTRA);
        settings.language_detection = LanguageDetectionMode::WhenNeeded;
        assert!(!detector_needed(&settings, &here));
        let mail = profile_for_test(&settings, "mail", "Mail", |values| {
            *values = ProfileValues::from_settings(&settings);
            values.language_detection = LanguageDetectionMode::Always;
        });
        settings.profiles.push(mail);
        assert!(detector_needed(&settings, &here));
    }

    #[test]
    fn dictations_on_a_server_need_no_detector_here() {
        let mut settings = on_auto(CANARY);
        settings.language_detection = LanguageDetectionMode::Always;
        assert!(!detector_needed(&settings, &[model(CANARY, false)]));
        assert!(!detector_needed(&settings, &[]));
    }
}
