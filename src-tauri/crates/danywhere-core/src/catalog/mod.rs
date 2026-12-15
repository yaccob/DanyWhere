//! The bundled, offline model catalog.
//!
//! `catalog.json` is a verbatim copy of the `@handy-computer/models` package's
//! catalog (the version pinned in `package.json`; `bun run check:catalog`
//! keeps the two identical). It lists every model transcribe.cpp publishes,
//! with pinned revisions, per-quant hashes and benchmark results, and marks
//! the curated subset. It is compiled into the binary so Handy ships a
//! complete model list with zero network access.
//!
//! Every supported transcription model is offered for download and mirrored
//! at the package's default quant, independently of recommendation ranking.
//!
//! Each entry is normalised into a [`ModelDescriptor`] — the same source-agnostic
//! shape every other producer (HF discovery, on-disk scans, the legacy table)
//! yields — so the catalog is "just another producer". Its explicit capabilities
//! become a [`CapabilityProbe`] with confident `Some(..)` values; the runtime
//! `GgufHeaderProber` is the same shape with `None` where a header omits a key,
//! which is why the two are interchangeable (the catalog is a baked probe).

use std::collections::{BTreeSet, HashMap, HashSet};

use once_cell::sync::Lazy;
use serde::Deserialize;

use crate::model_spec::{
    default_quant_file, CapabilityProbe, Compatibility, ModelDescriptor, ModelSource, QuantFile,
};

/// Catalog schema this loader understands. The package bumps it on any
/// breaking change; additive fields are ignored.
const SCHEMA: u32 = 2;

// DanyWhere: which models are offered, their order and their mirror live in
// `crate::model_selection` (Handy's MIRRORS and HANDY_RANKING are not used).

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogRoot {
    schema: u32,
    /// The transcribe.cpp release the catalog was built from.
    #[cfg_attr(not(test), allow(dead_code))]
    transcribe_cpp: String,
    models: Vec<CatalogModel>,
    /// Catalog id of the spoken-language detector for transcription models
    /// without their own language detection.
    #[serde(default)]
    language_detector: Option<String>,
    /// Benchmark results keyed by catalog id.
    #[serde(default)]
    results: HashMap<String, ModelResults>,
}

/// One model as written in `catalog.json`. Only the fields Handy needs are
/// declared; serde ignores the rest (license, parameters, …).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogModel {
    /// Stable package id: the HF repo name without `-gguf`.
    id: String,
    name: String,
    /// Editorial copy; empty for models that aren't curated.
    description: String,
    /// HF repo id, e.g. `handy-computer/whisper-small-gguf`.
    repository: String,
    /// Commit the files and hashes are pinned to. Both HF acquisition and
    /// mirror keys use it, so downloaded bytes provably match the hashes.
    revision: String,
    /// The loader architecture (`general.architecture`).
    family: String,
    languages: Vec<String>,
    capabilities: CatalogCaps,
    /// Key of the default file in `files`.
    quant: String,
    /// `asr`, `langid`, `vad` or `diarize`; only `asr` models transcribe.
    role: String,
    /// Oldest transcribe.cpp release that can load these files.
    #[cfg_attr(not(test), allow(dead_code))]
    min_engine: Option<String>,
    /// Every published file, keyed by quant.
    files: HashMap<String, CatalogFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogCaps {
    streaming: bool,
    translate: bool,
    language_detection: bool,
    #[serde(default)]
    timestamps: bool,
}

#[derive(Deserialize)]
struct CatalogFile {
    filename: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize, Default)]
struct ModelResults {
    /// Error percent per language identity, measured at the default quant.
    #[serde(default)]
    accuracy: HashMap<String, AccuracyCell>,
    #[serde(default)]
    performance: Performance,
}

#[derive(Deserialize)]
struct AccuracyCell {
    error: f64,
}

#[derive(Deserialize, Default)]
struct Performance {
    /// Real-time factor on the benchmark GPU (Vulkan).
    accelerated: Option<f64>,
    cpu: Option<f64>,
}

impl CatalogModel {
    fn default_file(&self) -> Option<&CatalogFile> {
        self.files.get(&self.quant)
    }

    /// Handy uses a flat models directory for mirror downloads, so only
    /// transcription models with root-level default files can be offered.
    /// Must match `offered_models` in `scripts/mirror_models.py`.
    fn is_offered(&self) -> bool {
        self.role == "asr"
            && self
                .default_file()
                .is_some_and(|file| !file.filename.contains('/'))
            && crate::model_selection::is_offered(&self.id)
    }

    /// Files ordered largest first, so the list reads F32 → Q4 like the HF repo.
    fn quant_files(&self) -> Vec<QuantFile> {
        let mut files: Vec<QuantFile> = self
            .files
            .iter()
            .map(|(quant, file)| QuantFile {
                filename: file.filename.clone(),
                quant: quant.clone(),
                size_bytes: file.size,
            })
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.size_bytes));
        files
    }
}

// ───────────────────────── scores ─────────────────────────
// The list's 0–100 bars, from the package's benchmarks with the formulas the
// previous generator used.

/// speed = 100·(1 − e^(−rtf/8)), growing toward 100.
const SPEED_SCALE: f64 = 8.0;
/// accuracy = 100·e^(−error/15), decaying from 100.
const ACCURACY_SCALE: f64 = 15.0;
/// No benchmark speed (too heavy to measure): assume slow.
const SPEED_FLOOR: f64 = 10.0;

