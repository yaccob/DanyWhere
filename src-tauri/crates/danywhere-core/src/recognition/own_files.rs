//! Model files the tables of [`super`] don't name: one the person put into
//! the models folder, another quantization of a model, and a model of the
//! catalog's DanyWhere doesn't offer. The table can't say anything of them,
//! their family does: Sharplight's importer reads a file by the
//! architecture its header names, whatever the file is called and however
//! its tensors are quantized.
//!
//! A file of a family that stays ([`crate::model_families`]) goes to
//! Sharplight wherever the table's models do: Whisper's behind Whisper's
//! switch, every other behind the table's, but for a family the worker runs
//! better ([`WORKERS_FAMILIES`]). What the helper says of such a
//! file when it is prepared for it decides the rest: a file it refuses
//! stays with the transcription worker ([`super::Unavailable::FileRefused`]),
//! and the app remembers that until the file, the helper or the system is
//! another one.

use super::{tried_on, Computer, Switch, SHARPLIGHT_RECOGNIZES, WHISPER_MODELS, WHISPER_ONLY_ON};
use crate::model_families;
use crate::model_spec::KNOWN_ARCHES;
use crate::profiles::{default_values, ProfileValues};
use crate::settings::AppSettings;

/// The families Sharplight runs worse than the transcription worker: their
/// files stay there for as long as there is a worker, whatever else holds.
///
/// Qwen3-ASR (sidecar note
/// `qa/2026-12-15_0438_auftrag-eigene-modelldateien-ueber-sharplight.md`,
/// helper at Sharplight 0.6.0-alpha.1721): the same texts, but on the CPU of
/// GitHub's Windows machine on x64 an English recording of 11 s took 7.8 s
/// instead of 1.4 s, and two minutes 82 s instead of 14 s (0.6B, Q4_K_M);
/// on Windows on ARM64 half as long again, on the GPU of an Apple M6 10 to
/// 45 % longer for two minutes (0.6B and 1.7B, three quantizations).
/// Measured there with the same recordings: Parakeet with both heads and
/// Canary in other quantizations lose nothing against the worker.
pub const WORKERS_FAMILIES: &[&str] = &["qwen3_asr"];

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

    /// Whether the transcription worker runs files of this family too
    /// (transcribe.cpp, [`KNOWN_ARCHES`]). NVIDIA's own files (`asr`) only
    /// Sharplight reads.
    pub fn worker_runs(&self) -> bool {
        self.architecture
            .as_deref()
            .is_some_and(|architecture| KNOWN_ARCHES.contains(&architecture))
    }

    /// Whether it is Whisper's.
    pub fn is_whisper(&self) -> bool {
        self.architecture.as_deref() == Some("whisper")
    }
}

/// Whether the table or Whisper's list names the catalog's model
/// `catalog_id`, on any computer. Which computers it goes to Sharplight on is
/// theirs to say then: a model without a row for a computer stays with the
/// worker there, whatever its family.
fn named(catalog_id: &str) -> bool {
    SHARPLIGHT_RECOGNIZES
        .iter()
        .any(|row| row.model == catalog_id)
        || WHISPER_MODELS.contains(&catalog_id)
}

