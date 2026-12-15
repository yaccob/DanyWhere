//! Fetching a model's files: the language detector first where the model
//! needs it, then the model, from DanyWhere's own server and mirror before
//! Hugging Face, each file checked against the size and hash the catalog
//! pins for it.

use super::download::{HttpDownloadOutcome, DOWNLOAD_STALL_TIMEOUT, PROGRESS_TICK};
use super::hf_cache::hf_cached_path;
use super::identifier_files;
use super::progress::{HfDownloadProgress, ProgressTarget, LANGUAGE_DETECTOR_ID};
use super::ModelManager;
use anyhow::Result;
use danywhere_core::events::{CoreEvent, DownloadEvent};
use danywhere_core::model_spec::{ModelInfo, ModelSource};
use hf_hub::api::tokio::CancellationToken;
use hf_hub::{Repo, RepoType};
use log::{error, info, warn};
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One file to fetch from Hugging Face, with mirror fallback.
pub(super) struct FileTransfer<'a> {
    /// What the logs call it.
    pub(super) label: &'a str,
    pub(super) repo_id: &'a str,
    pub(super) revision: &'a str,
    pub(super) filename: &'a str,
    /// DanyWhere: the folder of the models dir a mirror's copy goes into;
    /// `None` for the models dir itself.
    pub(super) folder: Option<&'a str>,
    pub(super) mirrors: Vec<danywhere_core::catalog::MirrorFile>,
    /// The size and hash the catalog pins for the file; `None` for a file it
    /// doesn't list.
    pub(super) pinned: Option<danywhere_core::catalog::PinnedFile>,
    pub(super) progress: ProgressTarget,
}

impl<'a> FileTransfer<'a> {
    /// The file's path in the models dir, where a mirror's copy goes.
    fn local_name(&self) -> String {
        match self.folder {
            Some(folder) => format!("{folder}/{}", self.filename),
            None => self.filename.to_string(),
        }
    }

    /// A speech model's file, under its own bar from `offset` on.
    pub(super) fn model(
        model_id: &'a str,
        repo_id: &'a str,
        revision: &'a str,
        filename: &'a str,
        offset: u64,
    ) -> Self {
        Self {
            label: model_id,
            repo_id,
            revision,
            filename,
            folder: None,
            mirrors: danywhere_core::catalog::mirror_fallbacks(model_id),
            pinned: danywhere_core::catalog::pinned_file(repo_id, revision, filename),
            progress: ProgressTarget {
                model_id: model_id.to_string(),
                offset,
                total: None,
            },
        }
    }

    /// The language detector's file, reported under `progress`.
    pub(super) fn language_detector(
        detector: &'a danywhere_core::catalog::LanguageDetectorFile,
        progress: ProgressTarget,
    ) -> Self {
        Self {
            label: "the language detector",
            repo_id: &detector.repo_id,
            revision: &detector.revision,
            filename: &detector.filename,
            folder: None,
            mirrors: danywhere_core::catalog::language_detector_mirrors(),
            pinned: danywhere_core::catalog::pinned_file(
                &detector.repo_id,
                &detector.revision,
                &detector.filename,
            ),
            progress,
        }
    }
}

/// RAII guard that cleans up download state (`is_downloading` flag and cancel flag)
/// when dropped, unless explicitly disarmed. This ensures consistent cleanup on
/// every error path without requiring manual cleanup at each `?` or `return Err`.
struct DownloadCleanup<'a> {
    available_models: &'a Mutex<HashMap<String, ModelInfo>>,
    cancel_flags: &'a Arc<Mutex<HashMap<String, CancellationToken>>>,
    model_id: String,
    disarmed: bool,
}

impl<'a> Drop for DownloadCleanup<'a> {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(self.model_id.as_str()) {
                model.is_downloading = false;
            }
        }
        self.cancel_flags.lock().unwrap().remove(&self.model_id);
    }
}