fn speed_score(results: Option<&ModelResults>) -> f32 {
    let rtf = results.and_then(|r| r.performance.accelerated.or(r.performance.cpu));
    let score = match rtf {
        Some(rtf) if rtf > 0.0 => 100.0 * (1.0 - (-rtf / SPEED_SCALE).exp()),
        _ => SPEED_FLOOR,
    };
    score.round() as f32
}

/// Accuracy on English when measured, else on the model's first language.
fn accuracy_score(model: &CatalogModel, results: Option<&ModelResults>) -> f32 {
    let Some(results) = results else {
        return 0.0;
    };
    let headline = std::iter::once("en".to_string())
        .chain(model.languages.first().map(|l| language_identity(l)))
        .find_map(|language| results.accuracy.get(&language));
    headline
        .map(|cell| (100.0 * (-cell.error / ACCURACY_SCALE).exp()).round() as f32)
        .unwrap_or(0.0)
}

/// The package's language identity (its `languageIdentity`): base code, with
/// the aliases its benchmark keys use.
pub fn language_identity(language: &str) -> String {
    crate::model_spec::canonical_language_code(&language.to_ascii_lowercase()).to_string()
}

// ───────────────────────── descriptions ─────────────────────────

/// A factual one-liner for models the package has no editorial copy for.
fn generated_description(model: &CatalogModel) -> String {
    let mut features = Vec::new();
    if model.capabilities.translate {
        features.push("translation");
    }
    if model.capabilities.language_detection {
        features.push("auto language detection");
    }
    if model.capabilities.streaming {
        features.push("streaming");
    }
    if model.capabilities.timestamps {
        features.push("timestamps");
    }

    let languages: BTreeSet<String> = model
        .languages
        .iter()
        .map(|l| language_identity(l))
        .collect();
    let base = if languages.len() > 1 {
        format!("{}-language speech-to-text", languages.len())
    } else {
        let name = match languages.iter().next().map(String::as_str) {
            None | Some("en") => "English",
            Some("ar") => "Arabic",
            Some("ja") => "Japanese",
            Some("ko") => "Korean",
            Some("ru") => "Russian",
            Some("uk") => "Ukrainian",
            Some("vi") => "Vietnamese",
            Some("zh") => "Chinese",
            Some(other) => other,
        };
        format!("{name} speech-to-text")
    };

    if features.is_empty() {
        format!("{base}.")
    } else {
        format!("{base} with {}.", features.join(", "))
    }
}

impl From<&CatalogModel> for ModelDescriptor {
    fn from(m: &CatalogModel) -> Self {
        // The default download file. Its name is folded into the id so a catalog
        // entry collides (dedups) with the very same file later discovered in
        // the HF cache — both compute `"{repo_id}/{filename}"`.
        let files = m.quant_files();
        let default_filename = default_quant_file(&files, Some(&m.quant))
            .map(|f| f.filename.clone())
            .unwrap_or_default();
        let ranking = crate::model_selection::rank(&m.id);
        let results = ROOT.results.get(&m.id);

        ModelDescriptor {
            id: format!("{}/{}", m.repository, default_filename),
            source: ModelSource::HuggingFace {
                repo_id: m.repository.clone(),
                // Acquire at the pin: `resolve/<sha>` is immutable (CDN-friendly)
                // and guarantees the bytes match the catalog's hashes.
                revision: m.revision.clone(),
            },
            name: m.name.clone(),
            description: if m.description.is_empty() {
                generated_description(m)
            } else {
                m.description.clone()
            },
            caps: CapabilityProbe {
                verdict: Compatibility::Compatible, // published by transcribe.cpp
                display_name: None,
                architecture: Some(m.family.clone()),
                variant: None,
                parakeet_head: None,
                languages: Some(m.languages.clone()),
                supports_streaming: Some(m.capabilities.streaming),
                supports_translation: Some(m.capabilities.translate),
                supports_language_detect: Some(m.capabilities.language_detection),
                supports_vocabulary: crate::model_spec::vocabulary_by_architecture(&m.family),
            },
            files,
            default_quant: Some(m.quant.clone()),
            // ModelInfo / the UI bars use 0.0–1.0.
            speed_score: speed_score(results) / 100.0,
            accuracy_score: accuracy_score(m, results) / 100.0,
            recommended_rank: ranking.map(|(rank, _)| rank),
            recommended: ranking.is_some_and(|(_, recommended)| recommended),
        }
    }
}

/// The raw parsed catalog. Kept alive (not consumed) so data that deliberately
/// stays out of [`ModelDescriptor`] (mirrors, results) can
/// be looked up separately.
static ROOT: Lazy<CatalogRoot> = Lazy::new(|| {
    let root: CatalogRoot = serde_json::from_str(include_str!("catalog.json"))
        .expect("bundled catalog.json is valid JSON matching the catalog schema");
    assert_eq!(
        root.schema, SCHEMA,
        "bundled catalog.json has an unsupported schema"
    );
    root
});

/// Transcription models: the only role Handy can load. Language ID, VAD and
/// diarization models are published alongside them but produce no text.
fn transcription_models() -> impl Iterator<Item = &'static CatalogModel> {
    ROOT.models.iter().filter(|m| m.role == "asr")
}

