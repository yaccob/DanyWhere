//! DanyWhere: the local models offered on this computer for this user (plan
//! "Modellangebot nach Rechner und Sprache", 2026-12-04, part D): the
//! catalog's models as candidates for the helper's `--recommend`
//! ([`super::recommend`]), its answer as the core's verdicts, the user's and
//! the prompts' languages from the settings, and the core's offer
//! (`danywhere_core::local_models::view`) built from them.
//!
//! Asked whenever the model menu or the setup needs it, never kept: free
//! memory and disk space change. The helper answers in well under a second
//! (0.06 s on an M1 Pro); without an answer the memory rule of before
//! decides.

use super::catalog::{self, LocalModel};
use super::recommend::{
    self, Candidate, CandidateFit, Misfit, Placement, ProcessRecommender, Recommendation,
};
use super::status::ModelFiles;
use super::{engine, is_downloaded, PATHS, PROVIDER_ID};
use danywhere_core::local_models::offer::{self, Fit};
use danywhere_core::local_models::view::{self, HelperVerdict, LocalModelOffer};
use danywhere_core::local_models::{self, languages, Catalog, ModelEntry};
use danywhere_core::settings::AppSettings;

/// Whether DanyWhere runs a model too large for the graphics memory partly
/// on the processor on `os` (as `std::env::consts::OS`): on Windows and
/// Linux the helper serves with `--cpu-offload on`; a Mac's graphics share
/// its memory.
pub fn offloads_to_processor_on(os: &str) -> bool {
    os != "macos"
}

/// The catalog's models as the helper's candidates: id, family and the
/// memory each needs (Sharplight's verified catalog, which holds the
/// context already), with `left_to_download` bytes still to download.
pub fn candidates(
    catalog: &Catalog,
    left_to_download: impl Fn(&ModelEntry) -> u64,
) -> Vec<Candidate> {
    catalog
        .models
        .iter()
        .map(|entry| Candidate {
            id: entry.id.clone(),
            family: entry.family.clone(),
            download_bytes: left_to_download(entry).max(1),
            memory_bytes: entry.memory_bytes,
            // Sharplight's verified numbers hold a 4096-token context;
            // counting it again would judge 15 to 21 % too strictly
            // (helper-recommend-bericht, point 1 for part D).
            memory_includes_context: true,
        })
        .collect()
}

/// What is left to download of `model` in `files`: none for a downloaded
/// one, the rest after an interrupted download; at least 1 byte, the least
/// the helper takes.
pub fn left_to_download(model: &LocalModel, files: &dyn ModelFiles) -> u64 {
    if is_downloaded(files.folder(), model) {
        return 1;
    }
    model
        .size_bytes
        .saturating_sub(files.partial_bytes(model))
        .max(1)
}

/// The core's verdict for what the helper said of one candidate.
pub fn verdict_of(fit: &CandidateFit) -> HelperVerdict {
    match (fit.fits, fit.device, fit.reason) {
        (true, Placement::Cpu, _) => HelperVerdict::Fits { on_gpu: false },
        (true, _, _) => HelperVerdict::Fits { on_gpu: true },
        (false, _, Some(Misfit::Disk)) => HelperVerdict::TooLittleDisk,
        (false, _, _) => HelperVerdict::TooLittleMemory,
    }
}

/// The offer of `catalog` for `settings` on a computer running `os` with
/// `memory_bytes` of memory, where the helper said `recommendation` (`None`:
/// nothing).
pub fn offer_for(
    catalog: &Catalog,
    recommendation: Option<&Recommendation>,
    settings: &AppSettings,
    os: &str,
    memory_bytes: u64,
) -> LocalModelOffer {
    view::offer_view(
        catalog,
        |entry| fit_in(entry, recommendation, os),
        &languages::offer_user_languages(settings),
        &languages::offer_prompt_languages(settings, PROVIDER_ID),
        memory_bytes,
    )
}