impl ModelManager {
    /// Download a Hugging Face-sourced model into the shared HF cache via
    /// hf-hub, reporting progress through the same `model-download-progress`
    /// event the URL path uses. Uses hf-hub's stock cache, but deliberately
    /// disables authentication because every catalog repository is public.
    /// A model that needs the language detector gets it first, in one bar.
    async fn download_hf_model(
        &self,
        model_info: &ModelInfo,
        repo_id: String,
        revision: String,
    ) -> Result<()> {
        let model_id = model_info.id.clone();
        let filename = model_info.filename.clone();

        // Already in the shared cache (possibly from another tool), or dropped
        // into the models dir (mirror fallback / manual install)?
        let model_present = hf_cached_path(&self.paths, &repo_id, &revision, &filename).is_some()
            || self.models_dir.join(&filename).exists();
        let detector = self.missing_detector_for(model_info);
        if model_present && detector.is_none() {
            self.update_download_status()?;
            self.events
                .send(CoreEvent::Download(DownloadEvent::Complete { model_id }));
            return Ok(());
        }

        // Mark downloading; the guard resets the flag on any error path.
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(&model_id) {
                model.is_downloading = true;
            }
        }

        // Register a cancellation token so `cancel_download` can abort this
        // transfer promptly. The guard removes it on every exit path.
        let cancel_token = CancellationToken::new();
        {
            let mut flags = self.cancel_flags.lock().unwrap();
            flags.insert(model_id.clone(), cancel_token.clone());
        }

        let mut cleanup = DownloadCleanup {
            available_models: &self.available_models,
            cancel_flags: &self.cancel_flags,
            model_id: model_id.clone(),
            disarmed: false,
        };

        // The detector, then the model, as one bar: the detector's bytes come
        // first, out of both files' total.
        let mut offset = 0;
        if let Some(detector) = detector {
            let model_bytes = if model_present {
                0
            } else {
                danywhere_core::catalog::file_in_catalog(&filename, Some(&repo_id))
                    .map(|(_, file)| file.size_bytes)
                    .unwrap_or(model_info.size_mb * 1024 * 1024)
            };
            let progress = ProgressTarget {
                model_id: model_id.clone(),
                offset: 0,
                total: Some(detector.size_bytes() + model_bytes),
            };
            match self.fetch_language_detector(progress, &cancel_token).await {
                Ok(true) => offset = detector.size_bytes(),
                Ok(false) => {
                    info!("HF download cancelled for: {}", model_id);
                    return Ok(());
                }
                // The model works without it: Auto falls back to the first
                // preferred language and the language picker offers the
                // download, so it doesn't cost them the model.
                Err(e) => warn!(
                    "Language detector download failed; continuing with {}: {:#}",
                    model_id, e
                ),
            }
        }

        if !model_present {
            let transfer = FileTransfer::model(&model_id, &repo_id, &revision, &filename, offset);
            if !self.fetch_hf_file(&transfer, &cancel_token).await? {
                return Ok(());
            }
        }