/// Every language a transcription model in the catalog hears, as identities:
/// the languages the frontend's picker offers (its `LANGUAGES`).
static LANGUAGES: Lazy<HashSet<String>> = Lazy::new(|| {
    transcription_models()
        .flat_map(|m| m.languages.iter().map(|l| language_identity(l)))
        .collect()
});

/// Whether the picker offers this language identity.
pub fn offers_language(identity: &str) -> bool {
    LANGUAGES.contains(identity)
}

/// Every transcription model Handy can download, normalised into descriptors.
pub static CATALOG: Lazy<Vec<ModelDescriptor>> = Lazy::new(|| {
    transcription_models()
        .filter(|m| m.is_offered())
        .map(ModelDescriptor::from)
        .collect()
});

/// The spoken-language detector the catalog names (`languageDetector`): the
/// file Handy fetches, at the package's default quant, and the labels it can
/// tell apart.
pub struct LanguageDetectorFile {
    /// Catalog id (DanyWhere's mirror names its releases after it).
    pub id: String,
    pub repo_id: String,
    pub revision: String,
    pub filename: String,
    pub size_bytes: u64,
    sha256: String,
    /// The detector's own codes (`iw`, `jw`, `tl`, `no` included).
    pub labels: Vec<String>,
}

pub static LANGUAGE_DETECTOR: Lazy<Option<LanguageDetectorFile>> = Lazy::new(|| {
    let id = ROOT.language_detector.as_deref()?;
    let model = ROOT
        .models
        .iter()
        .find(|m| m.id == id && m.role == "langid")?;
    let file = model.default_file()?;
    Some(LanguageDetectorFile {
        id: model.id.clone(),
        repo_id: model.repository.clone(),
        revision: model.revision.clone(),
        filename: file.filename.clone(),
        size_bytes: file.size,
        sha256: file.sha256.clone(),
        labels: model.languages.clone(),
    })
});

/// A mirror copy of a catalog model's file, with the expected content hash for
/// end-to-end verification. Mirrors are untrusted bit-pipes: the sha256 here
/// (from the catalog compiled into the binary) is the trust anchor.
pub struct MirrorFile {
    pub url: String,
    pub sha256: String,
    /// Catalog size — drives progress totals and resume sanity checks.
    pub size_bytes: u64,
}

/// Ordered mirror URLs for an offered catalog model's file — any listed quant,
/// not just the default — or empty when the model isn't offered from the
/// catalog. `model_id` is the registry id (`"{repo_id}/{filename}"`). (The
/// mirror only hosts default quants; a miss there just 404s and the caller
/// reports it, so listing every quant here costs nothing.)
pub fn mirror_fallbacks(model_id: &str) -> Vec<MirrorFile> {
    let Some((m, file)) = transcription_models()
        .filter(|m| m.is_offered())
        .find_map(|m| {
            m.files
                .values()
                .find(|f| format!("{}/{}", m.repository, f.filename) == model_id)
                .map(|f| (m, f))
        })
    else {
        return Vec::new();
    };
    crate::model_selection::mirror_urls(&m.id, &m.revision, &file.filename)
        .into_iter()
        .map(|url| MirrorFile {
            url,
            sha256: file.sha256.clone(),
            size_bytes: file.size,
        })
        .collect()
}

/// Copies of the language detector's file, from DanyWhere's own server and
/// mirror like the offered models (Hugging Face remains the fallback).
pub fn language_detector_mirrors() -> Vec<MirrorFile> {
    LANGUAGE_DETECTOR.as_ref().map_or_else(Vec::new, |d| {
        crate::model_selection::mirror_urls(&d.id, &d.revision, &d.filename)
            .into_iter()
            .map(|url| MirrorFile {
                url,
                sha256: d.sha256.clone(),
                size_bytes: d.size_bytes,
            })
            .collect()
    })
}

/// The size and SHA-256 the catalog pins for one file: the trust anchor for
/// its bytes, whichever server delivered them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedFile {
    pub size_bytes: u64,
    pub sha256: String,
}

/// What the catalog pins for `filename` in the Hugging Face repository
/// `repo_id` at `revision`: any model it lists (speech models, the language
/// detector, offered or not) and any quant. `None` for a file the catalog
/// doesn't list at that revision, such as a model found in the HF cache that
/// no catalog entry describes.
pub fn pinned_file(repo_id: &str, revision: &str, filename: &str) -> Option<PinnedFile> {
    ROOT.models
        .iter()
        .filter(|m| m.repository == repo_id && m.revision == revision)
        .flat_map(|m| m.files.values())
        .find(|f| f.filename == filename)
        .map(|f| PinnedFile {
            size_bytes: f.size,
            sha256: f.sha256.clone(),
        })
}

/// Capabilities the catalog states for a model variant (the catalog id equals
/// the variant the engine reports). Covers every catalogued model, offered or
/// not, so files from older releases (e.g. the legacy Whisper `.bin`s) are
/// described correctly too.
pub fn known_capabilities(variant: &str) -> Option<KnownCapabilities> {
    transcription_models()
        .find(|m| m.id == variant)
        .map(|m| KnownCapabilities {
            streaming: m.capabilities.streaming,
            translate: m.capabilities.translate,
            language_detection: m.capabilities.language_detection,
        })
}

