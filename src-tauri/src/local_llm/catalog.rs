//! DanyWhere: the language models DanyWhere runs on this computer for
//! post-processing. Stage 1 offered one, chosen by measurement on
//! 2026-11-28: of Ministral 3 14B, Gemma 4 12B and Gemma 4 E4B as 4-bit
//! files in llama-server on an M1 Pro with 16 GB, Gemma 4 12B followed the
//! spoken instructions best (21 of 24) and cleaned up 14 of 16 dictations;
//! Ministral 3 14B ran away three times and made no list, E4B never
//! shortened.
//!
//! Since 2026-12-04 (user: more models to choose from, for the same
//! computers) the catalog offers alternatives, measured through the helper
//! on the same M1 Pro with DanyWhere's own request: Gemma 4 12B 17 of 24
//! instructions, 16 of 16 clean-ups, 1.9 s per request; Gemma 4 E4B 6 of 24,
//! 16 of 16, 0.9 s. Ministral 3 8B (11 of 24, 12 of 16, 3.1 s) and Nemotron
//! 3.5 Bolt E4B (8 of 24, 12 of 16) were weaker in both.
//!
//! Since 2026-12-04 (plan "Modellangebot nach Rechner und Sprache") the
//! models, their pins and what was measured of them are data:
//! `danywhere-core/data/local-models.toml`, read and checked by the core's
//! `local_models`; this module turns its entries into [`LocalModel`]s.

use danywhere_core::local_models::{self, ModelEntry};
use once_cell::sync::Lazy;

/// One GiB.
#[cfg(test)]
const GIB: u64 = local_models::GIB;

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
    /// Where the file is downloaded from, in order: DanyWhere's own server,
    /// which also works on networks that block Hugging Face, then Hugging
    /// Face. Both hold the pinned revision, checked by its sha256.
    pub fn urls(&self) -> Vec<String> {
        vec![
            danywhere_core::model_selection::own_server_url(self.id, self.revision, self.file),
            self.url(),
        ]
    }

    /// The file on Hugging Face: the pinned revision, never `main`.
    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.file
        )
    }

    /// The model of an entry of the core's catalog file.
    fn of(entry: &'static ModelEntry) -> Self {
        LocalModel {
            id: &entry.id,
            name: &entry.name,
            repo: &entry.repo,
            revision: &entry.revision,
            file: &entry.file,
            size_bytes: entry.download_bytes,
            sha256: &entry.sha256,
            min_memory_bytes: entry.min_memory_bytes(),
        }
    }
}

/// The models of `danywhere-core/data/local-models.toml` (compiled in and
/// checked by a test there), in the file's order. Until 2026-12-04 they
/// were constants here.
static MODELS: Lazy<Vec<LocalModel>> = Lazy::new(|| {
    local_models::bundled()
        .models
        .iter()
        .map(LocalModel::of)
        .collect()
});

/// Every model the setup can download, the one it suggests first; the
/// setup and Storage list them in this order.
pub fn models() -> &'static [LocalModel] {
    &MODELS
}

/// The model a blank or unknown stored id stands for among `models`: the
/// first, the catalog's default. Which model the setup suggests comes from
/// the offer (`super::offer`, the core's `local_models::view`), which
/// follows the user's languages and the computer; a blank id never follows
/// it, so DanyWhere doesn't switch models by itself when those change (plan
/// "Modellangebot nach Rechner und Sprache", 2.6: a choice stays a choice).
/// The setup stores the id of the model it sets up.
pub fn suggested_in(models: &[LocalModel]) -> &LocalModel {
    &models[0]
}

/// The model a blank or unknown stored id stands for ([`suggested_in`]).
pub fn suggested() -> &'static LocalModel {
    suggested_in(models())
}

/// The model stored as `id` among `models`, if there is one.
pub fn find<'a>(models: &'a [LocalModel], id: &str) -> Option<&'a LocalModel> {
    let id = id.trim();
    models.iter().find(|model| model.id == id)
}

/// The model stored as `id`, if DanyWhere knows it.
pub fn by_id(id: &str) -> Option<&'static LocalModel> {
    find(models(), id)
}

/// The model stored as `id` among `models`, or why there is none: what a
/// command that acts on one model answers for an id it doesn't know.
pub fn find_known<'a>(models: &'a [LocalModel], id: &str) -> Result<&'a LocalModel, String> {
    find(models, id).ok_or_else(|| format!("DanyWhere has no local model '{}'", id.trim()))
}

/// [`find_known`] among the models DanyWhere offers.
pub fn known(id: &str) -> Result<&'static LocalModel, String> {
    find_known(models(), id)
}