        cleanup.disarmed = true;
        self.update_download_status()?;
        self.cancel_flags.lock().unwrap().remove(&model_id);
        self.events
            .send(CoreEvent::Download(DownloadEvent::Complete {
                model_id: model_id.clone(),
            }));
        info!("HF model {} downloaded", model_id);
        Ok(())
    }

    /// The language detector this computer keeps (`identifier_files`), when
    /// `model` needs it for Auto and it isn't on disk.
    fn missing_detector_for(&self, model: &ModelInfo) -> Option<identifier_files::DetectorFiles> {
        let languages = crate::language_detection::policy::ModelLanguages {
            languages: &model.supported_languages,
            detects: model.supports_language_detection,
            streaming: model.supports_streaming,
            needs_language: false,
        };
        if !crate::language_detection::policy::requires_language_detector(&languages) {
            return None;
        }
        self.detector_for_this_computer()
            .filter(|detector| !self.detector_on_disk(*detector))
    }

    /// Download the language detector on its own, tracked and cancelled under
    /// [`LANGUAGE_DETECTOR_ID`] like a model.
    pub async fn download_language_detector(&self) -> Result<()> {
        let cancel_token = CancellationToken::new();
        self.cancel_flags
            .lock()
            .unwrap()
            .insert(LANGUAGE_DETECTOR_ID.to_string(), cancel_token.clone());
        let fetched = self
            .fetch_language_detector(ProgressTarget::own(LANGUAGE_DETECTOR_ID), &cancel_token)
            .await;
        self.cancel_flags
            .lock()
            .unwrap()
            .remove(LANGUAGE_DETECTOR_ID);
        if fetched? {
            self.events
                .send(CoreEvent::Download(DownloadEvent::Complete {
                    model_id: LANGUAGE_DETECTOR_ID.to_string(),
                }));
        }
        Ok(())
    }

    /// Fetch the language detector this computer keeps (`identifier_files`)
    /// unless it's on disk. One transfer at a time: a second caller waits,
    /// then finds the files there. `Ok(false)` if cancelled.
    async fn fetch_language_detector(
        &self,
        progress: ProgressTarget,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        let detector = self
            .detector_for_this_computer()
            .ok_or_else(|| anyhow::anyhow!("The catalog names no language detector"))?;
        let _single = tokio::select! {
            guard = self.detector_download.lock() => guard,
            _ = cancel_token.cancelled() => return Ok(false),
        };
        if self.detector_on_disk(detector) {
            return Ok(true);
        }
        match detector {
            identifier_files::DetectorFiles::Gguf(file) => {
                let transfer = FileTransfer::language_detector(file, progress);
                self.fetch_hf_file(&transfer, cancel_token).await
            }
            identifier_files::DetectorFiles::Folder(identifier) => {
                self.fetch_identifier_folder(identifier, progress, cancel_token)
                    .await
            }
        }
    }

    /// Fetch one file: DanyWhere tries its mirrors first (into the models
    /// dir), then Hugging Face (into the shared cache, retrying). Either way
    /// the file must match the size and hash the catalog pins for it, or it
    /// is deleted and the fetch fails. `Ok(false)` if cancelled (partial kept
    /// for resume).
    pub(super) async fn fetch_hf_file(
        &self,
        transfer: &FileTransfer<'_>,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        let model_id = transfer.label;
        let repo_id = transfer.repo_id.to_string();
        let revision = transfer.revision.to_string();
        let filename = transfer.filename;
        let cancel_token = cancel_token.clone();

        // DanyWhere: its own server (for the models marked so) and its mirror
        // come first, in that order — they also work on networks that block
        // Hugging Face — and Hugging Face is the fallback.
        for mirror in &transfer.mirrors {
            info!("Downloading {} from mirror {}", model_id, mirror.url);
            match self
                .download_from_mirror(
                    &transfer.progress,
                    &transfer.local_name(),
                    mirror,
                    cancel_token.clone(),
                )
                .await
            {
                Ok(true) => {
                    info!("{} downloaded from mirror", model_id);
                    return Ok(true);
                }
                Ok(false) => {
                    info!("Mirror download cancelled for: {}", model_id);
                    return Ok(false);
                }
                Err(e) => warn!(
                    "Mirror download failed for {} from {}: {:?}; trying the next source",
                    model_id, mirror.url, e
                ),
            }
        }

        info!(
            "Downloading {} from {}@{} ({})",
            model_id, repo_id, revision, filename
        );

        // hf-hub has no working internal retry (its retry knobs are hardcoded
        // to zero), so a single transient fault — dropped connection, a 429
        // from the resolve endpoint, a CDN blip — would otherwise fail the
        // whole download. Each attempt resumes from the `.sync.part`
        // committed-offset marker, so a retry only re-fetches what the failed
        // attempt hadn't finished.
        // Start moderately parallel for normal-network throughput, then stay
        // sequential after the first failure. Eight simultaneous connections
        // were all reset on an affected network in #1579, while one stream
        // succeeded; four is a less aggressive fast path, and every retry uses
        // the known-compatible request pattern.
        const ATTEMPT_STREAMS: [usize; 4] = [4, 1, 1, 1];
        let mut attempt: usize = 1;
        let hf_outcome = loop {
            let stream_count = ATTEMPT_STREAMS[attempt - 1];
            info!(
                "HF download attempt {}/{} for {} using {} concurrent stream(s)",
                attempt,
                ATTEMPT_STREAMS.len(),
                model_id,
                stream_count
            );

            // Fresh client per attempt so a wedged connection from the previous
            // try can't poison the retry.
            let api = self
                .hf_origin
                .api_builder()
                // Ignore cached and environment-provided credentials. A stale token
                // can make otherwise-public downloads fail authentication.
                .with_token(None)
                .with_progress(false)
                .with_max_files(stream_count)
                .build()
                .map_err(|e| anyhow::anyhow!("Failed to init Hugging Face API: {}", e))?;
            let repo = api.repo(Repo::with_revision(
                repo_id.clone(),
                RepoType::Model,
                revision.clone(),
            ));
            let progress = HfDownloadProgress::new(self.events.clone(), transfer.progress.clone());

            // hf-hub has no internal timeouts, so a wedged connection would
            // otherwise hang this attempt forever and neither the retry loop
            // nor the mirror fallback would ever fire. The watchdog cancels a
            // per-attempt child token when progress goes stale; a user cancel
            // on the parent propagates through the same child. Each wake also
            // re-emits progress, so the reported rate decays through a lull.
            let attempt_token = cancel_token.child_token();
            let watchdog = tokio::spawn({
                let probe = progress.clone();
                let attempt_token = attempt_token.clone();
                async move {
                    loop {
                        tokio::time::sleep(PROGRESS_TICK).await;
                        if attempt_token.is_cancelled() {
                            break;
                        }
                        probe.tick();
                        if probe.last_activity().elapsed() > DOWNLOAD_STALL_TIMEOUT {
                            attempt_token.cancel();
                            break;
                        }
                    }
                }
            });
            // hf-hub only observes its token inside the chunk loop — the
            // metadata/resolve request and cache lock run before it, so a hang
            // there would ignore the cancel entirely. Race the whole future
            // against the token: on cancel, grant a short grace so an attempt
            // that IS in the chunk loop can unwind gracefully (committing the
            // `.sync.part` resume offset), then drop the future outright,
            // which aborts whatever request it was wedged in.
            let mut download = std::pin::pin!(repo.download_with_progress_cancellable(
                filename,
                progress,
                attempt_token.clone()
            ));
            let result = tokio::select! {
                r = &mut download => r,
                _ = attempt_token.cancelled() => {
                    match tokio::time::timeout(Duration::from_secs(5), &mut download).await {
                        Ok(r) => r,
                        Err(_) => Err(hf_hub::api::tokio::ApiError::Cancelled),
                    }
                }
            };
            watchdog.abort();

            match result {
                Ok(path) => break Ok(path),
                Err(hf_hub::api::tokio::ApiError::Cancelled) if cancel_token.is_cancelled() => {
                    // User cancelled. hf-hub leaves the partially downloaded
                    // `.sync.part` in the shared cache, so a later attempt resumes
                    // instead of restarting. The guard resets is_downloading and
                    // drops the token; `cancel_download` already emitted
                    // `model-download-cancelled`.
                    info!("HF download cancelled for: {}", model_id);
                    return Ok(false);
                }
                Err(hf_hub::api::tokio::ApiError::Cancelled) => {
                    let err = anyhow::anyhow!(
                        "transfer stalled: no progress for {}s",
                        DOWNLOAD_STALL_TIMEOUT.as_secs()
                    );
                    // A parallel attempt may be what wedged the network. Give
                    // the connection pool a brief pause, then retry once using
                    // the known-compatible single-stream path. A sequential
                    // stall already cost DOWNLOAD_STALL_TIMEOUT, so further
                    // retries would likely just repeat it — use the mirror.
                    if stream_count == 1 || attempt >= ATTEMPT_STREAMS.len() {
                        break Err(err);
                    }
                    let delay = Duration::from_secs(1_u64 << attempt);
                    warn!(
                        "HF download attempt {}/{} stalled for {} using {} concurrent stream(s); retrying with {} stream(s) in {}s",
                        attempt,
                        ATTEMPT_STREAMS.len(),
                        model_id,
                        stream_count,
                        ATTEMPT_STREAMS[attempt],
                        delay.as_secs()
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = cancel_token.cancelled() => {
                            info!("HF download cancelled for: {}", model_id);
                            return Ok(false);
                        }
                    }
                    attempt += 1;
                }
                Err(e) => {
                    // {:?} keeps the error source chain (reset vs TLS vs timeout);
                    // Display truncates it to "error sending request".
                    let err = anyhow::anyhow!("{:?}", e);
                    if attempt >= ATTEMPT_STREAMS.len() {
                        break Err(err);
                    }
                    let delay = Duration::from_secs(1_u64 << attempt);
                    warn!(
                        "HF download attempt {}/{} failed for {} using {} concurrent stream(s): {}; retrying with {} stream(s) in {}s",
                        attempt,
                        ATTEMPT_STREAMS.len(),
                        model_id,
                        stream_count,
                        err,
                        ATTEMPT_STREAMS[attempt],
                        delay.as_secs()
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = cancel_token.cancelled() => {
                            info!("HF download cancelled for: {}", model_id);
                            return Ok(false);
                        }
                    }
                    attempt += 1;
                }
            }
        };

        let path = match hf_outcome {
            Ok(path) => path,
            Err(hf_error) => {
                // `attempt`, not the schedule length: a sequential stall breaks out early.
                error!(
                    "HF download failed for {} after {} attempt(s): {:?}",
                    model_id, attempt, hf_error
                );
                // The mirrors were already tried first (see above).
                return Err(anyhow::anyhow!(
                    "Download failed from {} mirror(s) and from Hugging Face after {} attempt(s): {}",
                    transfer.mirrors.len(),
                    attempt,
                    hf_error
                ));
            }
        };
        // A mirror checks its file itself (`download_from_mirror`).
        self.check_hf_download(transfer, &path).await?;
        Ok(true)
    }

    /// Direct-HTTP download of a catalog model's file from a mirror into the
    /// models dir (HF-model resolution accepts that location too). Returns
    /// `Ok(true)` on completion, `Ok(false)` if cancelled (partial kept).
    async fn download_from_mirror(
        &self,
        progress: &ProgressTarget,
        filename: &str,
        mirror: &danywhere_core::catalog::MirrorFile,
        cancel_token: CancellationToken,
    ) -> Result<bool> {
        let model_path = self.models_dir.join(filename);
        let partial_path = self.models_dir.join(format!("{}.partial", filename));
        // DanyWhere: a file of a folder (the language identifier's) goes
        // into its folder of the models dir.
        fs::create_dir_all(model_path.parent().unwrap_or(&self.models_dir))?;

        if model_path.exists() {
            return Ok(true);
        }

        match self
            .download_http_resumable(
                progress,
                &mirror.url,
                &partial_path,
                Some(mirror.size_bytes),
                Some(&mirror.sha256),
                &cancel_token,
            )
            .await?
        {
            HttpDownloadOutcome::Cancelled => Ok(false),
            HttpDownloadOutcome::Completed => {
                fs::rename(&partial_path, &model_path)?;
                info!(
                    "Mirror download of {} completed and verified ({:?})",
                    filename, model_path
                );
                Ok(true)
            }
        }
    }

    pub async fn download_model(&self, model_id: &str) -> Result<()> {
        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        match &model_info.source {
            ModelSource::HuggingFace { repo_id, revision } => {
                self.download_hf_model(&model_info, repo_id.clone(), revision.clone())
                    .await
            }
            ModelSource::Local => Err(anyhow::anyhow!("No download source for model")),
        }
    }
}
