//! DanyWhere: the speech model files DanyWhere found and doesn't run any
//! more (the user's 173 a; which ones: `danywhere_core::model_families`).
//! They are no models in the registry: the Models page names those in the
//! models folder and offers to delete them, and a choice in the settings
//! that named one is given up with a notice (`dropped_choices`).

use super::ModelManager;
use anyhow::Result;
use danywhere_core::model_families::DropReason;
use log::info;
use serde::Serialize;
use specta::Type;
use std::fs;

/// A speech model file DanyWhere doesn't run any more.
#[derive(Serialize, Clone, Debug, PartialEq, Eq, Type)]
pub struct DroppedModel {
    /// The id DanyWhere listed it under before: an old Whisper file's own
    /// (`small`), a file's name without its extension, or `repo/file` for a
    /// file in the Hugging Face cache.
    pub id: String,
    pub name: String,
    pub filename: String,
    pub size_mb: u64,
    /// In DanyWhere's models folder, where the Models page deletes it; a
    /// file in the shared Hugging Face cache is left to the tools that
    /// share it.
    pub in_models_folder: bool,
}

/// The Whisper files in GGML's old format DanyWhere once listed (`.bin`,
/// from before the catalog), by the ids and names they had: a choice saved
/// under one of these ids names its file.
pub(super) const OLD_WHISPER_FILES: &[(&str, &str, &str)] = &[
    ("small", "ggml-small.bin", "Whisper Small"),
    ("medium", "whisper-medium-q4_1.bin", "Whisper Medium"),
    ("turbo", "ggml-large-v3-turbo.bin", "Whisper Turbo"),
    ("large", "ggml-large-v3-q5_0.bin", "Whisper Large"),
    ("breeze-asr", "breeze-asr-q5_k.bin", "Breeze ASR"),
];

