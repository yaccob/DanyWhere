use anyhow::Result;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::events::{CoreEvent, DownloadEvent, EventSink};
use danywhere_core::model_choice::model_of;
use danywhere_core::settings::SettingsFile;
use danywhere_core::speech_failure::ModelMissing;
use hf_hub::api::tokio::CancellationToken;
use log::{debug, info, warn};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

mod discovery;
pub mod download;
mod dropped;
mod fetch;
mod hf_cache;
mod hf_check;
mod identifier_files;
mod language;
mod progress;
mod retired;

pub use dropped::DroppedModel;
pub use identifier_files::{fetch_after, IDENTIFIER_TRIES};
pub use language::effective_language;
pub(crate) use language::supported_code;
pub use progress::{ProgressTarget, LANGUAGE_DETECTOR_ID};
pub use retired::RetiredModel;

use hf_cache::hf_cached_path;
use retired::RETIRED_ONNX_MODELS;

// DanyWhere: the model's spec and the frontend's model entry are value types
// in the core (`model_spec`), which the catalog builds as well.
use danywhere_core::model_spec::{DiskStatus, ModelInfo, ModelSource};

/// RAII guard that clears the `is_rescanning` single-flight flag on drop, so the
/// slot is released on every exit path (including early returns and `?`).
struct RescanGuard {
    flag: Arc<AtomicBool>,
}

impl Drop for RescanGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

pub struct ModelManager {
    /// The settings: the selected model is cleared when its files are gone,
    /// and set to the first downloaded one when none is.
    settings: Arc<dyn SettingsFile + Send + Sync>,
    /// Where the models' state and downloads are told.
    events: Arc<dyn EventSink>,
    /// The app's folders: the models dir's parent, the bundled models and
    /// the Hugging Face caches of a portable install.
    paths: AppPaths,
    models_dir: PathBuf,
    available_models: Mutex<HashMap<String, ModelInfo>>,
    cancel_flags: Arc<Mutex<HashMap<String, CancellationToken>>>,
    /// Single-flight guard for [`Self::rescan_local_models`] so concurrent
    /// refresh requests coalesce instead of scanning the disk in parallel.
    is_rescanning: Arc<AtomicBool>,
    /// One language detector transfer at a time, however many downloads
    /// want it.
    detector_download: tokio::sync::Mutex<()>,
    /// The speech helper identifies spoken languages on this computer, so
    /// its identifier is the detector kept here (`identifier_files`).
    identify_through_helper: AtomicBool,
    /// Where Hugging Face downloads come from and go to.
    hf_origin: hf_check::HfOrigin,
    /// DanyWhere: the speech model files found that DanyWhere doesn't run
    /// any more (`dropped`).
    dropped: Mutex<Vec<DroppedModel>>,
    /// DanyWhere: the names of the dropped models the settings chose at the
    /// start, until the app has told the user.
    dropped_choices: Mutex<Vec<String>>,
}

impl ModelManager {
    /// The models in the app's folders (`paths`): their state and downloads
    /// go to `events`, the selected model is read from and written to
    /// `settings`. Needs no app (layer rework, step 1e-a).
    pub fn new(
        paths: &AppPaths,
        events: Arc<dyn EventSink>,
        settings: Arc<dyn SettingsFile + Send + Sync>,
    ) -> Result<Self> {
        // Create models directory in app data
        let models_dir = paths
            .models_dir()
            .map_err(|e| anyhow::anyhow!("Failed to get app data dir: {}", e))?;

        if !models_dir.exists() {
            fs::create_dir_all(&models_dir)?;
        }

        // DanyWhere: no entries for the Whisper files in GGML's old format
        // any more (the user's 173 a); one found on disk falls away with
        // the other files DanyWhere doesn't run (`dropped`).
        let mut available_models = HashMap::new();

        // Seed the bundled offline catalog before the on-disk scans, so a model
        // already in the HF cache dedups onto its richer catalog entry (the scans
        // only insert ids not already present) instead of showing as a bare cache
        // find. Additive — see `seed_catalog_models`.
        Self::seed_catalog_models(&mut available_models);

        // Auto-discover custom speech models (.gguf) in the models directory
        let mut dropped =
            match Self::discover_custom_transcribe_models(&models_dir, &mut available_models) {
                Ok(dropped) => dropped,
                Err(e) => {
                    warn!("Failed to discover custom models: {}", e);
                    Vec::new()
                }
            };

        // Auto-discover speech models already in the shared HF cache.
        dropped.extend(Self::discover_hf_cache_models(paths, &mut available_models));

        let manager = Self {
            settings,
            events,
            paths: paths.clone(),
            models_dir,
            available_models: Mutex::new(available_models),
            cancel_flags: Arc::new(Mutex::new(HashMap::new())),
            is_rescanning: Arc::new(AtomicBool::new(false)),
            detector_download: tokio::sync::Mutex::new(()),
            identify_through_helper: AtomicBool::new(false),
            hf_origin: hf_check::HfOrigin::default(),
            dropped: Mutex::new(dropped),
            dropped_choices: Mutex::new(Vec::new()),
        };

        // Check which models are already downloaded
        manager.update_download_status()?;

        // DanyWhere: which of the dropped files the settings chose, before
        // the choice is given up below, so the app can say so.
        manager.note_dropped_choices();

        // Auto-select a model if none is currently selected
        manager.auto_select_model_if_needed()?;

        Ok(manager)
    }