/// The model the local provider's stored id `id` stands for among `models`:
/// the one it names (trimmed), or the suggested one when `id` is `None`,
/// blank or names no model DanyWhere knows (an entry an update renamed or
/// removed). A status, a request, the background work and the settings
/// window (`chosenLocalModel`) all go by it, so they agree (review of
/// feat/more-local-models, finding 1); a status names its model, so the
/// asker sees which one it got. Commands that act on one model the window
/// names (download, cancel, delete) take [`find_known`] instead.
pub fn chosen<'a>(models: &'a [LocalModel], id: Option<&str>) -> &'a LocalModel {
    id.and_then(|id| find(models, id))
        .unwrap_or_else(|| suggested_in(models))
}

/// [`chosen`] among the models DanyWhere offers: the model a stored id
/// stands for.
pub fn stored(id: Option<&str>) -> &'static LocalModel {
    chosen(models(), id)
}

/// Two models for tests that need more than the one of the catalog: small
/// files, made-up pins, and B needs more memory than A.
#[cfg(test)]
pub(crate) mod testing {
    use super::{LocalModel, GIB};

    pub(crate) const MODEL_A: LocalModel = LocalModel {
        id: "test-a",
        name: "Test A",
        repo: "test/a-gguf",
        revision: "0123456789abcdef0123456789abcdef01234567",
        file: "test-a-q4_0.gguf",
        size_bytes: 5,
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        min_memory_bytes: 8 * GIB,
    };

    pub(crate) const MODEL_B: LocalModel = LocalModel {
        id: "test-b",
        name: "Test B",
        repo: "test/b-gguf",
        revision: "89abcdef0123456789abcdef0123456789abcdef",
        file: "test-b-q4_0.gguf",
        size_bytes: 7,
        sha256: "89abcdef0123456789abcdef0123456789abcdef0123456789abcdef01234567",
        min_memory_bytes: 24 * GIB,
    };

    /// A catalog of two, A suggested.
    pub(crate) const TWO: &[LocalModel] = &[MODEL_A, MODEL_B];

    /// Gemma 4 12B of the catalog, for tests that need a real model.
    pub(crate) fn gemma_4_12b() -> &'static LocalModel {
        super::by_id("gemma-4-12b").expect("Gemma 4 12B in the catalog")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_names_the_pinned_revision_not_main() {
        assert_eq!(
            gemma_4_12b().url(),
            "https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf/resolve/\
             29d097773436b69ff9feafd636ab4cf873786537/gemma-4-12b-it-qat-q4_0.gguf"
        );
    }

    /// Every local model comes from DanyWhere's own address first, so that a
    /// network that blocks Hugging Face still gets it, then from Hugging
    /// Face (the user, 2026-12-10). Each needs its file on the server.
    #[test]
    fn every_local_model_comes_from_danywhere_net_first() {
        assert_eq!(
            gemma_4_12b().urls(),
            [
                "https://danywhere.net/models/gemma-4-12b-29d097773436/gemma-4-12b-it-qat-q4_0.gguf"
                    .to_string(),
                gemma_4_12b().url(),
            ]
        );
        for model in models() {
            let urls = model.urls();
            assert_eq!(urls.len(), 2, "{}", model.id);
            assert!(
                urls[0].starts_with("https://danywhere.net/models/"),
                "{}: {}",
                model.id,
                urls[0]
            );
            assert!(
                urls[0].ends_with(&format!("/{}", model.file)),
                "{}",
                urls[0]
            );
            assert_eq!(urls[1], model.url(), "{}", model.id);
        }
    }

    #[test]
    fn a_model_is_found_by_its_stored_id() {
        assert_eq!(by_id("gemma-4-12b"), Some(gemma_4_12b()));
        assert_eq!(by_id(" gemma-4-12b "), Some(gemma_4_12b()));
        assert_eq!(by_id("gemma4-12b-qat"), None);
        assert_eq!(by_id(""), None);
    }

    use super::testing::{gemma_4_12b, MODEL_A, MODEL_B, TWO};

    #[test]
    fn a_model_is_found_among_the_models_given() {
        assert_eq!(find(TWO, "test-b"), Some(&MODEL_B));
        assert_eq!(find(TWO, " test-a "), Some(&MODEL_A));
        assert_eq!(find(TWO, "gemma-4-12b"), None, "not among these");
        assert_eq!(find(TWO, ""), None);
    }

    #[test]
    fn an_unknown_model_is_an_error_that_names_it() {
        assert_eq!(find_known(TWO, "test-b"), Ok(&MODEL_B));
        let error = find_known(TWO, "llama-9").unwrap_err();
        assert!(error.contains("'llama-9'"), "{error}");
        assert_eq!(known("gemma-4-12b"), Ok(gemma_4_12b()));
        assert!(known("llama-9").is_err());
    }

