//! Model files of the person's own, other quantizations and the catalog's
//! models DanyWhere doesn't offer: what a file's header says of its family,
//! which decides whether the helper runs it ([`crate::model_families`]):
//! Sharplight's importer reads a file by the architecture its header names,
//! whatever the file is called and however its tensors are quantized.
//!
//! Measured per family (sidecar note
//! `qa/2026-12-15_0438_auftrag-eigene-modelldateien-ueber-sharplight.md`,
//! helper at Sharplight 0.6.0-alpha.1721): the texts are as good as
//! transcribe.cpp's were. Qwen3-ASR takes its time without a GPU
//! ([`FileFamily::slow_without_gpu`]).

use crate::model_families;
use crate::profiles::{default_values, ProfileValues};
use crate::settings::AppSettings;

/// What a model file's header says of its family.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFamily {
    /// `general.architecture`.
    pub architecture: Option<String>,
    /// The model's head: `stt.parakeet.head_kind` for Parakeet,
    /// `asr.head_type` in NVIDIA's own files.
    pub head: Option<String>,
}

impl FileFamily {
    /// Whether DanyWhere still runs files of this family
    /// ([`model_families::drop_reason`]).
    pub fn stays(&self) -> bool {
        model_families::drop_reason(
            "model.gguf",
            self.architecture.as_deref(),
            self.head.as_deref(),
        )
        .is_none()
    }

    /// Whether a dictation with this family takes most of its own length to
    /// become text on the processor of `arch` (as `std::env::consts` names
    /// it): Qwen3-ASR on x64. The 0.6B model took 7.8 s there for an English
    /// recording of 11 s and 82 s for two minutes (GitHub's Windows
    /// machine), Parakeet Ultra a few seconds; on ARM64 about a fourth of
    /// that, on a GPU less than a second for a short dictation.
    pub fn slow_without_gpu(&self, arch: &str) -> bool {
        arch == "x86_64" && self.architecture.as_deref() == Some("qwen3_asr")
    }
}

/// The models the settings have a dictation run with: the one in use, the
/// defaults' and every profile's, each once. What the helper is prepared for
/// at the app's start, so that the first dictation after an update finds it
/// prepared.
pub fn chosen_models(settings: &AppSettings) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    let values = [
        ProfileValues::from_settings(settings),
        default_values(settings),
    ];
    let profiles = settings.profiles.iter().map(|profile| &profile.values);
    for values in values.iter().chain(profiles) {
        let model = crate::model_choice::model_of(&values.selected_model).to_string();
        if !model.is_empty() && !chosen.contains(&model) {
            chosen.push(model);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(architecture: &str, head: Option<&str>) -> FileFamily {
        FileFamily {
            architecture: Some(architecture.to_string()),
            head: head.map(str::to_string),
        }
    }

    #[test]
    fn a_family_stays_by_what_its_header_says() {
        for (architecture, head) in [
            ("whisper", None),
            ("canary", None),
            ("qwen3_asr", None),
            ("parakeet", Some("tdt")),
            ("asr", Some("rnnt")),
        ] {
            assert!(family(architecture, head).stays(), "{architecture}");
        }
        for gone in [
            family("moonshine", None),
            family("parakeet", Some("ctc")),
            family("parakeet", None),
            family("asr", Some("tdt")),
            FileFamily::default(),
        ] {
            assert!(!gone.stays(), "{gone:?}");
        }
    }

    #[test]
    fn only_qwen3_asr_is_slow_and_only_on_an_x64_processor() {
        assert!(family("qwen3_asr", None).slow_without_gpu("x86_64"));
        assert!(!family("qwen3_asr", None).slow_without_gpu("aarch64"));
        for architecture in ["whisper", "canary", "parakeet", "asr"] {
            assert!(
                !family(architecture, None).slow_without_gpu("x86_64"),
                "{architecture}"
            );
        }
    }

    #[test]
    fn the_chosen_models_are_the_defaults_and_every_profiles_each_once() {
        let mut settings = crate::settings::get_default_settings();
        settings.selected_model = String::new();
        assert_eq!(chosen_models(&settings), Vec::<String>::new());

        settings.selected_model = "my-canary".to_string();
        for (id, model) in [("mail", "my-qwen"), ("chat", "my-canary"), ("code", "")] {
            let profile = crate::profiles::profile_for_test(&settings, id, id, |values| {
                values.selected_model = model.to_string();
            });
            settings.profiles.push(profile);
        }
        assert_eq!(chosen_models(&settings), ["my-canary", "my-qwen"]);
    }
}
