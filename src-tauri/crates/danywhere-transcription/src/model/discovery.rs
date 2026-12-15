//! The models found on disk: files placed in the models folder and GGUF
//! files in the Hugging Face caches, with what their headers advertise.

use super::dropped::{self, DroppedModel};
use super::hf_cache::{hf_caches, hf_snapshot_paths};
use super::ModelManager;
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use anyhow::Result;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::model_spec::canonicalize_supported_languages;
use danywhere_core::model_spec::{CapabilityProbe, Compatibility};
use danywhere_core::model_spec::{DiskStatus, ModelInfo, ModelSource};
use hf_hub::Cache;
use log::{info, warn};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

/// Friendly name advertised by GGUF metadata, if present. Empty strings are not
/// useful display names, so callers can keep their filename/repo fallback.
fn probed_display_name(probe: &CapabilityProbe) -> Option<String> {
    probe
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// Capability fields for a locally-discovered on-disk model, derived from its
/// GGUF header probe. Anything without readable GGUF metadata — a legacy `.bin`
/// file, or a header that simply omits a key — collapses to "no advertised
/// capability"; transcribe-cpp still reconciles the real values at load time.
/// Shared by both local discovery paths (custom models dir + HF cache) so they
/// surface capabilities identically.
struct LocalCaps {
    supports_streaming: bool,
    supports_translation: bool,
    supports_language_selection: bool,
    supports_language_detection: bool,
    supported_languages: Vec<String>,
    supports_vocabulary: bool,
}

fn local_caps(probe: &CapabilityProbe) -> LocalCaps {
    let languages = canonicalize_supported_languages(probe.languages.clone().unwrap_or_default());
    LocalCaps {
        supports_streaming: probe.supports_streaming.unwrap_or(false),
        supports_translation: probe.supports_translation.unwrap_or(false),
        // Only offer a language picker when there's more than one to choose.
        supports_language_selection: languages.len() > 1,
        supports_language_detection: probe.supports_language_detect.unwrap_or(false),
        supported_languages: languages,
        supports_vocabulary: probe.supports_vocabulary.unwrap_or(false),
    }
}

impl ModelManager {
    /// Discover the models placed in the models directory: `.gguf` files of
    /// a family DanyWhere still runs. Skips files that match predefined model
    /// filenames. DanyWhere: the user's 173 a; `.bin` files (GGML's old
    /// Whisper format) and GGUF files of other families are no models any
    /// more, and come back as what fell away
    /// (`danywhere_core::model_families`).
    pub(super) fn discover_custom_transcribe_models(
        models_dir: &Path,
        available_models: &mut HashMap<String, ModelInfo>,
    ) -> Result<Vec<DroppedModel>> {
        let mut dropped = Vec::new();
        if !models_dir.exists() {
            return Ok(dropped);
        }

        // Collect filenames of predefined models to skip
        let predefined_filenames: HashSet<String> = available_models
            .values()
            .map(|m| m.filename.clone())
            .collect();

        // Scan models directory for .bin / .gguf files
        for entry in fs::read_dir(models_dir)? {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warn!("Failed to read directory entry: {}", e);
                    continue;
                }
            };

            let path = entry.path();

            // Skip directories; the .bin / .gguf extension filter is below.
            if !path.is_file() {
                continue;
            }

            let filename = match path.file_name().and_then(|s| s.to_str()) {
                Some(name) => name.to_string(),
                None => continue,
            };

            // Skip hidden files
            if filename.starts_with('.') {
                continue;
            }

            // Only model files: GGUF `.gguf`, and GGML's old Whisper `.bin`,
            // which falls away below. Anything else — including `.partial`
            // downloads like "model.bin.partial" — is skipped, since it ends
            // in neither extension. The model ID is the filename with its
            // extension removed.
            let (model_id, is_gguf) = if let Some(stem) = filename.strip_suffix(".bin") {
                (stem.to_string(), false)
            } else if let Some(stem) = filename.strip_suffix(".gguf") {
                (stem.to_string(), true)
            } else {
                continue;
            };

            // Skip predefined model files, and the language detector (a mirror
            // download lands here), which isn't a transcription model.
            if predefined_filenames.contains(&filename)
                || danywhere_core::catalog::LANGUAGE_DETECTOR
                    .as_ref()
                    .is_some_and(|detector| detector.filename == filename)
            {
                continue;
            }

            // A file matching ANY catalog-listed quant surfaces as that catalog
            // model — full name/description/scores, quant-suffixed name for
            // non-defaults — instead of as an anonymous custom entry. (Default
            // quants never reach here: they're in `predefined_filenames`.)
            if let Some((desc, quant_file)) =
                danywhere_core::catalog::file_in_catalog(&filename, None)
            {
                let info = desc.to_model_info_for_file(
                    quant_file,
                    &DiskStatus {
                        is_downloaded: true,
                        ..Default::default()
                    },
                );
                if !available_models.contains_key(&info.id) {
                    info!(
                        "Discovered catalog quant in models dir: {} ({})",
                        info.id, filename
                    );
                    available_models.insert(info.id.clone(), info);
                }
                continue;
            }

            // Skip if model ID already exists (shouldn't happen, but be safe)
            if available_models.contains_key(&model_id) {
                continue;
            }

            // Get file size in MB
            let size_mb = match path.metadata() {
                Ok(meta) => meta.len() / (1024 * 1024),
                Err(e) => {
                    warn!("Failed to get metadata for {}: {}", filename, e);
                    0
                }
            };

            // Probe GGUF headers for advertised capabilities so a dropped-in
            // model surfaces streaming / translation / languages just like a
            // Handy-downloaded one, and for its family, which decides whether
            // DanyWhere still runs it (a `.bin` never).
            let probe = if is_gguf {
                GgufHeaderProber.probe_file(&path)
            } else {
                CapabilityProbe::default()
            };
            if let Some(reason) = danywhere_core::model_families::drop_reason(
                &filename,
                probe.architecture.as_deref(),
                probe.parakeet_head.as_deref(),
            ) {
                dropped.push(dropped::in_models_folder(
                    &filename,
                    &model_id,
                    probed_display_name(&probe),
                    size_mb,
                    &reason,
                ));
                continue;
            }
            let caps = local_caps(&probe);
            let display_name =
                probed_display_name(&probe).unwrap_or_else(|| dropped::name_from_file(&model_id));

            info!(
                "Discovered custom transcribe-cpp model: {} ({}, {} MB, streaming={})",
                model_id, filename, size_mb, caps.supports_streaming
            );

            available_models.insert(
                model_id.clone(),
                ModelInfo {
                    id: model_id,
                    name: display_name,
                    description: "Not officially supported".to_string(),
                    filename,
                    source: ModelSource::Local, // already on disk; nothing to download
                    size_mb,
                    is_downloaded: true, // Already present on disk
                    is_downloading: false,
                    partial_size: 0,
                    accuracy_score: 0.0, // Sentinel: UI hides score bars when both are 0
                    speed_score: 0.0,
                    supports_translation: caps.supports_translation,
                    is_recommended: false,
                    supported_languages: caps.supported_languages,
                    supports_language_selection: caps.supports_language_selection,
                    is_custom: true,
                    supports_streaming: caps.supports_streaming,
                    supports_language_detection: caps.supports_language_detection,
                    supports_vocabulary: caps.supports_vocabulary,
                },
            );
        }

        Ok(dropped)
    }

    /// Discover transcribe-cpp-compatible GGUF models already present in the
    /// shared Hugging Face cache, so models downloaded by Handy (or any other
    /// tool) appear in "Your Models" without re-downloading. Only architectures
    /// transcribe-cpp recognises are surfaced; arbitrary (e.g. LLM) GGUFs that
    /// share the cache are ignored.
    pub(super) fn discover_hf_cache_models(
        paths: &AppPaths,
        available_models: &mut HashMap<String, ModelInfo>,
    ) -> Vec<DroppedModel> {
        hf_caches(paths)
            .iter()
            .flat_map(|cache| Self::discover_hf_cache_models_in(cache.path(), available_models))
            .collect()
    }

    /// Scan a Hugging Face cache root (`<cache>/models--*`) for GGUF snapshots.
    /// Split from [`Self::discover_hf_cache_models`] so it can be tested against
    /// a synthetic cache directory.
    pub(super) fn discover_hf_cache_models_in(
        cache_root: &Path,
        available_models: &mut HashMap<String, ModelInfo>,
    ) -> Vec<DroppedModel> {
        let mut dropped = Vec::new();
        if !cache_root.is_dir() {
            return dropped;
        }

        // Repo+file pairs already represented (e.g. recommended/added models) so
        // the same file is not listed twice.
        let known_hf: HashSet<(String, String)> = available_models
            .values()
            .filter_map(|m| match &m.source {
                ModelSource::HuggingFace { repo_id, .. } => {
                    Some((repo_id.clone(), m.filename.clone()))
                }
                _ => None,
            })
            .collect();

        let prober = GgufHeaderProber;

        let entries = match fs::read_dir(cache_root) {
            Ok(entries) => entries,
            Err(_) => return dropped,
        };

        for entry in entries.flatten() {
            let folder = entry.file_name();
            let folder = folder.to_string_lossy();
            let Some(rest) = folder.strip_prefix("models--") else {
                continue;
            };
            // Reverse hf-hub's `org/name` -> `models--org--name` folder naming.
            let repo_id = rest.replace("--", "/");

            let caches = [Cache::new(cache_root.to_path_buf())];
            for snapshot in hf_snapshot_paths(&caches, &repo_id, "main") {
                let Some(revision) = snapshot.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Ok(files) = fs::read_dir(&snapshot) else {
                    continue;
                };

                for file in files.flatten() {
                    let fname = file.file_name().to_string_lossy().to_string();
                    if !fname.ends_with(".gguf") || !file.path().is_file() {
                        continue;
                    }
                    if known_hf.contains(&(repo_id.clone(), fname.clone())) {
                        continue;
                    }
                    let model_id = format!("{}/{}", repo_id, fname);
                    if available_models.contains_key(&model_id) {
                        continue;
                    }

                    // Catalog-listed quants (same repo) surface with full catalog
                    // metadata — quant-suffixed name for non-defaults — and skip
                    // the header probe (the catalog is authoritative for its own
                    // models). Everything else keeps the generic probed path.
                    if let Some((desc, quant_file)) =
                        danywhere_core::catalog::file_in_catalog(&fname, Some(&repo_id))
                    {
                        let info = desc.to_model_info_for_file(
                            quant_file,
                            &DiskStatus {
                                is_downloaded: true,
                                ..Default::default()
                            },
                        );
                        info!(
                            "Discovered catalog quant in HF cache: {} ({})",
                            info.id, repo_id
                        );
                        available_models.insert(info.id.clone(), info);
                        continue;
                    }

                    let path = snapshot.join(&fname);
                    let probe = prober.probe_file(&path);
                    // Only surface models transcribe-cpp recognises.
                    if probe.verdict != Compatibility::Compatible {
                        continue;
                    }
                    let caps = local_caps(&probe);

                    let size_mb = path
                        .metadata()
                        .map(|m| m.len() / (1024 * 1024))
                        .unwrap_or(0);
                    let display = probed_display_name(&probe)
                        .unwrap_or_else(|| fname.trim_end_matches(".gguf").to_string());
                    // DanyWhere (the user's 173 a): a model of a family
                    // DanyWhere doesn't run any more isn't listed; the file
                    // stays to the tools that share the cache.
                    if let Some(reason) = danywhere_core::model_families::drop_reason(
                        &fname,
                        probe.architecture.as_deref(),
                        probe.parakeet_head.as_deref(),
                    ) {
                        info!(
                            "Not listing {model_id} from the HF cache: {}, which DanyWhere doesn't run any more",
                            reason.describe()
                        );
                        dropped.push(DroppedModel {
                            id: model_id,
                            name: display,
                            filename: fname,
                            size_mb,
                            in_models_folder: false,
                        });
                        continue;
                    }

                    info!("Discovered HF cache model: {} ({})", model_id, repo_id);
                    available_models.insert(
                        model_id.clone(),
                        ModelInfo {
                            id: model_id,
                            name: display,
                            description: format!("From Hugging Face cache: {}", repo_id),
                            filename: fname,
                            source: ModelSource::HuggingFace {
                                repo_id: repo_id.clone(),
                                revision: revision.to_string(),
                            },
                            size_mb,
                            is_downloaded: true,
                            is_downloading: false,
                            partial_size: 0,
                            accuracy_score: 0.0,
                            speed_score: 0.0,
                            supports_translation: caps.supports_translation,
                            is_recommended: false,
                            supported_languages: caps.supported_languages,
                            supports_language_selection: caps.supports_language_selection,
                            is_custom: false,
                            supports_streaming: caps.supports_streaming,
                            supports_language_detection: caps.supports_language_detection,
                            supports_vocabulary: caps.supports_vocabulary,
                        },
                    );
                }
            }
        }
        dropped
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::add_cached_model;
    use super::*;
    use danywhere_core::model_spec::default_quant_file;
    use std::fs::File;
    use std::io::Write;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn build_test_gguf_string_metadata(kvs: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(kvs.len() as u64).to_le_bytes());
        for (key, value) in kvs {
            push_gguf_str(&mut out, key);
            out.extend_from_slice(&8u32.to_le_bytes()); // GGUF string value type.
            push_gguf_str(&mut out, value);
        }
        out
    }

    #[test]
    fn test_discover_custom_transcribe_models() {
        let temp_dir = TempDir::new().unwrap();
        let models_dir = temp_dir.path().to_path_buf();

        // GGUF files of a family DanyWhere runs (Whisper), placed by hand.
        let whisper = |name: &str| {
            build_test_gguf_string_metadata(&[
                ("general.architecture", "whisper"),
                ("general.name", name),
            ])
        };
        let mut custom_file = File::create(models_dir.join("my-custom-model.gguf")).unwrap();
        custom_file
            .write_all(&build_test_gguf_string_metadata(&[(
                "general.architecture",
                "whisper",
            )]))
            .unwrap();
        let mut another_file = File::create(models_dir.join("whisper_medical_v2.gguf")).unwrap();
        another_file
            .write_all(&build_test_gguf_string_metadata(&[(
                "general.architecture",
                "whisper",
            )]))
            .unwrap();
        let mut gguf_file = File::create(models_dir.join("my-gguf-model.gguf")).unwrap();
        gguf_file.write_all(&whisper("Friendly GGUF Name")).unwrap();

        // Create files that should be ignored
        File::create(models_dir.join(".hidden-model.gguf")).unwrap(); // Hidden file
        File::create(models_dir.join("readme.txt")).unwrap(); // Non-model file
        File::create(models_dir.join("predefined.gguf")).unwrap(); // Predefined filename
        File::create(models_dir.join("download.gguf.partial")).unwrap(); // Partial download
        fs::create_dir(models_dir.join("some-directory.gguf")).unwrap(); // Directory

        // Set up available_models with a predefined model
        let mut models = HashMap::new();
        models.insert(
            "predefined".to_string(),
            ModelInfo {
                id: "predefined".to_string(),
                name: "Predefined".to_string(),
                description: "Test".to_string(),
                filename: "predefined.gguf".to_string(),
                source: ModelSource::Local,
                size_mb: 100,
                is_downloaded: false,
                is_downloading: false,
                partial_size: 0,
                accuracy_score: 0.5,
                speed_score: 0.5,
                supports_translation: true,
                is_recommended: false,
                supported_languages: vec!["en".to_string()],
                supports_language_selection: true,
                is_custom: false,
                supports_streaming: false,
                supports_language_detection: true,
                supports_vocabulary: true,
            },
        );

        // Discover custom models
        let dropped =
            ModelManager::discover_custom_transcribe_models(&models_dir, &mut models).unwrap();
        assert!(dropped.is_empty(), "{dropped:?}");

        // Should have discovered 3 custom models
        assert!(models.contains_key("my-custom-model"));
        assert!(models.contains_key("whisper_medical_v2"));

        // Verify custom model properties
        let custom = models.get("my-custom-model").unwrap();
        assert_eq!(custom.name, "My Custom Model");
        assert_eq!(custom.filename, "my-custom-model.gguf");
        assert!(matches!(custom.source, ModelSource::Local)); // Custom models have no remote source
        assert!(custom.is_downloaded);
        assert!(custom.is_custom);
        assert!(ModelManager::disappears_when_missing(custom));
        assert_eq!(custom.accuracy_score, 0.0);
        assert_eq!(custom.speed_score, 0.0);
        assert!(custom.supported_languages.is_empty());

        // Verify underscore handling
        let medical = models.get("whisper_medical_v2").unwrap();
        assert_eq!(medical.name, "Whisper Medical V2");

        // The header's name wins over the file's (extension stripped for the id)
        let gguf = models.get("my-gguf-model").unwrap();
        assert_eq!(gguf.filename, "my-gguf-model.gguf");
        assert_eq!(gguf.name, "Friendly GGUF Name");
        assert!(gguf.is_custom);

        // Should NOT have discovered hidden, non-model, predefined, partial, or directories
        assert!(!models.contains_key(".hidden-model"));
        assert!(!models.contains_key("readme"));
        assert!(!models.contains_key("download.gguf"));
        assert!(!models.contains_key("some-directory"));
        assert_eq!(models.len(), 4, "{:?}", models.keys());
    }

    #[test]
    fn test_discover_custom_models_empty_dir() {
        let temp_dir = TempDir::new().unwrap();
        let models_dir = temp_dir.path().to_path_buf();

        let mut models = HashMap::new();
        let count_before = models.len();

        ModelManager::discover_custom_transcribe_models(&models_dir, &mut models).unwrap();

        // No new models should be added
        assert_eq!(models.len(), count_before);
    }

    #[test]
    fn a_mirrored_language_detector_is_not_a_custom_model() {
        let temp_dir = TempDir::new().unwrap();
        let detector = danywhere_core::catalog::LANGUAGE_DETECTOR.as_ref().unwrap();
        fs::write(temp_dir.path().join(&detector.filename), b"gguf").unwrap();

        let mut models = HashMap::new();
        ModelManager::discover_custom_transcribe_models(temp_dir.path(), &mut models).unwrap();
        assert!(models.is_empty());
    }

    #[test]
    fn test_discover_custom_models_nonexistent_dir() {
        let models_dir = PathBuf::from("/nonexistent/path/that/does/not/exist");

        let mut models = HashMap::new();
        let count_before = models.len();

        // Should not error, just return Ok
        let result = ModelManager::discover_custom_transcribe_models(&models_dir, &mut models);
        assert!(result.is_ok());
        assert_eq!(models.len(), count_before);
    }

    #[test]
    fn test_discover_catalog_alternate_quant_in_models_dir() {
        // A real catalog model with more than one quant.
        let desc = danywhere_core::catalog::CATALOG
            .iter()
            .find(|d| d.files.len() > 1)
            .expect("catalog offers multi-quant models");
        let default_filename = default_quant_file(&desc.files, desc.default_quant.as_deref())
            .unwrap()
            .filename
            .clone();
        let alt = desc
            .files
            .iter()
            .find(|f| f.filename != default_filename)
            .unwrap();

        let temp_dir = TempDir::new().unwrap();
        // Content is never probed for catalog-matched files, so empty files do.
        fs::write(temp_dir.path().join(&alt.filename), b"").unwrap();
        fs::write(temp_dir.path().join(&default_filename), b"").unwrap();

        let mut models = HashMap::new();
        ModelManager::seed_catalog_models(&mut models);
        let seeded = models.len();
        ModelManager::discover_custom_transcribe_models(temp_dir.path(), &mut models).unwrap();

        // The alternate quant surfaces as a catalog-grade HF entry…
        let ModelSource::HuggingFace { repo_id, .. } = &desc.source else {
            panic!("catalog descriptors are HF-sourced");
        };
        let alt_id = format!("{}/{}", repo_id, alt.filename);
        let info = models.get(&alt_id).expect("alternate quant discovered");
        assert_eq!(info.name, format!("{} ({})", desc.name, alt.quant));
        assert_eq!(info.description, desc.description);
        assert!(info.is_downloaded);
        assert!(!info.is_custom);
        assert!(matches!(info.source, ModelSource::HuggingFace { .. }));
        assert!(ModelManager::disappears_when_missing(info));

        // …while the default-quant file dedups onto its seeded entry: exactly
        // one new id, and no filename-stem custom entries for either file.
        assert_eq!(models.len(), seeded + 1);
        assert!(!models.contains_key(alt.filename.trim_end_matches(".gguf")));
        assert!(!models.contains_key(default_filename.trim_end_matches(".gguf")));
    }

    fn push_gguf_str(out: &mut Vec<u8>, val: &str) {
        out.extend_from_slice(&(val.len() as u64).to_le_bytes());
        out.extend_from_slice(val.as_bytes());
    }

    fn write_synthetic_gguf(path: &Path, arch: &str, languages: &[&str]) {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&0x4655_4747u32.to_le_bytes()); // magic "GGUF"
        out.extend_from_slice(&3u32.to_le_bytes()); // version
        out.extend_from_slice(&0u64.to_le_bytes()); // tensor_count
        out.extend_from_slice(&2u64.to_le_bytes()); // kv_count
                                                    // general.architecture : string
        push_gguf_str(&mut out, "general.architecture");
        out.extend_from_slice(&8u32.to_le_bytes()); // STRING
        push_gguf_str(&mut out, arch);
        // general.languages : array<string>
        push_gguf_str(&mut out, "general.languages");
        out.extend_from_slice(&9u32.to_le_bytes()); // ARRAY
        out.extend_from_slice(&8u32.to_le_bytes()); // elem STRING
        out.extend_from_slice(&(languages.len() as u64).to_le_bytes());
        for l in languages {
            push_gguf_str(&mut out, l);
        }
        fs::write(path, out).unwrap();
    }

    #[test]
    fn test_discover_hf_cache_keeps_the_cache_folder_casing() {
        // HF repo ids are case-insensitive, so another tool can cache a catalog
        // repo under other casing. On a case-sensitive filesystem only that
        // casing finds the file again, so it must not take the catalog's.
        // (DanyWhere offers no catalog repo with capitals, so the cache folder
        // carries them instead; the property under test is the same.)
        let filename = "whisper-large-v3-turbo-Q8_0.gguf";
        let folder_repo = "handy-computer/Whisper-Large-V3-Turbo-gguf";
        assert!(danywhere_core::catalog::file_in_catalog(
            filename,
            Some("handy-computer/whisper-large-v3-turbo-gguf")
        )
        .is_some());

        let cache = TempDir::new().unwrap();
        let path = add_cached_model(cache.path(), folder_repo, "main", filename);
        write_synthetic_gguf(&path, "whisper", &["en", "de"]);

        let mut models = HashMap::new();
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut models);

        let info = models
            .values()
            .find(|m| m.filename == filename)
            .expect("cached file is listed");
        assert!(
            matches!(&info.source, ModelSource::HuggingFace { repo_id, .. } if repo_id == folder_repo),
            "listed under {:?}, not the cache folder's casing",
            info.source
        );
    }

    #[test]
    fn test_discover_hf_cache_models_filters_by_arch() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // ASR repo: a whisper gguf -> should be discovered.
        let repo = root.join("models--handy-computer--whisper-test");
        fs::create_dir_all(repo.join("snapshots").join("abc123")).unwrap();
        fs::create_dir_all(repo.join("refs")).unwrap();
        fs::write(repo.join("refs").join("main"), "abc123").unwrap();
        write_synthetic_gguf(
            &repo
                .join("snapshots")
                .join("abc123")
                .join("whisper-q8.gguf"),
            "whisper",
            &["en", "de"],
        );

        // Non-ASR (llama) gguf -> must be ignored.
        let repo2 = root.join("models--someone--llama-7b");
        fs::create_dir_all(repo2.join("snapshots").join("def456")).unwrap();
        fs::create_dir_all(repo2.join("refs")).unwrap();
        fs::write(repo2.join("refs").join("main"), "def456").unwrap();
        write_synthetic_gguf(
            &repo2.join("snapshots").join("def456").join("llama-q8.gguf"),
            "llama",
            &[],
        );

        let mut models = HashMap::new();
        ModelManager::discover_hf_cache_models_in(root, &mut models);

        let id = "handy-computer/whisper-test/whisper-q8.gguf";
        let m = models.get(id).expect("whisper gguf should be discovered");
        assert!(m.is_downloaded);
        assert!(
            matches!(&m.source, ModelSource::HuggingFace { repo_id, revision }
            if repo_id == "handy-computer/whisper-test" && revision == "abc123")
        );
        assert_eq!(
            m.supported_languages,
            vec!["en".to_string(), "de".to_string()]
        );
        assert!(
            !models.contains_key("someone/llama-7b/llama-q8.gguf"),
            "non-ASR gguf must be ignored"
        );
    }

    #[test]
    fn models_found_on_disk_say_whether_they_take_word_lists() {
        let dir = TempDir::new().unwrap();
        write_synthetic_gguf(&dir.path().join("my-whisper.gguf"), "whisper", &["de"]);
        write_synthetic_gguf(&dir.path().join("my-parakeet.gguf"), "parakeet", &["de"]);
        // A Parakeet file stays only with a transducer head (173 a).
        let mut head = fs::read(dir.path().join("my-parakeet.gguf")).unwrap();
        head[16..24].copy_from_slice(&3u64.to_le_bytes()); // kv_count
        push_gguf_str(&mut head, "stt.parakeet.head_kind");
        head.extend_from_slice(&8u32.to_le_bytes()); // STRING
        push_gguf_str(&mut head, "tdt");
        fs::write(dir.path().join("my-parakeet.gguf"), head).unwrap();
        let mut models = HashMap::new();
        ModelManager::discover_custom_transcribe_models(dir.path(), &mut models).unwrap();
        assert!(models["my-whisper"].supports_vocabulary);
        assert!(!models["my-parakeet"].supports_vocabulary);

        let cache = TempDir::new().unwrap();
        let path = add_cached_model(
            cache.path(),
            "someone/whisper-x-gguf",
            "main",
            "whisper-x.gguf",
        );
        write_synthetic_gguf(&path, "whisper", &["en"]);
        let mut cached = HashMap::new();
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut cached);
        let info = cached
            .values()
            .find(|m| m.filename == "whisper-x.gguf")
            .expect("cached file is listed");
        assert!(info.supports_vocabulary);
    }
}
