//! DanyWhere: the language models DanyWhere runs on this computer for
//! post-processing. Stage 1 offers one, chosen by measurement on
//! 2026-11-28: of Ministral 3 14B, Gemma 4 12B and Gemma 4 E4B as 4-bit
//! files in llama-server on an M1 Pro with 16 GB, Gemma 4 12B followed the
//! spoken instructions best (21 of 24) and cleaned up 14 of 16 dictations;
//! Ministral 3 14B ran away three times and made no list, E4B never
//! shortened.

/// One GiB.
const GIB: u64 = 1024 * 1024 * 1024;

/// A model file on Hugging Face, pinned to one revision and its checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalModel {
    /// What the settings store as the model of the local provider.
    pub id: &'static str,
    /// The model's own name, shown as it is in every language.
    pub name: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub file: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    /// The least memory a computer needs to run it next to other apps.
    pub min_memory_bytes: u64,
}

impl LocalModel {
    /// Where the file is downloaded from: the pinned revision, never `main`.
    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.file
        )
    }
}

/// Google's Gemma 4 12B, quantization-aware trained to 4 bits (Apache 2.0).
pub const GEMMA_4_12B: LocalModel = LocalModel {
    id: "gemma-4-12b",
    name: "Gemma 4 12B",
    repo: "google/gemma-4-12B-it-qat-q4_0-gguf",
    revision: "29d097773436b69ff9feafd636ab4cf873786537",
    file: "gemma-4-12b-it-qat-q4_0.gguf",
    size_bytes: 6_975_879_296,
    sha256: "93567e57a8fe10b23569b9d9ec38cd005deedf71e29477c421a4b83f418a538b",
    // Computers sold with 16 GB report a little less (`LOCAL_MODEL_MIN_BYTES`
    // in `src/lib/postProcessSetup/questions.ts`).
    min_memory_bytes: 15 * GIB,
};

/// Every model the setup can download, the one it suggests first.
pub const MODELS: &[LocalModel] = &[GEMMA_4_12B];

/// The model the setup suggests.
pub fn suggested() -> &'static LocalModel {
    &MODELS[0]
}

/// The model stored as `id`, if DanyWhere knows it.
pub fn by_id(id: &str) -> Option<&'static LocalModel> {
    let id = id.trim();
    MODELS.iter().find(|model| model.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_names_the_pinned_revision_not_main() {
        assert_eq!(
            GEMMA_4_12B.url(),
            "https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf/resolve/\
             29d097773436b69ff9feafd636ab4cf873786537/gemma-4-12b-it-qat-q4_0.gguf"
        );
    }

    #[test]
    fn a_model_is_found_by_its_stored_id() {
        assert_eq!(by_id("gemma-4-12b"), Some(&GEMMA_4_12B));
        assert_eq!(by_id(" gemma-4-12b "), Some(&GEMMA_4_12B));
        assert_eq!(by_id("gemma4-12b-qat"), None);
        assert_eq!(by_id(""), None);
    }

    #[test]
    fn every_model_is_pinned_and_checked() {
        let mut ids = std::collections::HashSet::new();
        for model in MODELS {
            assert!(ids.insert(model.id), "{} twice", model.id);
            assert_eq!(
                model.revision.len(),
                40,
                "{}: a commit, not a branch",
                model.id
            );
            assert!(model.revision.chars().all(|c| c.is_ascii_hexdigit()));
            assert_eq!(model.sha256.len(), 64, "{}", model.id);
            assert!(model.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(model.file.ends_with(".gguf"));
            assert!(model.size_bytes > GIB);
        }
        assert_eq!(suggested(), &GEMMA_4_12B);
    }
}