/// What Sharplight said of `entry` in `recommendation` (`None`: nothing), as
/// the core's [`Fit`] on a computer running `os`.
fn fit_in(entry: &ModelEntry, recommendation: Option<&Recommendation>, os: &str) -> Fit {
    view::fit_of(
        recommendation
            .and_then(|answer| answer.fit_of(&entry.id))
            .map(verdict_of),
        offloads_to_processor_on(os),
    )
}

/// Whether `entry` fits a computer running `os` with `memory_bytes` of
/// memory where the helper said `recommendation`: the core's one rule
/// (`local_models::offer::fits`), which the offer follows too.
pub fn fits_by(
    entry: &ModelEntry,
    recommendation: Option<&Recommendation>,
    os: &str,
    memory_bytes: u64,
) -> bool {
    offer::fits(entry, fit_in(entry, recommendation, os), memory_bytes)
}

/// Whether the local model `model_id` fits this computer now, before
/// anything is downloaded or loaded: for Gemma 4 26B-A4B
/// (`gemma-4-26b-a4b-local`, for the graphics only) whether Sharplight says
/// it runs on the graphics, for any other model as the offer says it; false
/// for an id the catalog doesn't know and, for a model for the graphics
/// only, where the helper doesn't answer or doesn't run here.
///
/// What it costs: one start of the helper `danywhere-llm-host --recommend`
/// for this one model, which lists the devices and their free memory and
/// loads nothing (0.06 s on an M1 Pro; on Windows and Linux listing the
/// devices may take a second), so never on the main thread. Without the
/// helper (no `PATHS`, or no local model on this platform) no process starts.
pub fn fits_now(model_id: &str, files: &dyn ModelFiles) -> bool {
    let catalog = local_models::bundled();
    let Some(entry) = catalog.model(model_id.trim()) else {
        return false;
    };
    let recommendation = match PATHS.get() {
        Some(paths) if engine::runs_here() => {
            let candidate = candidates(catalog, |entry| {
                catalog::by_id(&entry.id)
                    .map_or(entry.download_bytes, |model| left_to_download(model, files))
            })
            .into_iter()
            .filter(|candidate| candidate.id == entry.id)
            .collect::<Vec<_>>();
            recommend::recommend_here(&ProcessRecommender::for_paths(paths), paths, &candidate)
        }
        _ => None,
    };
    fits_by(
        entry,
        recommendation.as_ref(),
        std::env::consts::OS,
        danywhere_platform::system_memory::system_memory_bytes(),
    )
}