    pub fn get_available_models(&self) -> Vec<ModelInfo> {
        let mut list: Vec<ModelInfo> = {
            let models = self.available_models.lock().unwrap();
            models.values().cloned().collect()
        };
        // Stable, reasonable order: catalog editorial rank first (lower = higher
        // priority), then any other recommended model, then by accuracy, speed,
        // and name. `ModelInfo` doesn't carry rank, so resolve it by id from the
        // catalog here.
        list.sort_by(|a, b| {
            danywhere_core::catalog::rank_of(&a.id)
                .cmp(&danywhere_core::catalog::rank_of(&b.id))
                .then((!a.is_recommended).cmp(&(!b.is_recommended)))
                .then(b.accuracy_score.total_cmp(&a.accuracy_score))
                .then(b.speed_score.total_cmp(&a.speed_score))
                .then_with(|| a.name.cmp(&b.name))
        });
        list
    }

    /// Seed every bundled catalog default into the registry (additive).
    /// Alternate quants are discovered from disk instead.
    ///
    /// Runs before the on-disk scans so a cached model dedups onto its
    /// catalog entry.
    fn seed_catalog_models(available_models: &mut HashMap<String, ModelInfo>) {
        use std::collections::hash_map::Entry;
        let mut added = 0usize;
        for desc in danywhere_core::catalog::CATALOG.iter() {
            if let Entry::Vacant(slot) = available_models.entry(desc.id.clone()) {
                slot.insert(desc.to_model_info(&DiskStatus::default()));
                added += 1;
            }
        }
        info!("Seeded {} catalog model(s) into the registry", added);
    }