/// The switch that hands a model file to Sharplight on `computer` by its
/// family, for a file no table names: `catalog_id` is the catalog's model
/// whose default file it is, if it is one. `None`: no switch does, for a
/// model a table names, a family DanyWhere doesn't run or the worker runs
/// better ([`WORKERS_FAMILIES`]), and a computer Sharplight's recognition
/// hasn't run on.
pub fn switch_of_file(
    catalog_id: Option<&str>,
    family: &FileFamily,
    computer: Computer,
) -> Option<Switch> {
    if catalog_id.is_some_and(named) || !family.stays() {
        return None;
    }
    let better_there = |architecture: &str| WORKERS_FAMILIES.contains(&architecture);
    if family.architecture.as_deref().is_some_and(better_there) {
        return None;
    }
    if family.is_whisper() {
        return WHISPER_ONLY_ON
            .is_none_or(|only| only == computer)
            .then_some(Switch::Whisper);
    }
    tried_on(computer).then_some(Switch::Measured)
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
        let model = &values.selected_model;
        if !model.is_empty() && !chosen.contains(model) {
            chosen.push(model.clone());
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::super::testing::{FakeHost, RecordingRuns};
    use super::super::{Engine, SharplightRecognition, Switches, Unavailable, Wish};
    use super::*;
    use std::path::Path;
    use std::sync::Arc;

    const APPLE: Computer = Computer {
        os: "macos",
        arch: "aarch64",
    };
    const INTEL_MAC: Computer = Computer {
        os: "macos",
        arch: "x86_64",
    };
    const OWN: &str = "/models/my-own-file.gguf";

    /// The families of the files that go to Sharplight with the tables'
    /// setting.
    const KEPT: [(&str, Option<&str>); 4] = [
        ("parakeet", Some("tdt")),
        ("parakeet", Some("rnnt")),
        ("canary", None),
        ("asr", Some("rnnt")),
    ];

    fn family(architecture: &str, head: Option<&str>) -> FileFamily {
        FileFamily {
            architecture: Some(architecture.to_string()),
            head: head.map(str::to_string),
        }
    }

    fn recognition() -> (SharplightRecognition, RecordingRuns, FakeHost) {
        let engine = RecordingRuns::default();
        let host = FakeHost::default();
        let recognition =
            SharplightRecognition::new(Arc::new(engine.clone()), Arc::new(host.clone()));
        (recognition, engine, host)
    }

    fn on(measured: bool, whisper: bool) -> Wish {
        Wish::Settings(Switches { measured, whisper })
    }

    fn engine_for(recognition: &SharplightRecognition, wish: Wish) -> Engine {
        recognition.engine_for(wish, None, Path::new(OWN), false)
    }

    #[test]
    fn a_file_of_a_family_that_stays_goes_to_sharplight_with_the_tables_setting() {
        for (architecture, head) in KEPT {
            let (recognition, engine, host) = recognition();
            host.of_family(family(architecture, head));
            assert_eq!(
                engine_for(&recognition, on(true, false)),
                Engine::Sharplight,
                "{architecture} {head:?}"
            );
            assert_eq!(
                recognition.ready(None, Path::new(OWN), false),
                Ok(()),
                "{architecture} {head:?}"
            );
            // Without the setting, or with Whisper's alone, it stays where
            // it was.
            for wish in [on(false, false), on(false, true)] {
                assert_eq!(
                    engine_for(&recognition, wish),
                    Engine::Worker,
                    "{architecture} {head:?}"
                );
            }
            assert!(engine.loads().is_empty(), "asking starts nothing");
        }
    }

    #[test]
    fn qwen3_asr_stays_with_the_worker_which_is_faster() {
        // A measurement that says otherwise takes it off the list: this test
        // is the place that asks for it.
        assert_eq!(WORKERS_FAMILIES, ["qwen3_asr"]);
        let (recognition, _engine, host) = recognition();
        host.of_family(family("qwen3_asr", None));
        for wish in [on(true, false), on(true, true)] {
            assert_eq!(engine_for(&recognition, wish), Engine::Worker);
        }
        assert_eq!(
            recognition.ready(None, Path::new(OWN), false),
            Err(Unavailable::OtherModel)
        );
        // A run that names its engine measures it there all the same.
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight)),
            Engine::Sharplight
        );
        assert!(family("qwen3_asr", None).worker_runs());
    }

    #[test]
    fn a_whisper_file_of_the_persons_own_waits_for_whispers_setting() {
        let (recognition, _engine, host) = recognition();
        host.of_family(family("whisper", None));
        assert_eq!(
            engine_for(&recognition, on(true, false)),
            Engine::Worker,
            "off as it comes, whatever the other setting says"
        );
        assert_eq!(
            recognition.ready(None, Path::new(OWN), false),
            Err(Unavailable::OtherModel)
        );
        assert_eq!(
            engine_for(&recognition, on(false, true)),
            Engine::Sharplight
        );
        assert_eq!(
            recognition.ready_on(Switch::Whisper, None, Path::new(OWN)),
            Ok(())
        );
    }

    #[test]
    fn a_catalogs_model_without_a_row_goes_by_its_files_family() {
        // One DanyWhere doesn't offer, found in Hugging Face's cache.
        const OTHER: &str = "parakeet-tdt-0.6b-v3";
        assert!(crate::catalog::app_model_id(OTHER).is_some());
        let (recognition, _engine, host) = recognition();
        host.of_family(family("parakeet", Some("tdt")));
        assert_eq!(
            recognition.engine_for(on(true, false), Some(OTHER), Path::new(OWN), false),
            Engine::Sharplight
        );
    }

    #[test]
    fn a_model_a_table_names_goes_by_the_table_alone() {
        // Were a row taken away because Sharplight is worse there, its
        // family must not bring the model back.
        for model in ["parakeet-ultra", "nemotron-3.5-asr-streaming-0.6b"] {
            assert_eq!(
                switch_of_file(Some(model), &family("parakeet", Some("tdt")), APPLE),
                None,
                "{model}"
            );
        }
        assert_eq!(
            switch_of_file(Some("whisper-small"), &family("whisper", None), APPLE),
            None
        );
    }

    #[test]
    fn a_family_danywhere_doesnt_run_stays_out() {
        for unknown in [
            family("moonshine", None),
            family("parakeet", Some("ctc")),
            family("parakeet", None),
            family("asr", Some("tdt")),
            FileFamily::default(),
        ] {
            assert_eq!(switch_of_file(None, &unknown, APPLE), None, "{unknown:?}");
            let (recognition, _engine, host) = recognition();
            host.of_family(unknown.clone());
            assert_eq!(
                engine_for(&recognition, on(true, true)),
                Engine::Worker,
                "{unknown:?}"
            );
        }
        // A file whose header can't be read.
        let (recognition, _engine, _host) = recognition();
        assert_eq!(engine_for(&recognition, on(true, true)), Engine::Worker);
    }

    #[test]
    fn where_sharplight_hasnt_run_an_own_file_stays_with_the_worker() {
        assert_eq!(
            switch_of_file(None, &family("canary", None), INTEL_MAC),
            None
        );
        for (os, arch) in [
            ("windows", "x86_64"),
            ("windows", "aarch64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
        ] {
            assert_eq!(
                switch_of_file(None, &family("canary", None), Computer { os, arch }),
                Some(Switch::Measured),
                "{os} {arch}"
            );
        }
    }

    #[test]
    fn an_own_file_waits_for_its_preparation() {
        let (recognition, _engine, host) = recognition();
        host.of_family(family("canary", None));
        host.not_prepared();
        assert_eq!(engine_for(&recognition, on(true, false)), Engine::Worker);
        assert_eq!(
            recognition.ready(None, Path::new(OWN), false),
            Err(Unavailable::NotPrepared)
        );
        host.prepared_now();
        assert_eq!(
            engine_for(&recognition, on(true, false)),
            Engine::Sharplight
        );
    }

    #[test]
    fn a_file_only_sharplight_reads_doesnt_wait_for_its_preparation() {
        // The worker would fail it: a first load that takes its time is
        // better than a dictation without a text.
        let (recognition, _engine, host) = recognition();
        host.of_family(family("asr", Some("rnnt")));
        host.not_prepared();
        assert!(!recognition.prepared(Path::new(OWN)));
        assert_eq!(
            engine_for(&recognition, on(true, false)),
            Engine::Sharplight
        );
        assert_eq!(recognition.ready(None, Path::new(OWN), false), Ok(()));
        // Every other condition holds for it as for the others.
        assert_eq!(engine_for(&recognition, on(false, true)), Engine::Worker);
        recognition.file_refused(Path::new(OWN), "no such tensor");
        assert_eq!(engine_for(&recognition, on(true, false)), Engine::Worker);
    }

    #[test]
    fn the_worker_runs_every_family_that_stays_but_nvidias_own() {
        let workers = [("whisper", None), ("qwen3_asr", None)];
        for (architecture, head) in KEPT.into_iter().chain(workers) {
            assert_eq!(
                family(architecture, head).worker_runs(),
                architecture != "asr",
                "{architecture}"
            );
        }
        assert!(!FileFamily::default().worker_runs());
    }

    #[test]
    fn a_file_the_helper_refused_stays_with_the_worker_and_says_so() {
        let (recognition, _engine, host) = recognition();
        host.of_family(family("canary", None));
        assert_eq!(
            engine_for(&recognition, on(true, false)),
            Engine::Sharplight
        );

        recognition.file_refused(Path::new(OWN), "no such tensor");
        assert_eq!(
            host.refusals(),
            [(Path::new(OWN).to_path_buf(), "no such tensor".to_string())]
        );
        assert_eq!(engine_for(&recognition, on(true, false)), Engine::Worker);
        assert_eq!(
            recognition.ready(None, Path::new(OWN), false),
            Err(Unavailable::FileRefused)
        );
        // It is no preparation that is still to come.
        host.not_prepared();
        assert_eq!(
            recognition.ready(None, Path::new(OWN), false),
            Err(Unavailable::FileRefused)
        );
        // Another file isn't concerned, and neither is a run that names its
        // engine: it measures.
        host.prepared_now();
        assert_eq!(
            recognition.ready(None, Path::new("/models/another.gguf"), false),
            Ok(())
        );
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight)),
            Engine::Sharplight
        );
    }

    #[test]
    fn a_file_of_the_tables_that_the_helper_refused_stays_with_the_worker_too() {
        let (recognition, _engine, _host) = recognition();
        let model = Path::new("/models/parakeet-ultra-Q8_0.gguf");
        let engine =
            || recognition.engine_for(on(true, false), Some("parakeet-ultra"), model, false);
        assert_eq!(engine(), Engine::Sharplight);
        recognition.file_refused(model, "the file ends too early");
        assert_eq!(engine(), Engine::Worker);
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

    #[test]
    fn the_refusal_goes_to_the_frontend_in_snake_case() {
        assert_eq!(
            serde_json::to_value(Unavailable::FileRefused).unwrap(),
            "file_refused"
        );
    }
}
