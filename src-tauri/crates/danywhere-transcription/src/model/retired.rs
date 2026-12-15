//! The retired ONNX models: nothing loads them any more, but they may
//! still be on disk, where the update screen offers their replacement.

use super::ModelManager;
use anyhow::Result;
use log::info;
use serde::Serialize;
use specta::Type;
use std::fs;

/// A retired ONNX model: nothing can load it anymore, but it may still be on
/// disk. The update screen offers its GGUF replacement and then deletes it.
/// This table is the single source of truth for retired models; the frontend
/// only renders what `get_retired_models` reports.
pub(super) struct RetiredOnnxModel {
    pub(super) id: &'static str,
    name: &'static str,
    /// Every name the model was stored under in the models dir: a directory,
    /// or for GigaAM before #1088, a single `.onnx` file.
    disk_names: &'static [&'static str],
    size_mb: u64,
    /// Hugging Face repo of the catalog model that replaces it.
    replacement_repo: &'static str,
}

pub(super) const RETIRED_ONNX_MODELS: &[RetiredOnnxModel] = &[
    RetiredOnnxModel {
        id: "parakeet-tdt-0.6b-v2",
        name: "Parakeet V2",
        disk_names: &["parakeet-tdt-0.6b-v2-int8"],
        size_mb: 451,
        replacement_repo: "handy-computer/parakeet-tdt-0.6b-v2-gguf",
    },
    RetiredOnnxModel {
        id: "parakeet-tdt-0.6b-v3",
        name: "Parakeet V3",
        disk_names: &["parakeet-tdt-0.6b-v3-int8"],
        size_mb: 456,
        replacement_repo: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-base",
        name: "Moonshine Base",
        disk_names: &["moonshine-base"],
        size_mb: 55,
        replacement_repo: "handy-computer/moonshine-base-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-tiny-streaming-en",
        name: "Moonshine V2 Tiny",
        disk_names: &["moonshine-tiny-streaming-en"],
        size_mb: 31,
        replacement_repo: "handy-computer/moonshine-streaming-tiny-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-small-streaming-en",
        name: "Moonshine V2 Small",
        disk_names: &["moonshine-small-streaming-en"],
        size_mb: 99,
        replacement_repo: "handy-computer/moonshine-streaming-small-gguf",
    },
    RetiredOnnxModel {
        id: "moonshine-medium-streaming-en",
        name: "Moonshine V2 Medium",
        disk_names: &["moonshine-medium-streaming-en"],
        size_mb: 192,
        replacement_repo: "handy-computer/moonshine-streaming-medium-gguf",
    },
    RetiredOnnxModel {
        id: "sense-voice-int8",
        name: "SenseVoice",
        disk_names: &["sense-voice-int8"],
        size_mb: 152,
        replacement_repo: "handy-computer/SenseVoiceSmall-gguf",
    },
    RetiredOnnxModel {
        id: "gigaam-v3-e2e-ctc",
        name: "GigaAM v3",
        disk_names: &["giga-am-v3-int8", "giga-am-v3.int8.onnx"],
        size_mb: 151,
        replacement_repo: "handy-computer/gigaam-v3-e2e-ctc-gguf",
    },
    RetiredOnnxModel {
        id: "canary-180m-flash",
        name: "Canary 180M Flash",
        disk_names: &["canary-180m-flash"],
        size_mb: 146,
        replacement_repo: "handy-computer/canary-180m-flash-gguf",
    },
    RetiredOnnxModel {
        id: "canary-1b-v2",
        name: "Canary 1B v2",
        disk_names: &["canary-1b-v2"],
        size_mb: 691,
        replacement_repo: "handy-computer/canary-1b-v2-gguf",
    },
    RetiredOnnxModel {
        id: "cohere-int8",
        name: "Cohere",
        disk_names: &["cohere-int8"],
        size_mb: 1708,
        replacement_repo: "handy-computer/cohere-transcribe-03-2026-gguf",
    },
];

/// A retired ONNX model found on disk.
#[derive(Serialize, Clone, Debug, Type)]
pub struct RetiredModel {
    pub id: String,
    pub name: String,
    pub size_mb: u64,
    pub replacement_repo: String,
}

impl ModelManager {
    pub(super) fn is_retired_on_disk(&self, model: &RetiredOnnxModel) -> bool {
        model
            .disk_names
            .iter()
            .any(|name| self.models_dir.join(name).exists())
    }

    /// Retired ONNX models still on disk, in any layout they were stored in.
    pub fn get_retired_models(&self) -> Vec<RetiredModel> {
        RETIRED_ONNX_MODELS
            .iter()
            .filter(|model| self.is_retired_on_disk(model))
            .map(|model| RetiredModel {
                id: model.id.to_string(),
                name: model.name.to_string(),
                size_mb: model.size_mb,
                replacement_repo: model.replacement_repo.to_string(),
            })
            .collect()
    }

    /// Delete everything a retired ONNX model left on disk, in any layout,
    /// including interrupted downloads (`.partial`) and extractions
    /// (`.extracting`).
    pub fn delete_retired_model(&self, model_id: &str) -> Result<()> {
        let model = RETIRED_ONNX_MODELS
            .iter()
            .find(|model| model.id == model_id)
            .ok_or_else(|| anyhow::anyhow!("Not a retired model: {}", model_id))?;
        for name in model.disk_names {
            for suffix in ["", ".partial", ".extracting"] {
                let path = self.models_dir.join(format!("{name}{suffix}"));
                if path.is_dir() {
                    fs::remove_dir_all(&path)?;
                } else if path.exists() {
                    fs::remove_file(&path)?;
                } else {
                    continue;
                }
                info!("Deleted retired model files at {:?}", path);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::model_spec::ModelSource;
    use std::collections::HashMap;

    #[test]
    fn test_every_retired_model_has_a_downloadable_replacement() {
        // A missing replacement would silently hide a row in the migration UI.
        // DanyWhere offers a smaller selection and keeps its data in its own
        // directory, where Handy's ONNX models never were; only retired models
        // whose replacement it offers need a migration row.
        let mut registry = HashMap::new();
        ModelManager::seed_catalog_models(&mut registry);
        let offered_repo = |repo: &str| {
            danywhere_core::catalog::CATALOG.iter().any(|d| {
                matches!(&d.source, ModelSource::HuggingFace { repo_id, .. } if repo_id == repo)
            })
        };
        for retired in RETIRED_ONNX_MODELS
            .iter()
            .filter(|r| offered_repo(r.replacement_repo))
        {
            let replacement = registry
                .values()
                .find(|info| {
                    matches!(&info.source, ModelSource::HuggingFace { repo_id, .. }
                        if repo_id == retired.replacement_repo)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{}: replacement {} is not offered",
                        retired.id, retired.replacement_repo
                    )
                });
            assert!(
                !danywhere_core::catalog::mirror_fallbacks(&replacement.id).is_empty(),
                "{}: replacement {} has no mirror fallback",
                retired.id,
                replacement.id
            );
        }
    }
}