/// A file's name as a model's name: words split at `-` and `_`, each
/// capitalized (`whisper_medical_v2` → `Whisper Medical V2`).
pub(super) fn name_from_file(stem: &str) -> String {
    stem.replace(['-', '_'], " ")
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The entry for a file in the models folder that falls away for `reason`;
/// an old Whisper file keeps the id and the name it was listed by.
pub(super) fn in_models_folder(
    filename: &str,
    stem: &str,
    display_name: Option<String>,
    size_mb: u64,
    reason: &DropReason,
) -> DroppedModel {
    let old = OLD_WHISPER_FILES
        .iter()
        .find(|(_, file, _)| *file == filename);
    let (id, name) = match old {
        Some((id, _, name)) => (id.to_string(), name.to_string()),
        None => (
            stem.to_string(),
            display_name.unwrap_or_else(|| name_from_file(stem)),
        ),
    };
    info!(
        "Not listing '{filename}' in the models folder: {}, which DanyWhere doesn't run any more",
        reason.describe()
    );
    DroppedModel {
        id,
        name,
        filename: filename.to_string(),
        size_mb,
        in_models_folder: true,
    }
}

impl ModelManager {
    /// The files in the models folder DanyWhere doesn't run any more, for
    /// the Models page.
    pub fn get_dropped_models(&self) -> Vec<DroppedModel> {
        self.dropped
            .lock()
            .unwrap()
            .iter()
            .filter(|model| model.in_models_folder)
            .cloned()
            .collect()
    }

    /// Deletes the file in the models folder of the dropped model
    /// `model_id`, with what an interrupted download left of it.
    pub fn delete_dropped_model(&self, model_id: &str) -> Result<()> {
        let model = self
            .get_dropped_models()
            .into_iter()
            .find(|model| model.id == model_id)
            .ok_or_else(|| anyhow::anyhow!("Not a dropped model: {model_id}"))?;
        for suffix in ["", ".partial"] {
            let path = self.models_dir.join(format!("{}{suffix}", model.filename));
            if path.is_file() {
                fs::remove_file(&path)?;
                info!("Deleted the dropped model's file {path:?}");
            }
        }
        self.dropped
            .lock()
            .unwrap()
            .retain(|dropped| dropped.id != model_id);
        Ok(())
    }

    /// Notes the names of the dropped models the settings choose, in the
    /// values in use, the defaults or a profile; each once, in order. At the
    /// start, before a choice whose files are gone is given up.
    pub(super) fn note_dropped_choices(&self) {
        let settings = danywhere_core::settings::load(&*self.settings);
        let chosen = danywhere_core::selected_model::ids(&settings);
        let mut names: Vec<String> = self
            .dropped
            .lock()
            .unwrap()
            .iter()
            .filter(|model| chosen.contains(&model.id))
            .map(|model| model.name.clone())
            .collect();
        names.sort();
        names.dedup();
        for name in &names {
            info!("The chosen speech model '{name}' is one DanyWhere doesn't run any more");
        }
        *self.dropped_choices.lock().unwrap() = names;
    }

    /// The names of the dropped models the settings chose when the manager
    /// was built, once: the app tells the user
    /// (`danywhere_core::model_families::dropped_choice_notice`).
    pub fn take_dropped_choices(&self) -> Vec<String> {
        std::mem::take(&mut *self.dropped_choices.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::app_paths::{AppPaths, SystemDirs};
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::model_spec::ModelSource;
    use danywhere_core::settings::testing::MemoryFile;
    use danywhere_core::settings::AppSettings;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn push_str(out: &mut Vec<u8>, value: &str) {
        out.extend_from_slice(&(value.len() as u64).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }

    /// A GGUF header with string values only.
    fn write_gguf(path: &Path, values: &[(&str, &str)]) {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for (key, value) in values {
            push_str(&mut out, key);
            out.extend_from_slice(&8u32.to_le_bytes());
            push_str(&mut out, value);
        }
        fs::write(path, out).unwrap();
    }

    fn gguf_of(path: &Path, architecture: &str) {
        write_gguf(path, &[("general.architecture", architecture)]);
    }

    fn parakeet_with_head(path: &Path, head: &str) {
        write_gguf(
            path,
            &[
                ("general.architecture", "parakeet"),
                ("stt.parakeet.head_kind", head),
            ],
        );
    }

    /// A file in the Hugging Face cache `cache`, as hf-hub lays it out.
    fn cached(cache: &Path, repo_id: &str, filename: &str) -> std::path::PathBuf {
        let repo = cache.join(format!("models--{}", repo_id.replace('/', "--")));
        fs::create_dir_all(repo.join("snapshots").join("abc123")).unwrap();
        fs::create_dir_all(repo.join("refs")).unwrap();
        fs::write(repo.join("refs").join("main"), "abc123").unwrap();
        repo.join("snapshots").join("abc123").join(filename)
    }

    fn ids(dropped: &[DroppedModel]) -> Vec<&str> {
        let mut ids: Vec<&str> = dropped.iter().map(|model| model.id.as_str()).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn old_whisper_files_in_the_models_folder_are_no_models_any_more() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("ggml-small.bin"), b"ggml").unwrap();
        fs::write(dir.path().join("whisper_medical_v2.bin"), b"ggml").unwrap();

        let mut models = HashMap::new();
        let dropped =
            ModelManager::discover_custom_transcribe_models(dir.path(), &mut models).unwrap();

        assert!(models.is_empty(), "listed: {:?}", models.keys());
        assert_eq!(ids(&dropped), ["small", "whisper_medical_v2"]);
        let small = dropped.iter().find(|m| m.id == "small").unwrap();
        assert_eq!(small.name, "Whisper Small");
        assert_eq!(small.filename, "ggml-small.bin");
        assert!(small.in_models_folder);
        let medical = dropped.iter().find(|m| m.id != "small").unwrap();
        assert_eq!(medical.name, "Whisper Medical V2");
    }

    #[test]
    fn a_gguf_of_another_family_placed_by_hand_is_no_model() {
        let dir = TempDir::new().unwrap();
        gguf_of(&dir.path().join("moonshine-base.gguf"), "moonshine");
        parakeet_with_head(&dir.path().join("parakeet-ctc.gguf"), "ctc");
        write_gguf(&dir.path().join("nameless.gguf"), &[("general.name", "X")]);
        // These stay: families Sharplight loads.
        gguf_of(&dir.path().join("my-whisper.gguf"), "whisper");
        parakeet_with_head(&dir.path().join("my-parakeet.gguf"), "tdt");
        gguf_of(&dir.path().join("my-canary.gguf"), "canary");

        let mut models = HashMap::new();
        let dropped =
            ModelManager::discover_custom_transcribe_models(dir.path(), &mut models).unwrap();

        let mut listed: Vec<&str> = models.keys().map(String::as_str).collect();
        listed.sort_unstable();
        assert_eq!(listed, ["my-canary", "my-parakeet", "my-whisper"]);
        assert_eq!(
            ids(&dropped),
            ["moonshine-base", "nameless", "parakeet-ctc"]
        );
        let nameless = dropped.iter().find(|m| m.id == "nameless").unwrap();
        assert_eq!(nameless.name, "X", "the header's name where it has one");
    }

    #[test]
    fn a_cached_gguf_of_another_family_is_not_listed() {
        let cache = TempDir::new().unwrap();
        gguf_of(
            &cached(cache.path(), "someone/moonshine-x-gguf", "moonshine-x.gguf"),
            "moonshine",
        );
        gguf_of(
            &cached(cache.path(), "someone/whisper-x-gguf", "whisper-x.gguf"),
            "whisper",
        );

        let mut models = HashMap::new();
        let dropped = ModelManager::discover_hf_cache_models_in(cache.path(), &mut models);

        let listed: Vec<&str> = models.keys().map(String::as_str).collect();
        assert_eq!(listed, ["someone/whisper-x-gguf/whisper-x.gguf"]);
        assert_eq!(ids(&dropped), ["someone/moonshine-x-gguf/moonshine-x.gguf"]);
        assert!(
            !dropped[0].in_models_folder,
            "the shared cache is no models folder"
        );
    }

    fn paths_in(data: &TempDir) -> AppPaths {
        AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        )
    }

    fn settings_with(change: impl FnOnce(&mut AppSettings)) -> Arc<MemoryFile> {
        let mut stored = danywhere_core::settings::get_default_settings();
        change(&mut stored);
        Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()))
    }

    fn manager(data: &TempDir, file: Arc<MemoryFile>) -> ModelManager {
        ModelManager::new(&paths_in(data), Arc::new(RecordingSink::default()), file).unwrap()
    }

    fn models_dir(data: &TempDir) -> std::path::PathBuf {
        let dir = data.path().join("models");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_manager_lists_no_old_whisper_entry_and_names_the_dropped_files() {
        let data = TempDir::new().unwrap();
        let dir = models_dir(&data);
        fs::write(dir.join("ggml-small.bin"), vec![0u8; 2 * 1024 * 1024]).unwrap();
        gguf_of(&dir.join("moonshine-base.gguf"), "moonshine");

        let manager = manager(&data, settings_with(|_| {}));

        let models = manager.get_available_models();
        let listed: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        for gone in [
            "small",
            "medium",
            "turbo",
            "large",
            "breeze-asr",
            "moonshine-base",
        ] {
            assert!(!listed.contains(&gone), "{gone} is listed: {listed:?}");
        }
        assert!(
            models
                .iter()
                .all(|m| matches!(m.source, ModelSource::HuggingFace { .. })),
            "only the catalog's models: {listed:?}"
        );
        let dropped = manager.get_dropped_models();
        assert_eq!(ids(&dropped), ["moonshine-base", "small"]);
        assert_eq!(dropped.iter().find(|m| m.id == "small").unwrap().size_mb, 2);
    }

    #[test]
    fn a_chosen_model_that_fell_away_is_given_up_and_named_once() {
        let data = TempDir::new().unwrap();
        let dir = models_dir(&data);
        fs::write(dir.join("ggml-small.bin"), b"ggml").unwrap();
        fs::write(dir.join("my-old.bin"), b"ggml").unwrap();
        gguf_of(&dir.join("my-whisper.gguf"), "whisper");
        // The values in use and the defaults choose the old Whisper file,
        // the profile "work" a file of its own.
        let file = settings_with(|settings| {
            use danywhere_core::profiles::{Profile, ProfileValues};
            settings.onboarding_completed = true;
            settings.selected_model = "small".to_string();
            let defaults = ProfileValues::from_settings(settings);
            let mut values = defaults.clone();
            values.selected_model = "my-old".to_string();
            let mut work = Profile::new("work", "work", values);
            work.own.insert("selected_model".to_string());
            settings.profiles.push(work);
            settings.default_values = Some(defaults);
        });

        let manager = manager(&data, file.clone());

        let after = danywhere_core::settings::load(&*file);
        assert_eq!(
            after.selected_model, "my-whisper",
            "the choice goes to a model that runs"
        );
        assert_eq!(
            manager.take_dropped_choices(),
            ["My Old", "Whisper Small"],
            "each name once, in order"
        );
        assert!(manager.take_dropped_choices().is_empty(), "named once");
    }

    #[test]
    fn deleting_a_dropped_model_removes_its_file_and_nothing_else() {
        let data = TempDir::new().unwrap();
        let dir = models_dir(&data);
        fs::write(dir.join("ggml-small.bin"), b"ggml").unwrap();
        fs::write(dir.join("ggml-small.bin.partial"), b"gg").unwrap();
        gguf_of(&dir.join("my-whisper.gguf"), "whisper");
        let manager = manager(&data, settings_with(|_| {}));

        manager.delete_dropped_model("small").unwrap();

        assert!(!dir.join("ggml-small.bin").exists());
        assert!(!dir.join("ggml-small.bin.partial").exists());
        assert!(manager.get_dropped_models().is_empty());
        assert!(manager.delete_dropped_model("my-whisper").is_err());
        assert!(dir.join("my-whisper.gguf").exists());
    }

    /// Stage A1 keeps the new language detector in a folder of its own in
    /// the models folder (`.ckpt`, `.yaml`, `.txt`), and the local
    /// post-processing models sit in one too: what lies in a subfolder is
    /// never listed as fallen away and never deleted.
    #[test]
    fn files_in_a_subfolder_of_the_models_folder_are_neither_listed_nor_deleted() {
        let data = TempDir::new().unwrap();
        let dir = models_dir(&data);
        let sub = dir.join("voxlingua107-ecapa-0253049ae131");
        fs::create_dir_all(&sub).unwrap();
        gguf_of(&sub.join("inside.gguf"), "moonshine");
        fs::write(sub.join("inside.bin"), b"ggml").unwrap();
        fs::write(sub.join("classifier.ckpt"), b"ckpt").unwrap();
        fs::write(dir.join("ggml-small.bin"), b"ggml").unwrap();
        let manager = manager(&data, settings_with(|_| {}));

        assert_eq!(ids(&manager.get_dropped_models()), ["small"]);
        assert!(manager.delete_dropped_model("inside").is_err());
        manager.delete_dropped_model("small").unwrap();

        for file in ["inside.gguf", "inside.bin", "classifier.ckpt"] {
            assert!(sub.join(file).exists(), "{file} was deleted");
        }
        assert!(!dir.join("ggml-small.bin").exists());
        assert!(manager
            .get_available_models()
            .iter()
            .all(|m| m.id != "inside"));
    }

    /// The old language detector's GGUF file lies in the models folder
    /// itself (a mirror download), and stays until transcribe.cpp leaves
    /// the build (stage D): it is no model, and nothing that fell away.
    #[test]
    fn the_old_language_detector_is_not_in_the_list_of_dropped_files() {
        let detector = danywhere_core::catalog::LANGUAGE_DETECTOR.as_ref().unwrap();
        let data = TempDir::new().unwrap();
        let dir = models_dir(&data);
        fs::write(dir.join(&detector.filename), b"gguf").unwrap();

        let mut models = HashMap::new();
        let dropped = ModelManager::discover_custom_transcribe_models(&dir, &mut models).unwrap();
        assert!(models.is_empty(), "listed: {:?}", models.keys());
        assert!(dropped.is_empty(), "fallen away: {dropped:?}");

        let manager = manager(&data, settings_with(|_| {}));
        assert!(manager.get_dropped_models().is_empty());
        assert!(dir.join(&detector.filename).exists());
    }
}