    /// Claim the single rescan slot. Returns a guard that releases it on drop,
    /// or `None` if a rescan is already running (callers should just skip).
    fn try_start_rescan(&self) -> Option<RescanGuard> {
        if self.is_rescanning.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(RescanGuard {
                flag: self.is_rescanning.clone(),
            })
        }
    }

    /// Re-run the local discovery scans (custom models dir + shared HF cache) so
    /// models dropped in or downloaded outside Handy show up without a restart.
    /// The merge is additive: only new ids are inserted, so existing entries keep
    /// their values. It then runs [`Self::update_download_status`],
    /// which recomputes disk-derived flags for *every* entry; a rescan racing an
    /// in-flight download can briefly clear its `is_downloading`, but the download
    /// continues and the event-driven UI self-corrects.
    ///
    /// The disk walk and 64 KiB header probes run against a cloned snapshot
    /// *off-lock* so readers never block on I/O; only the brief merge takes the
    /// registry lock. Concurrent calls coalesce via [`Self::try_start_rescan`].
    pub fn rescan_local_models(&self) -> Result<()> {
        let _guard = match self.try_start_rescan() {
            Some(g) => g,
            None => {
                debug!("Model rescan already in progress; skipping");
                return Ok(());
            }
        };

        // Snapshot the current registry and discover against the copy off-lock.
        // The discover_* helpers are purely additive (they skip ids already in
        // the map), so the snapshot ends up as {current} ∪ {newly-found}.
        let mut snapshot = self.available_models.lock().unwrap().clone();
        // DanyWhere: what fell away is never in the registry, so each scan
        // finds all of it again.
        let mut dropped =
            match Self::discover_custom_transcribe_models(&self.models_dir, &mut snapshot) {
                Ok(dropped) => dropped,
                Err(e) => {
                    warn!("Rescan: failed to discover custom models: {}", e);
                    Vec::new()
                }
            };
        dropped.extend(Self::discover_hf_cache_models(&self.paths, &mut snapshot));
        *self.dropped.lock().unwrap() = dropped;

        // Merge only the genuinely-new ids back into the live registry. `or_insert`
        // leaves every existing entry exactly as it was.
        let mut added = 0usize;
        {
            let mut live = self.available_models.lock().unwrap();
            for (id, info) in snapshot {
                if let std::collections::hash_map::Entry::Vacant(entry) = live.entry(id) {
                    entry.insert(info);
                    added += 1;
                }
            }
        }

        self.update_download_status()?;
        self.auto_select_model_if_needed()?;
        if added > 0 {
            info!("Model rescan discovered {} new model(s)", added);
        }
        self.events.send(CoreEvent::ModelsUpdated);
        Ok(())
    }

    /// The model `model_id`, also asked for as a choice that names its place
    /// (`danywhere_core::model_choice`).
    pub fn get_model_info(&self, model_id: &str) -> Option<ModelInfo> {
        let models = self.available_models.lock().unwrap();
        models.get(model_of(model_id)).cloned()
    }

    /// DanyWhere: the model `model_id` as the server in use may hold it: the
    /// listed one, or a model of the catalog the app doesn't offer for
    /// download (`model_selection.toml`), listed from now on without files,
    /// as a server writes with it (Qwen3-ASR for Japanese). `None` for an id
    /// that is no model of the catalog.
    pub fn know_for_server(&self, model_id: &str) -> Option<ModelInfo> {
        let mut models = self.available_models.lock().unwrap();
        if let Some(listed) = models.get(model_id) {
            return Some(listed.clone());
        }
        let info =
            danywhere_core::catalog::descriptor_of(model_id)?.to_model_info(&DiskStatus::default());
        info!(
            "The catalog's model '{model_id}' is listed for the server in use, without files here"
        );
        models.insert(model_id.to_string(), info.clone());
        Some(info)
    }

    fn update_download_status(&self) -> Result<()> {
        // Snapshot in-flight download ids before taking the registry lock (the
        // two locks are never nested) so a mid-download entry is never dropped.
        let downloading_ids: HashSet<String> =
            self.cancel_flags.lock().unwrap().keys().cloned().collect();
        let mut models = self.available_models.lock().unwrap();
        Self::refresh_download_status(&self.paths, &self.models_dir, &mut models, &downloading_ids);
        Ok(())
    }

    /// The disk-derived flags of every entry, from `models_dir` and the HF
    /// caches; entries that exist only because of a file go with it, unless
    /// they are downloading (`downloading_ids`).
    fn refresh_download_status(
        paths: &AppPaths,
        models_dir: &Path,
        models: &mut HashMap<String, ModelInfo>,
        downloading_ids: &HashSet<String>,
    ) {
        let mut vanished_models: Vec<String> = Vec::new();

        for model in models.values_mut() {
            if let ModelSource::HuggingFace { repo_id, revision } = &model.source {
                // A models-dir copy counts too: mirror-fallback downloads land
                // there, and it makes manual drop-ins of catalog files work.
                let local_path = models_dir.join(&model.filename);
                let partial_path = models_dir.join(format!("{}.partial", model.filename));
                model.is_downloaded = hf_cached_path(paths, repo_id, revision, &model.filename)
                    .is_some()
                    || local_path.exists();
                model.is_downloading = false;
                model.partial_size = partial_path.metadata().map(|m| m.len()).unwrap_or(0);
                // Alternate-quant entries exist only because their file was
                // discovered on disk — the catalog offers just the default
                // quant, so they are never presented for download. When the
                // file is gone, the entry goes with it.
                if !model.is_downloaded
                    && !downloading_ids.contains(&model.id)
                    && Self::disappears_when_missing(model)
                {
                    vanished_models.push(model.id.clone());
                }
                continue;
            }
            let model_path = models_dir.join(&model.filename);
            let partial_path = models_dir.join(format!("{}.partial", model.filename));

            model.is_downloaded = model_path.exists();
            model.is_downloading = false;

            // Get partial file size if it exists
            if partial_path.exists() {
                model.partial_size = partial_path.metadata().map(|m| m.len()).unwrap_or(0);
            } else {
                model.partial_size = 0;
            }

            // Custom entries are discovered from files and have no download
            // source. Once their file is gone, keeping the entry would offer a
            // Download action that can never succeed.
            if !model.is_downloaded
                && !downloading_ids.contains(&model.id)
                && Self::disappears_when_missing(model)
            {
                vanished_models.push(model.id.clone());
            }
        }

        for id in vanished_models {
            models.remove(&id);
        }
    }

    /// Whether `filename` is a catalog-listed quant of `repo_id` other than
    /// the default — the only quant the catalog seeds and offers for download.
    fn is_catalog_alternate_quant(repo_id: &str, filename: &str) -> bool {
        danywhere_core::catalog::file_in_catalog(filename, Some(repo_id)).is_some_and(
            |(desc, file)| {
                desc.default_file()
                    .is_some_and(|d| d.filename != file.filename)
            },
        )
    }

    /// Entries discovered exclusively from disk should disappear with their
    /// files. Catalog defaults remain so the UI can offer them for download.
    fn disappears_when_missing(model: &ModelInfo) -> bool {
        model.is_custom
            || match &model.source {
                ModelSource::HuggingFace { repo_id, .. } => {
                    Self::is_catalog_alternate_quant(repo_id, &model.filename)
                }
                _ => false,
            }
    }

    fn selected_model_is_available(models: &HashMap<String, ModelInfo>, model_id: &str) -> bool {
        models
            .get(model_id)
            .is_some_and(|model| model.is_downloaded)
    }

    /// The catalog model that now owns the file a model named `id` stood
    /// for. A file put into the models folder is a model named after the
    /// file (its name without the extension) until the catalog offers that
    /// very file; then the registry holds it under the catalog's id only.
    fn catalog_model_of_file(models: &HashMap<String, ModelInfo>, id: &str) -> Option<String> {
        if id.is_empty() || models.contains_key(id) {
            return None;
        }
        let mut owners = models.values().filter(|model| {
            !model.is_custom
                && model.is_downloaded
                && matches!(model.source, ModelSource::HuggingFace { .. })
                && [".gguf", ".bin"]
                    .iter()
                    .any(|extension| model.filename.strip_suffix(extension) == Some(id))
        });
        let owner = owners.next()?;
        owners.next().is_none().then(|| owner.id.clone())
    }

    /// A choice saved under a file's name follows the file to the catalog's
    /// id, in the values in use, the defaults and every profile. Without
    /// this the choice would count as a model whose files are gone.
    fn follow_files_into_the_catalog(&self) {
        let settings = danywhere_core::settings::load(&*self.settings);
        let renames: Vec<(String, String)> = {
            let models = self.available_models.lock().unwrap();
            danywhere_core::selected_model::ids(&settings)
                .into_iter()
                .filter_map(|id| Self::catalog_model_of_file(&models, &id).map(|to| (id, to)))
                .collect()
        };
        if renames.is_empty() {
            return;
        }
        for (from, to) in &renames {
            info!("The chosen model '{from}' is the catalog's '{to}' now; the choice follows its file");
        }
        let _ = danywhere_core::settings::update(&*self.settings, |stored| {
            for (from, to) in &renames {
                danywhere_core::selected_model::rename(stored, from, to);
            }
            Ok(())
        });
    }

    fn auto_select_model_if_needed(&self) -> Result<()> {
        self.follow_files_into_the_catalog();
        let mut settings = danywhere_core::settings::load(&*self.settings);

        // A model cannot remain selected after its files disappear. Catalog
        // entries stay in the registry so they can be downloaded again, so
        // checking only whether the id exists is not sufficient.
        if !settings.selected_model.is_empty() {
            let is_available = {
                let models = self.available_models.lock().unwrap();
                Self::selected_model_is_available(&models, model_of(&settings.selected_model))
            };

            // A retired model on disk stays selected so the frontend can
            // offer its replacement. It can't load: it isn't in the registry.
            let is_retired = RETIRED_ONNX_MODELS
                .iter()
                .any(|model| model.id == settings.selected_model && self.is_retired_on_disk(model));

            // DanyWhere: while the settings use a server, the server alone
            // may hold a model of the catalog, without its files here
            // (`server_dictation`).
            let kept_for_server = danywhere_core::server_dictation::keeps_selection_without_files(
                &settings,
                &settings.selected_model,
            );
            if !is_available && kept_for_server {
                info!(
                    "Selected model '{}' has no files here; it stays selected for the server in use",
                    danywhere_core::model_choice::for_log(&settings.selected_model)
                );
                // One the app doesn't offer is listed for the server, so
                // that it loads there (Qwen3-ASR for Japanese).
                self.know_for_server(&settings.selected_model);
            } else if !is_available
                && !is_retired
                && danywhere_core::model_choice::only_here(&settings.selected_model)
                && settings.onboarding_completed
            {
                self.replace_by_one_here(&settings);
                return Ok(());
            } else if !is_available && !is_retired {
                info!(
                    "Selected model '{}' is not available on disk; clearing selection",
                    danywhere_core::model_choice::for_log(&settings.selected_model)
                );
                let gone = std::mem::take(&mut settings.selected_model);
                let _ = danywhere_core::settings::update(&*self.settings, |stored| {
                    if stored.selected_model == gone {
                        stored.selected_model = String::new();
                    }
                    Ok(())
                });
            }
        }

        // If onboarding is still pending, do not auto-select just because a
        // compatible model exists on disk or in the shared HF cache. The
        // onboarding model step should present that choice explicitly.
        if !settings.onboarding_completed {
            debug!("Skipping model auto-selection until onboarding is complete");
            return Ok(());
        }

        // If no model is selected, pick the first downloaded one using the same
        // ranked order the UI receives.
        if settings.selected_model.is_empty() {
            if let Some(available_model) = self
                .get_available_models()
                .into_iter()
                .find(|model| model.is_downloaded)
            {
                info!(
                    "Auto-selecting model: {} ({})",
                    available_model.id, available_model.name
                );

                // Update settings with the selected model. DanyWhere: nobody
                // chose a server for it, so none set up later gets the sound
                // (`danywhere_core::model_choice`).
                let _ = danywhere_core::settings::update(&*self.settings, |stored| {
                    stored.selected_model =
                        danywhere_core::model_choice::on_this_computer(&available_model.id);
                    Ok(())
                });

                info!("Successfully auto-selected model: {}", available_model.id);
            }
        }

        Ok(())
    }

    /// DanyWhere: the files of the chosen model, one this computer alone
    /// transcribes with, are gone: another one that lies here takes its
    /// place, on this computer too. Without one the choice stays and says
    /// what is missing (`dictation_place`), while the settings use a server:
    /// an empty choice is the server's to fill
    /// (`server_model_choice::model_to_choose`), and no audio goes out
    /// because a file is missing.
    fn replace_by_one_here(&self, settings: &danywhere_core::settings::AppSettings) {
        let gone = settings.selected_model.clone();
        let other = self
            .get_available_models()
            .into_iter()
            .find(|model| model.is_downloaded);
        let to = match other {
            Some(model) => danywhere_core::model_choice::on_this_computer(&model.id),
            None if danywhere_core::server_dictation::keeps_selection_at_delete(
                settings, None, &gone,
            ) =>
            {
                info!(
                    "The files of the chosen model '{}' are gone; it stays chosen",
                    model_of(&gone)
                );
                return;
            }
            None => String::new(),
        };
        info!(
            "The files of the chosen model '{}' are gone; chosen instead: '{}'",
            model_of(&gone),
            model_of(&to)
        );
        let _ = danywhere_core::settings::update(&*self.settings, |stored| {
            if stored.selected_model == gone {
                stored.selected_model = to;
            }
            Ok(())
        });
    }

    pub fn delete_model(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: delete_model called for: {}", model_id);

        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        debug!("ModelManager: Found model info: {:?}", model_info);

        if let ModelSource::HuggingFace { repo_id, revision } = &model_info.source {
            // Only this entry's own file, every cached copy of it. Other
            // quants of the repo are separate entries: deleting the Q8_0
            // default must not take a user's Q5_K_M with it. Per product
            // decision this hard-removes from every HF cache, including one
            // shared with other apps. A file that can't be removed (in use on
            // Windows, permissions) fails the delete so the UI says so; copies
            // removed before it stay removed, and the entry keeps reading as
            // downloaded while any copy remains.
            let mut deleted =
                Self::delete_hf_cache_file(&self.paths, repo_id, revision, &model_info.filename)?;
            // Also remove a models-dir copy (mirror fallback / manual drop-in)
            // and any resumable partial next to it.
            for path in [
                self.models_dir.join(&model_info.filename),
                self.models_dir
                    .join(format!("{}.partial", model_info.filename)),
            ] {
                if path.exists() {
                    info!("Deleting model file at: {:?}", path);
                    fs::remove_file(&path)?;
                    deleted = true;
                }
            }
            // Files already missing (e.g. removed outside Handy) is not a failure —
            // deleting is idempotent, so this still needs to fall through and clear
            // the stale "Downloaded" entry rather than erroring out and leaving it stuck.
            if !deleted {
                debug!(
                    "ModelManager: no HF cache/model files found on disk for {}; clearing stale entry",
                    model_id
                );
            }
            // Alternate quants exist only while their files are on disk.
            if Self::is_catalog_alternate_quant(repo_id, &model_info.filename) {
                self.available_models.lock().unwrap().remove(model_id);
            }
            self.update_download_status()?;
            self.events.send(CoreEvent::ModelDeleted {
                model_id: model_id.to_string(),
            });
            return Ok(());
        }

        let model_path = self.models_dir.join(&model_info.filename);
        let partial_path = self
            .models_dir
            .join(format!("{}.partial", model_info.filename));
        debug!("ModelManager: Model path: {:?}", model_path);
        debug!("ModelManager: Partial path: {:?}", partial_path);

        let mut deleted_something = false;

        // Delete complete model file if it exists
        if model_path.exists() {
            info!("Deleting model file at: {:?}", model_path);
            fs::remove_file(&model_path)?;
            info!("Model file deleted successfully");
            deleted_something = true;
        }

        // Delete partial file if it exists
        if partial_path.exists() {
            info!("Deleting partial file at: {:?}", partial_path);
            fs::remove_file(&partial_path)?;
            info!("Partial file deleted successfully");
            deleted_something = true;
        }

        // Files already missing (e.g. removed outside Handy) is not a failure —
        // deleting is idempotent, so this still needs to fall through and clear
        // the stale "Downloaded" entry rather than erroring out and leaving it stuck.
        if !deleted_something {
            debug!(
                "ModelManager: no files found on disk for {}; clearing stale entry",
                model_id
            );
        }

        // Custom models should be removed from the list entirely since they
        // have no download URL and can't be re-downloaded
        if model_info.is_custom {
            let mut models = self.available_models.lock().unwrap();
            models.remove(model_id);
            debug!("ModelManager: removed custom model from available models");
        } else {
            // Update download status (marks predefined models as not downloaded)
            self.update_download_status()?;
            debug!("ModelManager: download status updated");
        }

        // Emit event to notify UI
        self.events.send(CoreEvent::ModelDeleted {
            model_id: model_id.to_string(),
        });

        Ok(())
    }

    /// Reconcile a model that was advertised as downloaded but whose path has
    /// since disappeared. This is deliberately narrower than a full rescan: it
    /// only runs after a definitive missing-path check and cannot disturb an
    /// unrelated in-flight download.
    fn mark_model_unavailable(&self, model_id: &str) {
        let removed = {
            let mut models = self.available_models.lock().unwrap();
            let should_remove = models
                .get(model_id)
                .is_some_and(Self::disappears_when_missing);
            if should_remove {
                models.remove(model_id);
                true
            } else if let Some(model) = models.get_mut(model_id) {
                model.is_downloaded = false;
                false
            } else {
                return;
            }
        };

        if removed {
            info!("Removing vanished discovered model '{}'", model_id);
        } else {
            info!("Marking model '{}' as unavailable on disk", model_id);
        }
        // Keep the persisted preference here: an already-loaded engine may
        // still be usable, and re-downloading this model should restore it.
        // Startup and explicit Rescan perform the broader selection cleanup.
        self.events.send(CoreEvent::ModelsUpdated);
    }

    /// DanyWhere: fails with a [`ModelMissing`] where the model isn't
    /// known, isn't downloaded, is still downloading or its file went,
    /// which the person puts right (`notices::NoticeOrigin::ModelMissing`).
    pub fn get_model_path(&self, model_id: &str) -> Result<PathBuf> {
        let model_info = self.get_model_info(model_id).ok_or_else(|| {
            ModelMissing::error(format!("Model not found: {}", model_of(model_id)))
        })?;

        if !model_info.is_downloaded {
            return Err(ModelMissing::error(format!(
                "Model not available: {}",
                model_of(model_id)
            )));
        }

        // Ensure we don't return partial files/directories
        if model_info.is_downloading {
            return Err(ModelMissing::error(format!(
                "Model is currently downloading: {}",
                model_of(model_id)
            )));
        }

        if let ModelSource::HuggingFace { repo_id, revision } = &model_info.source {
            if let Some(path) = hf_cached_path(&self.paths, repo_id, revision, &model_info.filename)
            {
                return Ok(path);
            }
            // Mirror-fallback download or manual drop-in in the models dir.
            // The complete file only ever appears after verification, so a
            // stale `.partial` alongside it is leftover noise, not a veto —
            // clear it rather than declaring the model missing.
            let local_path = self.models_dir.join(&model_info.filename);
            if local_path.exists() {
                let partial_path = self
                    .models_dir
                    .join(format!("{}.partial", model_info.filename));
                if partial_path.exists() {
                    let _ = fs::remove_file(&partial_path);
                }
                return Ok(local_path);
            }
            self.mark_model_unavailable(model_id);
            return Err(ModelMissing::error(format!(
                "Complete model file not found in HF cache or models dir: {}",
                model_id
            )));
        }

        let model_path = self.models_dir.join(&model_info.filename);
        let partial_path = self
            .models_dir
            .join(format!("{}.partial", model_info.filename));

        if !model_path.exists() {
            self.mark_model_unavailable(model_id);
            return Err(ModelMissing::error(format!(
                "Complete model file not found: {}",
                model_id
            )));
        }
        if partial_path.exists() {
            return Err(ModelMissing::error(format!(
                "Model file is incomplete: {}",
                model_id
            )));
        }
        Ok(model_path)
    }

    /// Where the models are; the local post-processing model's folder is
    /// inside it.
    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    /// The cancel tokens of the running downloads, by download id. A
    /// download of the app's own (the local post-processing model, which
    /// stays in the app) registers its token here, so
    /// [`Self::cancel_download`] stops it like a speech model's.
    pub fn download_tokens(&self) -> &Mutex<HashMap<String, CancellationToken>> {
        &self.cancel_flags
    }

    /// Where the models' state and downloads are told; the app's own
    /// download reports there too.
    pub fn event_sink(&self) -> Arc<dyn EventSink> {
        self.events.clone()
    }

    pub fn cancel_download(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: cancel_download called for: {}", model_id);

        // Trigger the cancellation token to stop the download. The HF path
        // aborts its in-flight chunk tasks and unwinds promptly; the URL path
        // observes it on the next chunk of its stream loop.
        {
            let flags = self.cancel_flags.lock().unwrap();
            if let Some(token) = flags.get(model_id) {
                token.cancel();
                info!("Cancellation token triggered for: {}", model_id);
            } else {
                warn!("No active download found for: {}", model_id);
            }
        }

        // Update state immediately for UI responsiveness
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(model_id) {
                model.is_downloading = false;
            }
        }

        // Update download status to reflect current state
        self.update_download_status()?;

        // Emit cancellation event so all UI components can clear their state
        self.events
            .send(CoreEvent::Download(DownloadEvent::Cancelled {
                model_id: model_id.to_string(),
            }));

        info!("Download cancellation initiated for: {}", model_id);
        Ok(())
    }
}