/// The offer on this computer now, for `settings`, with the downloads in
/// `files`: asks the helper when DanyWhere runs a local model here. Off the
/// main thread: on Windows and Linux listing the devices may take a second.
pub fn offer_now(files: &dyn ModelFiles, settings: &AppSettings) -> LocalModelOffer {
    let catalog = local_models::bundled();
    let recommendation = match PATHS.get() {
        Some(paths) if engine::runs_here() => {
            let candidates = candidates(catalog, |entry| {
                catalog::by_id(&entry.id)
                    .map_or(entry.download_bytes, |model| left_to_download(model, files))
            });
            recommend::recommend_here(&ProcessRecommender::for_paths(paths), paths, &candidates)
        }
        _ => None,
    };
    let offer = offer_for(
        catalog,
        recommendation.as_ref(),
        settings,
        std::env::consts::OS,
        danywhere_platform::system_memory::system_memory_bytes(),
    );
    log::info!(
        "Local model offer for {:?} with prompts in {:?}: suggested {:?}, judged by Sharplight: {}",
        offer.user_languages,
        offer.prompt_languages,
        offer.suggested,
        recommendation.is_some()
    );
    offer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_llm::catalog::testing::{file_of_its_size, MODEL_A};
    use crate::local_llm::model_path;
    use crate::local_llm::recommend::{Machine, Misfit, Placement};
    use danywhere_core::local_models::view::OfferFit;
    use std::path::Path;

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A models folder with one model's file or partial download.
    struct Files {
        folder: tempfile::TempDir,
        partial: u64,
    }

    impl Files {
        fn new(partial: u64) -> Self {
            Self {
                folder: tempfile::tempdir().unwrap(),
                partial,
            }
        }

        fn download(&self, model: &LocalModel) {
            file_of_its_size(&model_path(self.folder.path(), model), model);
        }
    }

    impl ModelFiles for Files {
        fn folder(&self) -> &Path {
            self.folder.path()
        }
        fn partial_bytes(&self, _model: &LocalModel) -> u64 {
            self.partial
        }
        fn downloading(&self, _model: &LocalModel) -> bool {
            false
        }
        fn download_id(&self, model: &LocalModel) -> String {
            format!("local-llm:{}", model.id)
        }
        fn free_disk_bytes(&self) -> Option<u64> {
            None
        }
    }

    fn judged(id: &str, fits: bool, device: Placement, reason: Option<Misfit>) -> CandidateFit {
        CandidateFit {
            id: id.to_string(),
            fits,
            device,
            reason,
            need_bytes: 9 * GIB,
            download_bytes: 7 * GIB,
            message: String::new(),
        }
    }

    /// The helper's answer on a 16 GB Mac, made up: Gemma 4 12B too large
    /// for the memory, Gemma 4 E4B on the graphics.
    fn twelve_b_too_large() -> Recommendation {
        Recommendation {
            sharplight: "test".to_string(),
            machine: Machine {
                gpu: None,
                gpu_count: 1,
                system_memory_bytes: 16 * GIB,
                system_free_bytes: None,
                disk_free_bytes: Some(30 * GIB),
                disk_reserve_bytes: 2 * GIB,
                memory_budget_bytes: 7 * GIB,
                cpu_only: false,
            },
            candidates: vec![
                judged("gemma-4-12b", false, Placement::None, Some(Misfit::Memory)),
                judged("gemma-4-e4b", true, Placement::Gpu, None),
            ],
        }
    }

    /// A German user with the factory prompt.
    fn german() -> AppSettings {
        AppSettings {
            spoken_languages: vec!["de".to_string()],
            app_language: "de".to_string(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn the_candidates_are_the_catalogs_models_with_the_context_counted() {
        let catalog = local_models::bundled();
        let list = candidates(catalog, |entry| entry.download_bytes / 2);
        assert_eq!(
            list.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["gemma-4-12b", "gemma-4-e4b", "gemma-4-26b-a4b-local"]
        );
        for (candidate, entry) in list.iter().zip(&catalog.models) {
            assert_eq!(candidate.family, "gemma");
            assert_eq!(candidate.memory_bytes, entry.memory_bytes);
            assert_eq!(candidate.download_bytes, entry.download_bytes / 2);
            assert!(
                candidate.memory_includes_context,
                "Sharplight's verified numbers hold the context (A4, point 1)"
            );
        }
    }

    /// A downloaded model needs no disk space; an interrupted one the rest.
    #[test]
    fn what_is_left_to_download() {
        let files = Files::new(0);
        assert_eq!(left_to_download(&MODEL_A, &files), MODEL_A.size_bytes);
        let partial = Files::new(3);
        assert_eq!(left_to_download(&MODEL_A, &partial), MODEL_A.size_bytes - 3);
        files.download(&MODEL_A);
        assert_eq!(left_to_download(&MODEL_A, &files), 1);
        let whole = Files::new(MODEL_A.size_bytes);
        assert_eq!(left_to_download(&MODEL_A, &whole), 1, "at least 1 byte");
    }

    #[test]
    fn the_helpers_answer_becomes_the_cores_verdict() {
        assert_eq!(
            verdict_of(&judged("a", true, Placement::Gpu, None)),
            HelperVerdict::Fits { on_gpu: true }
        );
        assert_eq!(
            verdict_of(&judged("a", true, Placement::Cpu, None)),
            HelperVerdict::Fits { on_gpu: false }
        );
        assert_eq!(
            verdict_of(&judged("a", false, Placement::None, Some(Misfit::Memory))),
            HelperVerdict::TooLittleMemory
        );
        assert_eq!(
            verdict_of(&judged("a", false, Placement::None, Some(Misfit::Disk))),
            HelperVerdict::TooLittleDisk
        );
    }

    #[test]
    fn windows_and_linux_put_part_of_a_model_on_the_processor() {
        assert!(!offloads_to_processor_on("macos"));
        assert!(offloads_to_processor_on("windows"));
        assert!(offloads_to_processor_on("linux"));
    }

    /// On a Mac Sharplight decides: 12B too large, so E4B is suggested. A
    /// blank stored id still stands for 12B, the catalog's first.
    #[test]
    fn on_a_mac_sharplight_decides_what_is_suggested() {
        let answer = twelve_b_too_large();
        let offer = offer_for(
            local_models::bundled(),
            Some(&answer),
            &german(),
            "macos",
            16 * GIB,
        );
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-e4b"));
        assert_eq!(offer.default_model, "gemma-4-12b");
        assert_eq!(catalog::stored(Some("")).id, "gemma-4-12b");
        let twelve_b = &offer.models[0];
        assert_eq!(twelve_b.model_id, "gemma-4-12b", "the rank stays");
        assert_eq!(
            (twelve_b.fit, twelve_b.fits),
            (OfferFit::TooLittleMemory, false)
        );
        assert_eq!(offer.models[1].fit, OfferFit::Gpu);
        assert_eq!(offer.user_languages, vec!["de".to_string()]);
        // The factory prompt the setup turns on: Gemma 4 12B gets it in
        // English for German (a tie), Gemma 4 E4B in German.
        assert_eq!(
            offer.prompt_languages,
            vec!["en".to_string(), "de".to_string()]
        );
    }

    /// On Linux "too little memory" leaves it to the memory rule (and after
    /// the download to `--plan-fit`): 12B stays suggested on 16 GB.
    #[test]
    fn on_linux_too_little_memory_leaves_it_to_the_rule() {
        let answer = twelve_b_too_large();
        let offer = offer_for(
            local_models::bundled(),
            Some(&answer),
            &german(),
            "linux",
            16 * GIB,
        );
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        assert_eq!(
            (offer.models[0].fit, offer.models[0].fits),
            (OfferFit::Unknown, true)
        );
    }

    /// Without the helper's answer the memory rule decides, as before.
    #[test]
    fn without_an_answer_the_memory_rule_decides() {
        let catalog = local_models::bundled();
        let offer = offer_for(catalog, None, &german(), "macos", 16 * GIB);
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        let offer = offer_for(catalog, None, &german(), "macos", 8 * GIB);
        assert_eq!(offer.suggested, None);
        assert!(offer
            .models
            .iter()
            .all(|model| model.fit == OfferFit::TooLittleMemory));
    }

    /// A Spanish user whose local model runs the factory prompt: each model
    /// is judged with the prompt it gets, Gemma 4 12B with the Spanish text
    /// (cleans up 16 of 16; with the English one 10 of 16), so it is
    /// suggested.
    #[test]
    fn the_factory_prompt_counts_in_the_language_it_goes_out_in() {
        let mut settings = AppSettings {
            spoken_languages: vec!["es".to_string()],
            app_language: "es".to_string(),
            post_process_provider_id: PROVIDER_ID.to_string(),
            ..AppSettings::default()
        };
        settings.post_process_prompt_order =
            vec![danywhere_core::prompt_library::PromptOrderEntry::new(
                "default_improve_transcriptions",
                true,
            )];
        let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
        assert_eq!(offer.prompt_languages, vec!["es".to_string()]);
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        let spanish = &offer.models[0].languages[0];
        assert_eq!((spanish.cleanup, spanish.measured), (Some(1.0), true));
    }

    /// A user who picked Portuguese in the setup (`pt`, as the setup stores
    /// it) is offered the models for Brazilian Portuguese (user, 2026-12-05
    /// 00:36): Gemma 4 12B, with the translation, is suggested; Gemma 4 E4B,
    /// with the English text, cleans up 11 of 16 and is not suitable.
    #[test]
    fn portuguese_counts_as_brazilian_portuguese() {
        let mut settings = AppSettings {
            spoken_languages: vec!["pt".to_string()],
            app_language: "pt".to_string(),
            post_process_provider_id: PROVIDER_ID.to_string(),
            ..AppSettings::default()
        };
        settings.post_process_prompt_order =
            vec![danywhere_core::prompt_library::PromptOrderEntry::new(
                "default_improve_transcriptions",
                true,
            )];
        let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
        assert_eq!(offer.user_languages, vec!["pt-BR".to_string()]);
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        let suitable: Vec<_> = offer
            .models
            .iter()
            .map(|model| (model.model_id.as_str(), model.suitable))
            .collect();
        assert_eq!(
            suitable,
            [
                ("gemma-4-12b", true),
                ("gemma-4-e4b", false),
                ("gemma-4-26b-a4b-local", false)
            ]
        );
        let portuguese = &offer.models[0].languages[0];
        assert_eq!(
            (portuguese.cleanup, portuguese.own_numbers),
            (Some(0.8125), true)
        );
    }

    /// A user in a fresh setup has no prompt active; finishing the setup
    /// turns the factory prompt on (`make_usable`), and the offer, asked
    /// before that, judges with it (user, 2026-12-04 23:14: Gemma 4 12B
    /// suitable in all 14 measured languages). With the English frame alone
    /// Gemma 4 12B cleans up 12 of 16 in these three and nothing would be
    /// suggested; with the translated factory prompt 13 of 16.
    #[test]
    fn a_fresh_setup_suggests_gemma_4_12b_in_japanese_slovenian_and_portuguese() {
        for (picked, judged) in [("ja", "ja"), ("sl", "sl"), ("pt", "pt-BR")] {
            let settings = AppSettings {
                spoken_languages: vec![picked.to_string()],
                app_language: picked.to_string(),
                ..AppSettings::default()
            };
            assert!(
                danywhere_core::prompt_library::requested(
                    &danywhere_core::post_process_setup::with_defaults(&settings)
                )
                .is_empty(),
                "{picked}: no prompt active"
            );
            let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
            assert_eq!(
                offer.suggested.as_deref(),
                Some("gemma-4-12b"),
                "{picked}: suggested"
            );
            let twelve_b = offer
                .models
                .iter()
                .find(|model| model.model_id == "gemma-4-12b")
                .unwrap();
            assert!(twelve_b.suitable, "{picked}: Gemma 4 12B suitable");
            let language = &twelve_b.languages[0];
            assert_eq!(
                (
                    language.language.as_str(),
                    language.cleanup,
                    language.own_numbers
                ),
                (judged, Some(0.8125), true),
                "{picked}: 13 of 16 with the translated factory prompt"
            );
            assert!(
                offer.prompt_languages.contains(&judged.to_string()),
                "{picked}: the factory prompt counts in {judged}, not only in English: {:?}",
                offer.prompt_languages
            );
        }
    }

    /// The user's decision covers every measured language (2026-12-04
    /// 23:14): with the factory prompt a fresh setup turns on, Gemma 4 12B
    /// is suggested in all 14. With the English frame alone it cleaned up
    /// 10 to 12 of 16 in eight of them (ar, es, hu, ja, pl, pt-BR, sl, zh).
    #[test]
    fn a_fresh_setup_suggests_gemma_4_12b_in_every_measured_language() {
        let mut not_suggested: Vec<(&str, Option<String>)> = Vec::new();
        for picked in [
            "en", "de", "es", "fr", "pl", "ru", "uk", "hu", "sl", "pt", "ar", "he", "ja", "zh",
        ] {
            let settings = AppSettings {
                spoken_languages: vec![picked.to_string()],
                app_language: picked.to_string(),
                ..AppSettings::default()
            };
            let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
            if offer.suggested.as_deref() != Some("gemma-4-12b") {
                not_suggested.push((picked, offer.suggested));
            }
        }
        assert!(
            not_suggested.is_empty(),
            "languages without Gemma 4 12B suggested, with what is suggested instead: \
             {not_suggested:?}"
        );
    }

    /// An active prompt of one's own stays as it is, written in the app's
    /// language: a Japanese user with an English one of their own is judged
    /// with English, Gemma 4 12B cleans up 12 of 16, and no model is
    /// suggested, as before.
    #[test]
    fn an_active_prompt_of_ones_own_is_judged_as_written() {
        let mut settings = AppSettings {
            spoken_languages: vec!["ja".to_string()],
            app_language: "en".to_string(),
            ..AppSettings::default()
        };
        settings
            .post_process_prompts
            .push(danywhere_core::settings::LLMPrompt {
                id: "prompt_1795300000002".to_string(),
                name: "Spelling".to_string(),
                prompt: "Fix the spelling only.".to_string(),
            });
        settings.post_process_prompt_order =
            vec![danywhere_core::prompt_library::PromptOrderEntry::new(
                "prompt_1795300000002",
                true,
            )];
        let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
        assert_eq!(offer.prompt_languages, vec!["en".to_string()]);
        assert_eq!(offer.suggested, None);
        let twelve_b = offer
            .models
            .iter()
            .find(|model| model.model_id == "gemma-4-12b")
            .unwrap();
        let japanese = &twelve_b.languages[0];
        assert_eq!(
            (japanese.language.as_str(), japanese.cleanup),
            ("ja", Some(0.75))
        );
        assert!(!twelve_b.suitable);
    }

    /// The user's languages and the prompts' come from the settings: a
    /// Japanese user with a prompt of their own in the app's language.
    #[test]
    fn the_languages_come_from_the_settings() {
        let mut settings = AppSettings {
            spoken_languages: vec!["ja".to_string()],
            app_language: "fr".to_string(),
            post_process_provider_id: PROVIDER_ID.to_string(),
            ..AppSettings::default()
        };
        settings.post_process_prompts[0].prompt = "Corrige l'orthographe.".to_string();
        // Active: a fresh library has no prompt that runs.
        settings.post_process_prompt_order =
            vec![danywhere_core::prompt_library::PromptOrderEntry::new(
                &settings.post_process_prompts[0].id.clone(),
                true,
            )];
        let offer = offer_for(local_models::bundled(), None, &settings, "macos", 16 * GIB);
        assert_eq!(offer.user_languages, vec!["ja".to_string()]);
        assert_eq!(offer.prompt_languages, vec!["fr".to_string()]);
        let japanese = &offer.models[0].languages[0];
        assert_eq!(japanese.language, "ja");
        assert!(!japanese.measured);
    }

    /// The one question the setup can ask before anything is loaded: does
    /// Gemma 4 26B-A4B fit on the graphics here? Only Sharplight's
    /// "graphics" says yes, on every system: its "processor", "too little
    /// memory" (which Windows and Linux leave to the memory rule for the
    /// other models), "too little disk" and no answer say no, whatever the
    /// memory. Gemma 4 12B keeps its rule.
    #[test]
    fn gemma_4_26b_fits_by_sharplight_s_graphics_alone() {
        let catalog = local_models::bundled();
        let large = catalog.model("gemma-4-26b-a4b-local").unwrap();
        let twelve = catalog.model("gemma-4-12b").unwrap();
        let said = |fits, device, reason| Recommendation {
            candidates: vec![
                judged(&large.id, fits, device, reason),
                judged(&twelve.id, fits, device, reason),
            ],
            ..twelve_b_too_large()
        };
        for os in ["macos", "windows", "linux"] {
            for (answer, large_fits, twelve_fits) in [
                (Some(said(true, Placement::Gpu, None)), true, true),
                (Some(said(true, Placement::Cpu, None)), false, true),
                (
                    Some(said(false, Placement::None, Some(Misfit::Memory))),
                    false,
                    os != "macos",
                ),
                (
                    Some(said(false, Placement::None, Some(Misfit::Disk))),
                    false,
                    false,
                ),
                (None, false, true),
            ] {
                assert_eq!(
                    fits_by(large, answer.as_ref(), os, 128 * GIB),
                    large_fits,
                    "{os} {answer:?}"
                );
                assert_eq!(
                    fits_by(twelve, answer.as_ref(), os, 128 * GIB),
                    twelve_fits,
                    "{os} {answer:?}"
                );
            }
        }
        assert!(!fits_now("no-such-model", &Files::new(0)));
    }
}