/// DanyWhere: every transcription model of the catalog, offered or not, by
/// the id the app knows it under: its descriptor's,
/// `"<repository>/<default file>"`.
static MODELS_BY_APP_ID: Lazy<HashMap<String, &'static CatalogModel>> = Lazy::new(|| {
    transcription_models()
        .map(|model| (ModelDescriptor::from(model).id, model))
        .collect()
});

/// DanyWhere: the descriptor of the catalog's transcription model the app
/// knows as `model_id`, offered for download or not: a server may write
/// with a model the app doesn't offer (`server_model_choice`).
pub fn descriptor_of(model_id: &str) -> Option<ModelDescriptor> {
    MODELS_BY_APP_ID
        .get(model_id)
        .map(|model| ModelDescriptor::from(*model))
}

/// DanyWhere: the catalog's own id (`parakeet-ultra`) of the model the app
/// knows as `model_id`; the engine reports the same as the model's variant.
/// `None` for anything that isn't the catalog's default file of a model: a
/// file the user put into the models folder, or another quantization.
pub fn catalog_id(model_id: &str) -> Option<&'static str> {
    MODELS_BY_APP_ID
        .get(model_id)
        .map(|model| model.id.as_str())
}

/// DanyWhere: the languages the catalog lists for the model the app knows
/// as `model_id`, as language identities (`es` for `es-ES` and `es-US`),
/// each once, in the catalog's order; none for a model it doesn't list.
pub fn model_languages(model_id: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    MODELS_BY_APP_ID
        .get(model_id)
        .into_iter()
        .flat_map(|model| model.languages.iter())
        .map(|language| language_identity(language))
        .filter(|identity| seen.insert(identity.clone()))
        .collect()
}

/// DanyWhere: the id the app knows the catalog's model `catalog_id` under
/// (`"<repository>/<default file>"`), the reverse of [`catalog_id`].
pub fn app_model_id(catalog_id: &str) -> Option<&'static str> {
    MODELS_BY_APP_ID
        .iter()
        .find(|(_, model)| model.id == catalog_id)
        .map(|(app_id, _)| app_id.as_str())
}

/// DanyWhere: the catalog's own id of the model whose default file is named
/// `file_name` (the name alone, without a folder): how a DanyWhere server
/// knows a model the app holds as a file. `None` for a name that is no
/// model's default file, or more than one model's.
pub fn catalog_id_of_file(file_name: &str) -> Option<&'static str> {
    if file_name.is_empty() {
        return None;
    }
    let mut named = MODELS_BY_APP_ID
        .iter()
        .filter(|(app_id, _)| app_id.rsplit('/').next() == Some(file_name))
        .map(|(_, model)| model.id.as_str());
    let model = named.next()?;
    // Two models with a file of this name: it names neither.
    named.next().is_none().then_some(model)
}

/// DanyWhere: every file the catalog lists for a transcription model, by its
/// name, with that model's catalog id; `None` for a name two models share.
static MODELS_BY_FILE: Lazy<HashMap<&'static str, Option<&'static str>>> = Lazy::new(|| {
    let mut models = HashMap::new();
    for model in transcription_models() {
        for file in model.files.values() {
            models
                .entry(file.filename.as_str())
                .and_modify(|named| *named = None)
                .or_insert(Some(model.id.as_str()));
        }
    }
    models
});

/// DanyWhere: the catalog's own id of the model one of whose files is named
/// `file_name` (the name alone), whichever quantization: the model is the
/// same, only its numbers are rounded otherwise. [`catalog_id_of_file`]
/// knows the default file alone. `None` for a name the catalog doesn't list.
pub fn model_with_file(file_name: &str) -> Option<&'static str> {
    MODELS_BY_FILE.get(file_name).copied().flatten()
}

/// DanyWhere: the catalog's own id of the model whose file names itself the
/// `variant` of `architecture` in its header (`stt.variant`,
/// `general.architecture`), whatever the file is called. The variant is the
/// catalog's id, or that without the family's name (`unified-en-0.6b`).
pub fn model_of_variant(architecture: &str, variant: &str) -> Option<&'static str> {
    let with_family = format!("{architecture}-{variant}");
    transcription_models()
        .map(|model| model.id.as_str())
        .find(|id| *id == variant || *id == with_family)
}

/// DanyWhere: the architecture (`parakeet`, `whisper`) of the catalog's
/// model `catalog_id`, as the engine reports it for the loaded model.
pub fn architecture(catalog_id: &str) -> Option<&'static str> {
    transcription_models()
        .find(|model| model.id == catalog_id)
        .map(|model| model.family.as_str())
}

/// The catalog's view of what a model can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownCapabilities {
    pub streaming: bool,
    pub translate: bool,
    pub language_detection: bool,
}

/// The catalog descriptor + specific `files[]` entry owning `filename`,
/// matched across every listed quant (not just the default) of every offered
/// transcription model. `repo_id`, when given, must also match — the HF-cache
/// scan uses it to keep a foreign repo that happens to reuse a catalog
/// filename from masquerading as ours.
pub fn file_in_catalog(
    filename: &str,
    repo_id: Option<&str>,
) -> Option<(&'static ModelDescriptor, &'static QuantFile)> {
    let catalog: &'static Vec<ModelDescriptor> = Lazy::force(&CATALOG);
    catalog.iter().find_map(|d| {
        if let Some(repo) = repo_id {
            match &d.source {
                ModelSource::HuggingFace { repo_id: r, .. } if r == repo => {}
                _ => return None,
            }
        }
        d.files
            .iter()
            .find(|f| f.filename == filename)
            .map(|f| (d, f))
    })
}