/// Test helpers that the tests of several files of this module share.
#[cfg(test)]
mod test_support {
    use danywhere_core::model_spec::ModelDescriptor;
    use std::fs;
    use std::path::{Path, PathBuf};

    pub(super) fn add_cached_model(
        cache: &Path,
        repo_id: &str,
        revision: &str,
        filename: &str,
    ) -> PathBuf {
        let repo_dir = cache.join(format!("models--{}", repo_id.replace('/', "--")));
        let snapshot = repo_dir.join("snapshots").join(revision).join(filename);
        fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
        fs::create_dir_all(repo_dir.join("refs")).unwrap();
        fs::write(repo_dir.join("refs").join(revision), revision).unwrap();
        fs::write(&snapshot, b"model").unwrap();
        snapshot
    }

    pub(super) fn catalog_model(id_prefix: &str) -> &'static ModelDescriptor {
        danywhere_core::catalog::CATALOG
            .iter()
            .find(|d| d.id.starts_with(id_prefix))
            .unwrap_or_else(|| panic!("catalog has {id_prefix}"))
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::catalog_model;
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::model_spec::{CapabilityProbe, ModelDescriptor, QuantFile};
    use tempfile::TempDir;

    /// The seam to the local post-processing model (strand A3): the app's
    /// own download registers its token in `download_tokens`, and
    /// `cancel_download` with its id stops it like a speech model's.
    #[test]
    fn cancel_download_stops_a_download_the_app_registered() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;