    #[test]
    fn a_status_describes_the_model_asked_for_or_else_the_suggested_one() {
        assert_eq!(suggested_in(TWO), &MODEL_A);
        assert_eq!(chosen(TWO, Some("test-b")), &MODEL_B);
        assert_eq!(chosen(TWO, Some("test-a")), &MODEL_A);
        assert_eq!(chosen(TWO, None), &MODEL_A);
        assert_eq!(chosen(TWO, Some("llama-9")), &MODEL_A, "unknown");
        assert_eq!(chosen(TWO, Some("  ")), &MODEL_A, "blank");
        assert_eq!(chosen(TWO, Some(" test-b ")), &MODEL_B, "trimmed");
        assert_eq!(stored(Some("")), gemma_4_12b());
    }

    #[test]
    fn every_model_is_pinned_and_checked() {
        let mut ids = std::collections::HashSet::new();
        let mut files = std::collections::HashSet::new();
        for model in models() {
            assert!(ids.insert(model.id), "{} twice", model.id);
            // The file name is the model's place in the models folder and
            // the name of its preparation marker.
            assert!(files.insert(model.file), "{} twice", model.file);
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
        assert_eq!(suggested(), gemma_4_12b());
    }

    /// The models are the core's catalog file's, in its order.
    #[test]
    fn the_catalog_is_the_core_file() {
        let entries = &danywhere_core::local_models::bundled().models;
        assert_eq!(models().len(), entries.len());
        for (model, entry) in models().iter().zip(entries) {
            assert_eq!(
                (
                    model.id,
                    model.name,
                    model.repo,
                    model.revision,
                    model.file,
                    model.size_bytes,
                    model.sha256,
                    model.min_memory_bytes
                ),
                (
                    entry.id.as_str(),
                    entry.name.as_str(),
                    entry.repo.as_str(),
                    entry.revision.as_str(),
                    entry.file.as_str(),
                    entry.download_bytes,
                    entry.sha256.as_str(),
                    entry.min_memory_bytes()
                )
            );
        }
    }

    /// The pins and limits the two models were measured and offered with
    /// (2026-12-04): a changed revision or checksum in the file is a new
    /// model and needs a new measurement, not a slip.
    #[test]
    fn the_pins_are_the_ones_measured() {
        assert_eq!(
            models(),
            [
                LocalModel {
                    id: "gemma-4-12b",
                    name: "Gemma 4 12B",
                    repo: "google/gemma-4-12B-it-qat-q4_0-gguf",
                    revision: "29d097773436b69ff9feafd636ab4cf873786537",
                    file: "gemma-4-12b-it-qat-q4_0.gguf",
                    size_bytes: 6_975_879_296,
                    sha256: "93567e57a8fe10b23569b9d9ec38cd005deedf71e29477c421a4b83f418a538b",
                    min_memory_bytes: 15 * GIB,
                },
                LocalModel {
                    id: "gemma-4-e4b",
                    name: "Gemma 4 E4B",
                    repo: "google/gemma-4-E4B-it-qat-q4_0-gguf",
                    revision: "4b4a2c1d584be7264f87aac328a1bc739ce81b6c",
                    file: "gemma-4-E4B_q4_0-it.gguf",
                    size_bytes: 5_154_941_280,
                    sha256: "676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee",
                    min_memory_bytes: 15 * GIB,
                },
            ]
        );
    }

    /// DanyWhere (user, 2026-12-04): more models to choose from, for the same
    /// computers. Gemma 4 E4B cleaned up every dictation in the measurement
    /// and answered twice as fast as Gemma 4 12B, which stays the suggested
    /// one.
    #[test]
    fn gemma_4_e4b_is_offered_next_to_the_suggested_gemma_4_12b() {
        let e4b = by_id("gemma-4-e4b").expect("Gemma 4 E4B in the catalog");
        assert_eq!(e4b.name, "Gemma 4 E4B");
        assert_eq!(e4b.repo, "google/gemma-4-E4B-it-qat-q4_0-gguf");
        assert_eq!(e4b.file, "gemma-4-E4B_q4_0-it.gguf");
        assert_eq!(e4b.size_bytes, 5_154_941_280);
        assert_eq!(
            e4b.min_memory_bytes,
            gemma_4_12b().min_memory_bytes,
            "offered on the same computers"
        );
        assert_eq!(suggested(), gemma_4_12b());
        assert_eq!(
            models().iter().map(|model| model.id).collect::<Vec<_>>(),
            ["gemma-4-12b", "gemma-4-e4b"]
        );
    }
}