/// Editorial recommended rank keyed by descriptor id (the same id the model
/// registry uses). Built once from the catalog.
static RANK_BY_ID: Lazy<HashMap<String, u32>> = Lazy::new(|| {
    CATALOG
        .iter()
        .filter_map(|d| d.recommended_rank.map(|r| (d.id.clone(), r)))
        .collect()
});

/// Recommended rank for a model id (lower = higher priority). Returns
/// `u32::MAX` for unranked/unknown ids so they sort last in an ascending sort.
pub fn rank_of(model_id: &str) -> u32 {
    RANK_BY_ID.get(model_id).copied().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_spec::KNOWN_ARCHES;

    /// DanyWhere (the user's 173 a): every model DanyWhere offers is of a
    /// family Sharplight loads, so none falls away.
    #[test]
    fn every_offered_model_is_of_a_family_that_stays() {
        let offered: Vec<&CatalogModel> =
            transcription_models().filter(|m| m.is_offered()).collect();
        assert_eq!(offered.len(), crate::model_selection::offered().len());
        for model in offered {
            assert!(
                crate::model_families::KEPT_ARCHITECTURES.contains(&model.family.as_str()),
                "{} is of the family {}",
                model.id,
                model.family
            );
        }
    }

    #[test]
    fn every_quantization_of_a_model_names_the_model() {
        for (file, model) in [
            ("parakeet-ultra-Q8_0.gguf", "parakeet-ultra"),
            ("parakeet-ultra-Q4_K_M.gguf", "parakeet-ultra"),
            (
                "nemotron-3.5-asr-streaming-0.6b-F16.gguf",
                "nemotron-3.5-asr-streaming-0.6b",
            ),
            // One DanyWhere doesn't offer.
            ("parakeet-tdt-0.6b-v3-Q5_K_M.gguf", "parakeet-tdt-0.6b-v3"),
        ] {
            assert_eq!(model_with_file(file), Some(model), "{file}");
        }
        assert_eq!(catalog_id_of_file("parakeet-ultra-Q4_K_M.gguf"), None);
        for unknown in ["", "my-own.gguf", "lang-id-voxlingua107-ecapa-F16.gguf"] {
            assert_eq!(model_with_file(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn a_files_own_word_for_its_variant_names_the_model() {
        for (variant, model) in [
            (
                "nemotron-3.5-asr-streaming-0.6b",
                Some("nemotron-3.5-asr-streaming-0.6b"),
            ),
            ("unified-en-0.6b", Some("parakeet-unified-en-0.6b")),
            ("nobodys-0.6b", None),
            ("", None),
        ] {
            assert_eq!(model_of_variant("parakeet", variant), model, "{variant}");
        }
        assert_eq!(model_of_variant("canary", "unified-en-0.6b"), None);
    }

    #[test]
    fn catalog_parses_and_offers_models() {
        assert!(!CATALOG.is_empty(), "bundled catalog should offer models");
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|d| d.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "catalog descriptor ids must be unique");
    }

    #[test]
    fn names_a_language_detector() {
        let detector = LANGUAGE_DETECTOR
            .as_ref()
            .expect("catalog names a language detector");
        assert!(detector.filename.ends_with(".gguf"));
        assert!(detector.labels.iter().any(|l| l == "en"));
        assert!(detector.labels.iter().any(|l| l == "iw"));
    }

    #[test]
    fn only_transcription_models_are_loaded() {
        // Language ID (ecapa_tdnn), VAD (silero_vad) and diarization
        // (sortformer) models are published but produce no transcription text.
        for arch in ["ecapa_tdnn", "silero_vad", "sortformer"] {
            assert!(
                CATALOG
                    .iter()
                    .all(|d| d.caps.architecture.as_deref() != Some(arch)),
                "{arch} must not be in the transcription catalog"
            );
        }
    }

    #[test]
    fn selected_models_are_offered_at_the_package_default() {
        for m in transcription_models()
            .filter(|m| m.default_file().is_some_and(|f| !f.filename.contains('/')))
            .filter(|m| crate::model_selection::is_offered(&m.id))
        {
            let id = format!("{}/{}", m.repository, m.default_file().unwrap().filename);
            let desc = CATALOG
                .iter()
                .find(|d| d.id == id)
                .expect("ASR model is offered");
            assert_eq!(desc.default_quant.as_deref(), Some(m.quant.as_str()));
            assert_eq!(m.quant, "Q8_0");
        }
    }

    #[test]
    fn scores_are_normalised_0_to_1() {
        for d in CATALOG.iter() {
            assert!((0.0..=1.0).contains(&d.speed_score), "{} speed", d.id);
            assert!((0.0..=1.0).contains(&d.accuracy_score), "{} acc", d.id);
        }
    }

    #[test]
    fn every_description_is_filled() {
        for d in CATALOG.iter() {
            assert!(!d.description.is_empty(), "{}: empty description", d.id);
        }
    }

    #[test]
    fn selection_names_offered_models() {
        for o in crate::model_selection::offered() {
            let id = &o.id;
            let model = transcription_models()
                .find(|m| m.id == *id)
                .unwrap_or_else(|| panic!("selected model {id} is not in the catalog"));
            assert!(model.is_offered(), "selected model {id} is not offered");
        }
    }

    #[test]
    fn every_offered_model_has_mirror_fallbacks_with_hashes() {
        // The mirror fallback is the safety net for HF outages and blocked
        // networks; an offered entry without one silently loses that net.
        for d in CATALOG.iter() {
            let mirrors = mirror_fallbacks(&d.id);
            assert!(!mirrors.is_empty(), "{}: no mirror fallbacks", d.id);
            for m in &mirrors {
                assert_eq!(m.sha256.len(), 64, "{}: mirror entry lacks a sha256", d.id);
                assert!(m.size_bytes > 0, "{}: mirror entry lacks a size", d.id);
                assert!(m.url.starts_with("https://"), "{}: bad url {}", d.id, m.url);
            }
        }
    }

    // Every file DanyWhere fetches from Hugging Face has a size and a hash
    // to check it against: each quant of each offered model and the language
    // detector, at the revision its download names.
    #[test]
    fn every_downloadable_file_is_pinned() {
        let mut checked = 0;
        for d in CATALOG.iter() {
            let ModelSource::HuggingFace { repo_id, revision } = &d.source else {
                panic!("{}: catalog model without a Hugging Face source", d.id);
            };
            for file in &d.files {
                let pinned = pinned_file(repo_id, revision, &file.filename)
                    .unwrap_or_else(|| panic!("{}: {} is not pinned", d.id, file.filename));
                assert_eq!(pinned.sha256.len(), 64, "{}: {}", d.id, file.filename);
                assert!(pinned.sha256.chars().all(|c| c.is_ascii_hexdigit()));
                assert_eq!(pinned.size_bytes, file.size_bytes, "{}", d.id);
                checked += 1;
            }
        }
        let detector = LANGUAGE_DETECTOR
            .as_ref()
            .expect("the catalog names a detector");
        let pinned = pinned_file(&detector.repo_id, &detector.revision, &detector.filename)
            .expect("the language detector is pinned");
        assert_eq!(
            (pinned.size_bytes, pinned.sha256.as_str()),
            (detector.size_bytes, detector.sha256.as_str())
        );
        assert!(checked > CATALOG.len(), "only {checked} files checked");
    }

    // Another revision or another repository is not the file the catalog
    // pinned, so it gets no hash to be checked against.
    #[test]
    fn a_file_at_another_revision_or_repository_is_not_pinned() {
        let detector = LANGUAGE_DETECTOR
            .as_ref()
            .expect("the catalog names a detector");
        assert_eq!(
            pinned_file(&detector.repo_id, "main", &detector.filename),
            None
        );
        assert_eq!(
            pinned_file("someone/else-gguf", &detector.revision, &detector.filename),
            None
        );
        assert_eq!(
            pinned_file(&detector.repo_id, &detector.revision, "other.gguf"),
            None
        );
    }

    fn catalog_id_of(descriptor: &ModelDescriptor) -> &'static str {
        transcription_models()
            .find(|m| descriptor.id.starts_with(&format!("{}/", m.repository)))
            .map(|m| m.id.as_str())
            .unwrap_or_else(|| panic!("{} has no catalog entry", descriptor.id))
    }

    #[test]
    fn offers_exactly_the_danywhere_selection() {
        let offered: BTreeSet<&str> = CATALOG.iter().map(catalog_id_of).collect();
        let selection: BTreeSet<&str> = crate::model_selection::offered()
            .iter()
            .map(|o| o.id.as_str())
            .collect();
        assert_eq!(offered, selection);
    }

    #[test]
    fn offers_the_selection_decided_on_2026_11_05_and_nemotron_streaming() {
        // Variant B of qa/2026-11-04_2337_model-offer-and-auto-download.md in
        // the DanyWhere sidecar: Parakeet Ultra replaces Parakeet TDT 0.6B v3,
        // Canary 1B v2 replaces Whisper medium. Nemotron Streaming 3.5 joined
        // on 2026-12-06 (qa/2026-12-06_2005_auftrag-nemotron-ins-angebot.md
        // there): the only offered model with a live preview in languages
        // other than English, so it stands next to the English one.
        let order: Vec<&str> = crate::model_selection::offered()
            .iter()
            .map(|o| o.id.as_str())
            .collect();
        assert_eq!(
            order,
            [
                "parakeet-ultra",
                "whisper-large-v3-turbo",
                "canary-1b-v2",
                "parakeet-unified-en-0.6b",
                "nemotron-3.5-asr-streaming-0.6b",
                "whisper-small",
                "canary-180m-flash",
            ]
        );
    }

    #[test]
    fn a_live_preview_is_on_offer_beyond_english() {
        // "Live" in the overlay shows words only with a streaming model. One
        // that hears nothing but English leaves everyone else without it.
        let streaming: Vec<&CatalogModel> = transcription_models()
            .filter(|m| m.is_offered() && m.capabilities.streaming)
            .collect();
        for language in ["de", "fr", "es", "it", "pl", "pt", "uk", "ru", "ja", "hu"] {
            assert!(
                streaming
                    .iter()
                    .any(|m| m.languages.iter().any(|l| language_identity(l) == language)),
                "no offered model shows a live preview for {language}"
            );
        }
    }

    #[test]
    fn nemotron_streaming_is_no_general_favourite() {
        // On FLEURS it makes about twice the errors of Parakeet Ultra in
        // German and English; it is offered for its live preview, not as a
        // model to steer new users to.
        let (_, recommended) = crate::model_selection::rank("nemotron-3.5-asr-streaming-0.6b")
            .expect("Nemotron Streaming is on offer");
        assert!(!recommended);
        let nemotron = CATALOG
            .iter()
            .find(|d| catalog_id_of(d) == "nemotron-3.5-asr-streaming-0.6b")
            .expect("Nemotron Streaming is in the offered catalog");
        assert!(!nemotron.recommended);
        assert_eq!(nemotron.caps.supports_streaming, Some(true));
        assert_eq!(nemotron.caps.supports_language_detect, Some(true));
        assert_eq!(nemotron.caps.supports_translation, Some(false));
    }

    #[test]
    fn every_offered_file_fits_a_github_release() {
        // The mirror is GitHub releases, which take files below 2 GiB.
        const GITHUB_RELEASE_FILE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
        for m in transcription_models().filter(|m| m.is_offered()) {
            let file = m
                .default_file()
                .expect("offered models have a default file");
            assert!(
                file.size < GITHUB_RELEASE_FILE_LIMIT,
                "{} ({} bytes) does not fit a GitHub release",
                m.id,
                file.size
            );
        }
    }

    /// DanyWhere: the rule for Sharplight's recognition names models by
    /// their catalog id (`recognition::SHARPLIGHT_RECOGNIZES`).
    #[test]
    fn a_model_of_the_app_is_known_by_its_catalog_id_and_architecture() {
        let ultra = CATALOG
            .iter()
            .find(|d| d.id.starts_with("handy-computer/parakeet-ultra-gguf/"))
            .expect("the catalog offers Parakeet Ultra");
        assert_eq!(catalog_id(&ultra.id), Some("parakeet-ultra"));
        assert_eq!(architecture("parakeet-ultra"), Some("parakeet"));
        // Every model on offer has one, and it is the one its repository is
        // listed under.
        for descriptor in CATALOG.iter() {
            assert_eq!(
                catalog_id(&descriptor.id),
                Some(catalog_id_of(descriptor)),
                "{}",
                descriptor.id
            );
        }

        // Another file of the same repository was never measured, and a
        // file of the user's is no model of the catalog.
        assert_eq!(
            catalog_id("handy-computer/parakeet-ultra-gguf/parakeet-ultra-F32.gguf"),
            None
        );
        assert_eq!(catalog_id("parakeet-ultra-Q8_0"), None);
        assert_eq!(catalog_id(""), None);
        assert_eq!(architecture("a-model-of-my-own"), None);
    }

    #[test]
    fn a_models_default_file_names_the_model() {
        assert_eq!(
            catalog_id_of_file("parakeet-ultra-Q8_0.gguf"),
            Some("parakeet-ultra")
        );
        // For every model on offer whose file name is its own.
        for descriptor in CATALOG.iter() {
            let file = descriptor.id.rsplit('/').next().unwrap_or_default();
            let shared = CATALOG
                .iter()
                .filter(|other| other.id.rsplit('/').next() == Some(file))
                .count()
                > 1;
            if !shared {
                assert_eq!(
                    catalog_id_of_file(file),
                    Some(catalog_id_of(descriptor)),
                    "{file}"
                );
            }
        }
        // Another file of the model, a file of the user's, a path.
        assert_eq!(catalog_id_of_file("parakeet-ultra-F32.gguf"), None);
        assert_eq!(catalog_id_of_file("my-own-model.gguf"), None);
        assert_eq!(
            catalog_id_of_file("handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf"),
            None
        );
        assert_eq!(catalog_id_of_file(""), None);
    }

    #[test]
    fn a_catalog_model_has_the_id_the_app_knows_it_under() {
        assert_eq!(
            app_model_id("parakeet-ultra"),
            Some("handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf")
        );
        // There and back for every model on offer.
        for descriptor in CATALOG.iter() {
            assert_eq!(
                app_model_id(catalog_id_of(descriptor)),
                Some(descriptor.id.as_str()),
                "{}",
                descriptor.id
            );
        }
        assert_eq!(app_model_id("a-model-of-my-own"), None);
        assert_eq!(app_model_id(""), None);
    }

    #[test]
    fn the_default_model_comes_first_and_is_recommended() {
        let first = CATALOG
            .iter()
            .min_by_key(|d| d.recommended_rank.unwrap_or(u32::MAX))
            .expect("catalog offers models");
        assert_eq!(catalog_id_of(first), "parakeet-ultra");
        assert!(first.recommended);
        let recommended: Vec<&str> = crate::model_selection::offered()
            .iter()
            .filter(|o| o.recommended)
            .map(|o| o.id.as_str())
            .collect();
        for d in CATALOG.iter() {
            assert_eq!(
                d.recommended,
                recommended.contains(&catalog_id_of(d)),
                "{}",
                d.id
            );
        }
    }

    #[test]
    fn files_come_only_from_danywhere_mirrors() {
        // The GitHub mirror holds every file and comes last; DanyWhere's own
        // server may come before it. Both carry the catalog's pin.
        for d in CATALOG.iter() {
            let mirrors = mirror_fallbacks(&d.id);
            let filename = d.id.rsplit('/').next().unwrap();
            let (github, own) = mirrors
                .split_last()
                .unwrap_or_else(|| panic!("{}: no mirror", d.id));
            assert!(
                github
                    .url
                    .starts_with(crate::model_selection::mirror_releases()),
                "{}",
                github.url
            );
            assert!(
                own.len() <= 1,
                "{}: {} mirrors before GitHub",
                d.id,
                own.len()
            );
            for m in own {
                assert!(
                    m.url.starts_with(crate::model_selection::own_server()),
                    "{}",
                    m.url
                );
            }
            for m in &mirrors {
                assert!(m.url.ends_with(&format!("/{filename}")), "{}", m.url);
                assert!(!m.url.contains("handy.computer"), "{}", m.url);
                assert_eq!(
                    (&m.sha256, m.size_bytes),
                    (&github.sha256, github.size_bytes)
                );
            }
        }
    }

    /// Whisper Turbo is downloaded from DanyWhere's own address first, then
    /// from the GitHub mirror, then from Hugging Face (the user, 2026-12-10).
    #[test]
    fn whisper_turbo_comes_from_danywhere_net_first() {
        let urls: Vec<String> = mirror_fallbacks(
            "handy-computer/whisper-large-v3-turbo-gguf/whisper-large-v3-turbo-Q8_0.gguf",
        )
        .into_iter()
        .map(|m| m.url)
        .collect();
        assert_eq!(
            urls,
            [
                "https://danywhere.net/models/whisper-large-v3-turbo-5eaf945c7978/whisper-large-v3-turbo-Q8_0.gguf",
                "https://github.com/yaccob/DanyWhere-models/releases/download/whisper-large-v3-turbo-5eaf945c7978/whisper-large-v3-turbo-Q8_0.gguf",
            ]
        );
    }

    /// Every file DanyWhere downloads comes from its own address first, so
    /// that a network that blocks Hugging Face or GitHub still gets it: every
    /// offered model and the language detector (the user, 2026-12-10: "ein
    /// Client sollte möglichst nie auf Hugging Face angewiesen sein"). Each
    /// file has to be on the server, fetched there with its pin.
    #[test]
    fn every_file_comes_from_danywhere_net_first() {
        for d in CATALOG.iter() {
            let mirrors = mirror_fallbacks(&d.id);
            assert_eq!(mirrors.len(), 2, "{}", d.id);
            assert!(
                mirrors[0].url.starts_with("https://danywhere.net/models/"),
                "{}: {}",
                d.id,
                mirrors[0].url
            );
        }
        let detector = language_detector_mirrors();
        assert_eq!(detector.len(), 2);
        assert_eq!(
            detector[0].url,
            "https://danywhere.net/models/lang-id-voxlingua107-ecapa-41cf26039e31/\
             lang-id-voxlingua107-ecapa-F16.gguf"
        );
        assert!(crate::model_selection::own_server().starts_with("https://danywhere.net/"));
    }

    #[test]
    fn catalog_capabilities_are_known_by_variant() {
        // Whisper large-v3-turbo cannot translate; the engine reports that it
        // can for the legacy .bin, so the catalog's answer has to win.
        let turbo = known_capabilities("whisper-large-v3-turbo").expect("turbo is catalogued");
        assert!(!turbo.translate);
        assert!(turbo.language_detection);
        let medium = known_capabilities("whisper-medium").expect("medium is catalogued");
        assert!(medium.translate);
        assert!(known_capabilities("not-a-model").is_none());
    }

    #[test]
    fn catalog_matches_the_engine_handy_ships() {
        // Every model must be loadable by the transcribe-cpp crate we link.
        // The app crate links it, so its Cargo.toml pins the version.
        let cargo = include_str!("../../../../Cargo.toml");
        let engine = cargo
            .lines()
            .find_map(|line| {
                line.strip_prefix("transcribe-cpp = { version = \"")
                    .and_then(|rest| rest.split('"').next())
            })
            .expect("Cargo.toml pins a transcribe-cpp version");
        let parse = |v: &str| -> Vec<u32> {
            v.trim_start_matches('v')
                .split(['.', '-', '+'])
                .take(3)
                .map(|p| p.parse().unwrap_or(0))
                .collect()
        };
        assert!(
            parse(&ROOT.transcribe_cpp) <= parse(engine),
            "catalog built for transcribe.cpp {} but Handy links {}",
            ROOT.transcribe_cpp,
            engine
        );
        for m in transcription_models() {
            if let Some(min) = &m.min_engine {
                assert!(
                    parse(min) <= parse(engine),
                    "{} needs transcribe.cpp {min}, Handy links {engine}",
                    m.id
                );
            }
        }
    }

    #[test]
    fn catalog_architectures_are_known_to_capability_probe() {
        let missing: BTreeSet<&str> = CATALOG
            .iter()
            .filter_map(|d| d.caps.architecture.as_deref())
            .filter(|arch| !KNOWN_ARCHES.contains(arch))
            .collect();

        assert!(
            missing.is_empty(),
            "catalog architecture(s) missing from KNOWN_ARCHES: {:?}",
            missing
        );
    }

    #[test]
    fn generated_descriptions_read_naturally() {
        let gigaam = transcription_models()
            .find(|m| m.id == "gigaam-v3-ctc")
            .unwrap();
        assert!(generated_description(gigaam).starts_with("Russian speech-to-text"));
        let whisper = transcription_models()
            .find(|m| m.id == "whisper-tiny")
            .unwrap();
        assert!(generated_description(whisper).contains("-language speech-to-text with"));
    }
}