        let data = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let manager = ModelManager::new(
            &paths,
            Arc::new(RecordingSink::default()),
            Arc::new(MemoryFile::default()),
        )
        .unwrap();
        let token = CancellationToken::new();
        manager
            .download_tokens()
            .lock()
            .unwrap()
            .insert("local-llm:a-model".to_string(), token.clone());

        manager.cancel_download("local-llm:a-model").unwrap();

        assert!(token.is_cancelled());
    }

    /// DanyWhere (layer rework, step 1e-a): the manager is built without the
    /// app, from its folders, an event sink and a settings file; a selected
    /// model whose files are gone is cleared in that file.
    #[test]
    fn a_manager_without_the_app_clears_a_selection_whose_files_are_gone() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;

        let data = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let mut stored = danywhere_core::settings::get_default_settings();
        stored.selected_model = "a-model-never-downloaded".to_string();
        let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));

        let manager =
            ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone()).unwrap();

        let after: danywhere_core::settings::AppSettings =
            serde_json::from_value(file.stored().unwrap()).unwrap();
        assert_eq!(after.selected_model, "");
        assert_eq!(manager.models_dir(), data.path().join("models").as_path());
        assert!(manager.models_dir().is_dir());
    }

    /// DanyWhere: a tester dictates through the server in use without any
    /// file of the model (`danywhere_core::server_dictation`), so a chosen
    /// model of the catalog stays chosen while the settings use a server, of
    /// either kind; without one it is cleared as before.
    #[test]
    fn a_selection_without_files_stays_while_the_settings_use_a_server() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let ultra = catalog_model("handy-computer/parakeet-ultra-gguf/")
            .id
            .clone();
        let selection_after = |set: &dyn Fn(&mut danywhere_core::settings::AppSettings)| {
            let data = TempDir::new().unwrap();
            let paths = AppPaths::new(
                SystemDirs {
                    app_data: Some(data.path().to_path_buf()),
                    ..SystemDirs::default()
                },
                None,
                None,
            );
            let mut stored = danywhere_core::settings::get_default_settings();
            stored.selected_model = ultra.clone();
            set(&mut stored);
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let _manager =
                ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone())
                    .unwrap();
            let after: danywhere_core::settings::AppSettings =
                serde_json::from_value(file.stored().unwrap()).unwrap();
            after.selected_model
        };

        // A DanyWhere server with an address.
        assert_eq!(
            selection_after(&|settings| {
                settings.server_address = "wss://studio.example:8443".to_string();
            }),
            ultra
        );
        // A Sharplight server, at its address as the settings come.
        assert_eq!(
            selection_after(&|settings| settings.server_kind = ServerKind::Sharplight),
            ultra
        );
        // No server in use: cleared, as before.
        assert_eq!(selection_after(&|_| {}), "");
        assert_eq!(
            selection_after(&|settings| {
                settings.server_kind = ServerKind::Sharplight;
                settings.server_enabled = false;
            }),
            ""
        );
    }

    /// The files of a model chosen for this computer are gone at the start:
    /// another one that lies here takes its place, on this computer too, and
    /// without one the choice stays; neither becomes the server's.
    #[test]
    fn a_choice_for_this_computer_whose_files_are_gone_never_becomes_the_servers() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::model_choice::on_this_computer;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let ultra = on_this_computer(&catalog_model("handy-computer/parakeet-ultra-gguf/").id);
        let other = catalog_model("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/");
        for (server, other_here) in [(true, false), (true, true), (false, false), (false, true)] {
            let data = TempDir::new().unwrap();
            let models = data.path().join("models");
            fs::create_dir_all(&models).unwrap();
            if other_here {
                let file = &other.default_file().unwrap().filename;
                fs::write(models.join(file), b"a model file").unwrap();
            }
            let dirs = SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            };
            let mut stored = danywhere_core::settings::get_default_settings();
            stored.onboarding_completed = true;
            stored.server_kind = ServerKind::Sharplight;
            stored.server_enabled = server;
            stored.selected_model = ultra.clone();
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let _manager = ModelManager::new(
                &AppPaths::new(dirs, None, None),
                Arc::new(RecordingSink::default()),
                file.clone(),
            )
            .unwrap();
            let after = danywhere_core::settings::load(&*file).selected_model;
            let expected = match other_here {
                true => on_this_computer(&other.id),
                false => ultra.clone(),
            };
            assert_eq!(after, expected, "server {server}, another {other_here}");
        }
    }

    /// Nothing is chosen (the person deleted their own file, say), and the
    /// app takes a model that lies here: nobody chose a server for it, so
    /// none set up later gets the sound.
    #[test]
    fn a_model_the_app_takes_at_the_start_is_this_computers() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let ultra = catalog_model("handy-computer/parakeet-ultra-gguf/");
        for server in [true, false] {
            let data = TempDir::new().unwrap();
            let models = data.path().join("models");
            fs::create_dir_all(&models).unwrap();
            let name = &ultra.default_file().unwrap().filename;
            fs::write(models.join(name), b"a model file").unwrap();
            let dirs = SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            };
            let mut stored = danywhere_core::settings::get_default_settings();
            stored.onboarding_completed = true;
            stored.server_kind = ServerKind::Sharplight;
            stored.server_enabled = server;
            stored.selected_model = String::new();
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let _manager = ModelManager::new(
                &AppPaths::new(dirs, None, None),
                Arc::new(RecordingSink::default()),
                file.clone(),
            )
            .unwrap();
            let after = danywhere_core::settings::load(&*file).selected_model;
            let here = danywhere_core::model_choice::on_this_computer(&ultra.id);
            assert_eq!(after, here, "server {server}");
        }
    }

    /// DanyWhere: a model the server writes a language with need not be one
    /// the app offers for download: Qwen3-ASR writes Japanese on DanyWhere's
    /// server (sidecar qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md,
    /// finding 2). The manager knows such a model of the catalog for the
    /// server, without files, and lists it from then on, also after a
    /// restart with it chosen; a file of the user's it doesn't.
    #[test]
    fn a_catalog_model_not_offered_is_known_for_the_server() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;
        use danywhere_core::sharplight_server::ServerKind;

        let qwen = danywhere_core::catalog::app_model_id("Qwen3-ASR-1.7B")
            .expect("Qwen3-ASR in the catalog")
            .to_string();
        let manager_with = |set: &dyn Fn(&mut danywhere_core::settings::AppSettings)| {
            let data = TempDir::new().unwrap();
            let paths = AppPaths::new(
                SystemDirs {
                    app_data: Some(data.path().to_path_buf()),
                    ..SystemDirs::default()
                },
                None,
                None,
            );
            let mut stored = danywhere_core::settings::get_default_settings();
            set(&mut stored);
            let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
            let manager =
                ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone())
                    .unwrap();
            let after: danywhere_core::settings::AppSettings =
                serde_json::from_value(file.stored().unwrap()).unwrap();
            (manager, after.selected_model, data)
        };

        let (manager, _, _data) = manager_with(&|_| {});
        assert!(
            manager.get_model_info(&qwen).is_none(),
            "not offered, so not listed before"
        );
        let info = manager
            .know_for_server(&qwen)
            .expect("known for the server");
        assert_eq!(info.id, qwen);
        assert!(!info.is_downloaded);
        assert!(manager.get_model_info(&qwen).is_some());
        assert!(manager.get_available_models().iter().any(|m| m.id == qwen));
        assert!(manager.know_for_server("my-finetune.gguf").is_none());

        // Chosen for the server and started again: still chosen and known.
        let (manager, selected, _data) = manager_with(&|settings| {
            settings.server_kind = ServerKind::Sharplight;
            settings.selected_model = qwen.clone();
        });
        assert_eq!(selected, qwen);
        assert!(manager.get_model_info(&qwen).is_some());
    }
    /// A file put into the models folder is a model named after the file.
    /// Once the catalog offers that very file, it is the catalog's model
    /// under the catalog's id. A choice saved under the file's name follows
    /// the file, in the defaults and in the profiles that follow them,
    /// instead of being cleared as a model whose files are gone and replaced
    /// by the first model on disk.
    #[test]
    fn a_choice_follows_its_file_from_the_models_folder_into_the_catalog() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::profiles::{Profile, ProfileValues};
        use danywhere_core::settings::testing::MemoryFile;

        const FILE_ID: &str = "nemotron-3.5-asr-streaming-0.6b-Q8_0";
        const GONE: &str = "a-model-never-downloaded";
        let nemotron = catalog_model("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/")
            .id
            .clone();
        let parakeet = catalog_model("handy-computer/parakeet-ultra-gguf/");

        let data = TempDir::new().unwrap();
        let models = data.path().join("models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join(format!("{FILE_ID}.gguf")), b"a model file").unwrap();
        // The offer's first model is on disk too: what an emptied choice
        // would be replaced by.
        let parakeet_file = &parakeet.default_file().unwrap().filename;
        fs::write(models.join(parakeet_file), b"a model file").unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );

        let mut stored = danywhere_core::settings::get_default_settings();
        stored.onboarding_completed = true;
        stored.selected_model = FILE_ID.to_string();
        let defaults = ProfileValues::from_settings(&stored);
        stored.profiles.push(Profile::new(
            "profile_1795300000001",
            "Private",
            defaults.clone(),
        ));
        let mut work = Profile::new("profile_1795300000002", "Work", defaults.clone());
        work.values.selected_model = GONE.to_string();
        work.own.insert("selected_model".to_string());
        stored.profiles.push(work);
        stored.default_values = Some(defaults);
        let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));

        let manager =
            ModelManager::new(&paths, Arc::new(RecordingSink::default()), file.clone()).unwrap();

        // One entry for the file, the catalog's; none under the file's name.
        let listed = manager.get_available_models();
        assert!(listed.iter().any(|m| m.id == nemotron && m.is_downloaded));
        assert!(listed.iter().all(|m| m.id != FILE_ID));

        let after: danywhere_core::settings::AppSettings =
            serde_json::from_value(file.stored().unwrap()).unwrap();
        // No server got a file's name, so it stays this computer's.
        let nemotron = danywhere_core::model_choice::on_this_computer(&nemotron);
        assert_eq!(after.selected_model, nemotron, "the values in use");
        assert_eq!(
            after.default_values.as_ref().unwrap().selected_model,
            nemotron,
            "the defaults"
        );
        assert_eq!(
            after.profiles[0].values.selected_model, nemotron,
            "a profile that follows the defaults"
        );
        assert!(after.profiles[0].own.is_empty());
        // A profile's own choice of another model is left alone.
        assert_eq!(after.profiles[1].values.selected_model, GONE);
        assert!(after.profiles[1].own.contains("selected_model"));
    }

    #[test]
    fn test_catalog_quant_rendering() {
        let desc = ModelDescriptor {
            id: "org/repo/model-Q8_0.gguf".to_string(),
            source: ModelSource::HuggingFace {
                repo_id: "org/repo".to_string(),
                revision: "main".to_string(),
            },
            name: "Model".to_string(),
            description: "desc".to_string(),
            caps: CapabilityProbe::default(),
            files: vec![
                QuantFile {
                    filename: "model-Q4_K_M.gguf".to_string(),
                    quant: "Q4_K_M".to_string(),
                    size_bytes: 1,
                },
                QuantFile {
                    filename: "model-Q8_0.gguf".to_string(),
                    quant: "Q8_0".to_string(),
                    size_bytes: 2,
                },
            ],
            default_quant: Some("Q8_0".to_string()),
            speed_score: 0.5,
            accuracy_score: 0.5,
            recommended_rank: None,
            recommended: true,
        };
        let status = DiskStatus::default();

        // Default quant: plain name, badge intact.
        let default_info = desc.to_model_info(&status);
        assert_eq!(default_info.name, "Model");
        assert!(default_info.is_recommended);

        // Alternate quant: suffixed name, own id, no badge.
        let alt_info = desc.to_model_info_for_file(&desc.files[0], &status);
        assert_eq!(alt_info.id, "org/repo/model-Q4_K_M.gguf");
        assert_eq!(alt_info.name, "Model (Q4_K_M)");
        assert_eq!(alt_info.filename, "model-Q4_K_M.gguf");
        assert!(!alt_info.is_recommended);
        assert!(!alt_info.is_custom);

        // Catalog defaults stay visible for re-download when their file is gone.
        assert!(!ModelManager::disappears_when_missing(&default_info));

        let mut selection_models = HashMap::new();
        selection_models.insert(default_info.id.clone(), default_info.clone());
        assert!(!ModelManager::selected_model_is_available(
            &selection_models,
            &default_info.id
        ));
        selection_models
            .get_mut(&default_info.id)
            .unwrap()
            .is_downloaded = true;
        assert!(ModelManager::selected_model_is_available(
            &selection_models,
            &default_info.id
        ));

        // The default rendered through the per-file path matches to_model_info,
        // so seeded entries and discovered defaults can never diverge.
        let same = desc.to_model_info_for_file(&desc.files[1], &status);
        assert_eq!(same.id, default_info.id);
        assert_eq!(same.name, default_info.name);
        assert_eq!(same.is_recommended, default_info.is_recommended);
    }

    #[test]
    fn catalog_models_say_whether_they_take_word_lists() {
        let takes = |prefix: &str| {
            catalog_model(prefix)
                .to_model_info(&DiskStatus::default())
                .supports_vocabulary
        };
        assert!(takes("handy-computer/whisper-large-v3-turbo-gguf/"));
        assert!(takes("handy-computer/whisper-small-gguf/"));
        assert!(!takes("handy-computer/canary-1b-v2-gguf/"));
        assert!(!takes("handy-computer/canary-180m-flash-gguf/"));
        assert!(!takes("handy-computer/parakeet-ultra-gguf/"));
    }

    fn rust_files_under(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files_under(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }

    // No Rust file and no line of the bindings names an address on Handy's
    // servers (a host under its domain, a link to it, a mail address there).
    // The link to Handy's donation page is the one address allowed.
    #[test]
    fn no_address_on_handys_servers_in_rust_code_or_bindings() {
        // src-tauri: the app's crate, with every crate of the workspace.
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = vec![
            manifest.join("build.rs"),
            manifest.join("../src/bindings.ts"),
        ];
        rust_files_under(&manifest.join("src"), &mut files);
        rust_files_under(&manifest.join("crates"), &mut files);
        // Spelled in parts so that this test doesn't find itself.
        let domain = ["handy", "computer"].join(".");
        let donation = format!("{domain}/donate");
        let mut found = Vec::new();
        for file in &files {
            let text = fs::read_to_string(file).unwrap();
            for (number, line) in text.lines().enumerate() {
                for (at, _) in line.match_indices(domain.as_str()) {
                    let is_address = matches!(line[..at].chars().last(), Some('/' | '.' | '@'));
                    if is_address && !line[at..].starts_with(donation.as_str()) {
                        found.push(format!(
                            "{}:{}: {}",
                            file.display(),
                            number + 1,
                            line.trim()
                        ));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "{} address(es) on Handy's servers:\n{}",
            found.len(),
            found.join("\n")
        );
    }
}
