//! Loading the dictation's model and letting it go: one load at a time,
//! whichever engine takes the model (`recognition`), what the frontend and
//! the notices are told of it, and when a use has to load first.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use anyhow::Result;
use log::{debug, error, info, warn};

use super::acceleration::{transcribe_gpu_disabled_for_host, worker_load_target};
use super::{recognition, without_files, TranscriptionManager};
use crate::engine_types::LoadSpec;
use danywhere_core::events::{CoreEvent, ModelState, ModelStateKind};
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::Engine;
use danywhere_core::settings::ModelUnloadTimeout;

/// RAII guard that clears the `is_loading` flag and notifies waiters on drop.
/// Ensures the loading flag is always reset, even on early returns or panics.
pub struct LoadingGuard {
    is_loading: Arc<Mutex<bool>>,
    loading_condvar: Arc<Condvar>,
}

impl Drop for LoadingGuard {
    fn drop(&mut self) {
        // Recover from a poisoned mutex instead of panicking —
        // a panic inside Drop calls abort().
        let mut is_loading = match self.is_loading.lock() {
            Ok(g) => g,
            Err(e) => {
                warn!("Recovered poisoned is_loading mutex during LoadingGuard drop — a panic occurred earlier this session");
                e.into_inner()
            }
        };
        *is_loading = false;
        self.loading_condvar.notify_all();
    }
}

/// DanyWhere: runs `load` on a thread of its own and ends the load that
/// `loading` marks when it returns (review finding 25).
fn load_in_background(
    loading: LoadingGuard,
    load: impl FnOnce() + Send + 'static,
) -> thread::JoinHandle<()> {
    // The guard ends the load however `load` ends, a panic included;
    // cleared by hand after it, a panic left the flag set, and every
    // transcription waited for a load that never finished.
    thread::spawn(move || {
        let _loading = loading;
        load();
    })
}

impl TranscriptionManager {
    /// Accelerator changes should not disturb the current transcription. Mark
    /// the cached engine stale; the next model-use path reloads it with the
    /// latest settings.
    pub fn reload_model_on_next_use(&self) {
        self.reload_model_on_next_use.store(true, Ordering::Release);
    }

    /// An explicit transcribe.cpp accelerator or GPU device change is the
    /// user's way of trying the GPU again: forget every GPU failure so far,
    /// so the next load may use (and list) the GPU.
    pub fn retry_transcribe_gpu(&self, reason: &str) {
        self.engine.retry_gpu(reason);
        // DanyWhere: and the speech helper's, with its rest.
        if let Some(recognition) = &self.host.recognition {
            recognition.engine().forget_failures();
        }
    }

    /// The engine gives up on a model by itself when its worker can't be
    /// restarted (e.g. the file is gone, or it crashes on CPU too). Keep the
    /// loaded model id and the UI in step, so the next use loads the model
    /// again and reports why it can't.
    pub(super) fn forget_model_if_engine_dropped(&self, model_id: &str, error: &str) {
        if self.loaded_info().is_some() {
            return;
        }
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            if current_model.as_deref() != Some(model_id) {
                return;
            }
            *current_model = None;
        }
        warn!(
            "Transcription model '{}' is no longer loaded: {}",
            model_id, error
        );
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::Unloaded,
            model_id: None,
            model_name: None,
            error: Some(error.to_string()),
        }));
    }

    /// Atomically check whether a model load is in progress and, if not, mark
    /// one as starting. Returns a [`LoadingGuard`] whose [`Drop`] impl will
    /// clear the flag and wake waiters. Returns `None` if a load is already in
    /// progress.
    pub fn try_start_loading(&self) -> Option<LoadingGuard> {
        let mut is_loading = self.is_loading.lock().unwrap();
        if *is_loading {
            return None;
        }
        *is_loading = true;
        Some(LoadingGuard {
            is_loading: self.is_loading.clone(),
            loading_condvar: self.loading_condvar.clone(),
        })
    }

    /// Unload the model. Returns once the transcribe-cpp worker has exited,
    /// which frees all of its memory (e.g. before its file is deleted).
    pub fn unload_model(&self) -> Result<()> {
        let unload_start = std::time::Instant::now();
        debug!("Starting to unload model");
        self.begin_unload().wait();
        debug!(
            "Model unloaded manually (took {}ms)",
            unload_start.elapsed().as_millis()
        );
        Ok(())
    }

    /// Unload the model without waiting for the transcribe-cpp worker to
    /// exit, so it never blocks the caller (e.g. the event loop) behind a
    /// transcription in progress. The model reads as unloaded at once.
    pub fn request_unload(&self) {
        drop(self.begin_unload());
    }

    /// Every state change of an unload, done now on the caller's thread: a
    /// dictation started right after sees no model and loads it again, and
    /// its load is queued behind this unload, so the unload can never affect
    /// it. Only the worker's exit is left to wait for.
    fn begin_unload(&self) -> recognition::LettingGo {
        // DanyWhere: the worker and, where it holds the model, Sharplight.
        let unloading = self.let_go();
        if let Some(identifier) = &self.host.language {
            identifier.unload();
        }
        // DanyWhere: the preview's model goes with the dictation's: after
        // the same time without use, at once after a dictation, or by hand
        // (`live_preview`).
        if let Some(preview) = &self.host.preview {
            preview.unload();
        }
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }

        // Emit unloaded event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::Unloaded,
            model_id: None,
            model_name: None,
            error: None,
        }));
        unloading
    }

    /// Unloads the model immediately if the setting is enabled and the model
    /// is loaded. Never waits for the worker to exit, so it is safe on any
    /// thread, including the event loop.
    pub fn maybe_unload_immediately(&self, context: &str) {
        // A file job keeps the model for its remaining chunks; it unloads
        // the model itself when it ends.
        if self.job_active() {
            return;
        }
        let settings = self.stored_settings();
        if settings.model_unload_timeout == ModelUnloadTimeout::Immediately
            && self.is_model_loaded()
        {
            info!("Immediately unloading model after {}", context);
            self.request_unload();
        }
    }

    pub fn load_model(&self, model_id: &str) -> Result<()> {
        self.load_model_with_device(model_id, None)
    }

    /// Like [`load_model`](Self::load_model), but lets a caller hard-select the
    /// compute device for this one load by its transcribe-cpp device
    /// registry index (the index shown by `--list-devices`). `None` keeps the
    /// persisted accelerator setting (which may be Auto). Only affects
    /// transcribe-cpp (whisper-family) models; the selection is not persisted.
    pub fn load_model_with_device(
        &self,
        model_id: &str,
        device_index: Option<usize>,
    ) -> Result<()> {
        let load_start = std::time::Instant::now();
        debug!("Starting to load model: {}", model_id);

        // Emit loading started event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::LoadingStarted,
            model_id: Some(model_id.to_string()),
            model_name: None,
            error: None,
        }));

        let model_info = match self.model_manager.get_model_info(model_id) {
            Some(model_info) => model_info,
            None => {
                let error_msg = format!("Model not found: {}", model_id);
                self.events.send(CoreEvent::ModelState(ModelState {
                    kind: ModelStateKind::LoadingFailed,
                    model_id: Some(model_id.to_string()),
                    model_name: None,
                    error: Some(error_msg.clone()),
                }));
                return Err(anyhow::anyhow!(error_msg));
            }
        };

        // Every failure after loading starts must emit a terminal event so the
        // frontend can never remain in its loading state.
        let emit_loading_failed = |error_msg: &str| {
            self.events.send(CoreEvent::ModelState(ModelState {
                kind: ModelStateKind::LoadingFailed,
                model_id: Some(model_id.to_string()),
                model_name: Some(model_info.name.clone()),
                error: Some(error_msg.to_string()),
            }));
        };

        // DanyWhere: without files here, the server in use alone may hold
        // the model (`danywhere_core::server_dictation`).
        let files_here = model_info.is_downloaded;
        let model_path = self
            .path_to_load(model_id, &model_info)
            .inspect_err(|error| emit_loading_failed(&error.to_string()))?;

        // Clear the id before loading: if the new load fails, status should
        // read "no loaded model", not the model the worker is replacing.
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }

        // The backend is chosen at load time. With an explicit
        // `device_index` (the --device-index flag) hard-select that
        // registered device; otherwise re-read the persisted
        // accelerator preference (so an accelerator change marked for
        // reload takes effect here). The worker resolves the selector
        // to a device handle, and rejects an index that isn't a
        // loadable device (a host without GPU access lists none).
        let (backend, device) = worker_load_target(
            &self.stored_settings(),
            device_index,
            transcribe_gpu_disabled_for_host(),
        );
        let requested_device = format!("{:?}", device);
        // DanyWhere: in Sharplight where the core's rule says so
        // (`recognition`), else, and whenever that fails, in the worker.
        let (info, holder) = self
            .load_in_either(
                model_id,
                &model_info,
                LoadSpec {
                    path: model_path.clone(),
                    backend,
                    device,
                },
                device_index.is_some(),
                files_here,
            )
            .map_err(|e| {
                // The worker's error already says it failed to load.
                let error_msg = e.to_string();
                emit_loading_failed(&error_msg);
                without_files::engine_error_as_is(e)
            })?;
        // Reconcile the registry's advertised capabilities with the
        // loaded model's real ones (GGUF metadata) so badges/gating
        // reflect runtime truth, not the pre-download probe. The
        // load-completed event below triggers the frontend refresh.
        // DanyWhere: only the worker reads them from the file; what
        // Sharplight holds is described from the registry itself.
        let caps = &info.capabilities;
        if holder == Engine::Worker {
            self.model_manager.set_runtime_capabilities(
                model_id,
                caps.supports_streaming,
                caps.supports_translate,
                caps.supports_language_detect,
                caps.languages.clone(),
                info.supports_vocabulary,
            );
        }
        // The bound backend may differ from the request (e.g. CPU
        // fallback under Auto or after a GPU crash); log what loaded.
        info!(
            "Loaded transcribe-cpp model '{}' in {} (requested {:?}, requested device {}, \
             bound backend '{}', bound device '{}', supports_streaming={}, \
             supports_translate={}, supports_language_detect={})",
            model_id,
            holder_name(holder),
            backend,
            requested_device,
            info.backend,
            info.device,
            caps.supports_streaming,
            caps.supports_translate,
            caps.supports_language_detect
        );

        // Update the current model ID
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = Some(model_id.to_string());
        }

        // Reset idle timer so the watcher doesn't immediately unload a just-loaded model
        self.touch_activity();

        // Emit loading completed event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::LoadingCompleted,
            model_id: Some(model_id.to_string()),
            model_name: Some(model_info.name.clone()),
            error: None,
        }));
        // Only this code: the source's other notices aren't about the model.
        for source in [NoticeSource::Dictation, NoticeSource::Model] {
            for code in [
                NoticeCode::ModelLoadFailed,
                NoticeCode::NoModelSelected,
                NoticeCode::ServerNeededForDictation,
            ] {
                self.host.notices.clear_matching(source, Some(code));
            }
        }

        let load_duration = load_start.elapsed();
        debug!(
            "Successfully loaded transcription model: {} (took {}ms)",
            model_id,
            load_duration.as_millis()
        );
        Ok(())
    }

    /// Starts loading the model in the background unless it's loaded or
    /// loading, and returns whether it did. Only a dictation sets
    /// `raise_notice`: file jobs and Settings report their own failures.
    ///
    /// DanyWhere: `model` is the one the work wants: a dictation's
    /// profile's, a redo's target's, the stored one for a file job; another
    /// loaded model is replaced by it (see [`needs_model_load`]).
    pub fn initiate_model_load(&self, model: &str, raise_notice: bool) -> bool {
        let mut is_loading = self.is_loading.lock().unwrap();
        if *is_loading {
            return false;
        }

        // DanyWhere: a model that fell back while the speech helper rested
        // goes back to it once the rest is over, and one the helper holds
        // where it rests now goes elsewhere (`recognition`).
        if !self.job_active() {
            if self.helper_is_due() {
                info!("The speech helper's rest is over: the model is loaded there again");
                self.reload_model_on_next_use();
            } else if self.helper_rests_where_it_holds() {
                info!("The speech helper hung where it holds the model: it is loaded elsewhere");
                self.reload_model_on_next_use();
            }
        }
        let reload_pending = self.reload_model_on_next_use.load(Ordering::Acquire);
        let wanted = model.to_string();
        if !needs_model_load(
            &wanted,
            self.get_current_model().as_deref(),
            self.is_model_loaded(),
            reload_pending,
            self.job_active(),
        ) {
            return false;
        }
        // DanyWhere: a load that can go nowhere (no files here, and the
        // server in use doesn't take the model now) isn't started; the
        // start says why, and the dictation's end
        // (`danywhere_core::server_dictation`).
        if self.load_goes_nowhere(&wanted) {
            info!(
                "Not loading the model '{wanted}': no files here, and the server can't take it now"
            );
            return false;
        }

        *is_loading = true;
        let loading = LoadingGuard {
            is_loading: self.is_loading.clone(),
            loading_condvar: self.loading_condvar.clone(),
        };
        let self_clone = self.clone();
        load_in_background(loading, move || {
            if reload_pending {
                self_clone
                    .reload_model_on_next_use
                    .store(false, Ordering::Release);
            }
            if let Err(e) = self_clone.load_model(&wanted) {
                error!("Failed to load model {}: {}", wanted, e);
                // DanyWhere: a server that didn't take a model without files
                // here is said by the dictation's end, with why.
                let server_needed = e
                    .downcast_ref::<danywhere_core::server_dictation::ServerNeededForModel>()
                    .is_some();
                if raise_notice && !server_needed {
                    self_clone.raise_model_load_failed(&wanted, &e);
                }
            }
        });
        true
    }

    /// DanyWhere: [`initiate_model_load`](Self::initiate_model_load) of
    /// `model` after a load already under way, which may be of the model of
    /// the profile a recording started with, while another profile applies
    /// since it ended (`app_profiles::choose_at_end`) or a dictation is
    /// redone for another one (`profile_redo`). Returns once the load has
    /// started; a transcription waits for it.
    pub fn load_wanted_model_after_current(&self, model: &str, raise_notice: bool) {
        {
            let mut is_loading = self.is_loading.lock().unwrap();
            while *is_loading {
                is_loading = self.loading_condvar.wait(is_loading).unwrap();
            }
        }
        self.initiate_model_load(model, raise_notice);
    }

    /// Ends when a model next loads.
    pub fn model_load_notice(
        &self,
        model_id: &str,
        error: &anyhow::Error,
        source: NoticeSource,
    ) -> Notice {
        let detail = match self.model_manager.get_model_info(model_id) {
            Some(model) => format!("{}: {error}", model.name),
            None => error.to_string(),
        };
        Notice::new(NoticeCode::ModelLoadFailed, source).with_detail(detail)
    }

    pub fn raise_model_load_failed(&self, model_id: &str, error: &anyhow::Error) {
        let notice = self.model_load_notice(model_id, error, NoticeSource::Dictation);
        self.raise_dictation_notice(notice);
    }

    /// The selection is empty (its files were gone at startup), so there is
    /// nothing to load. Ends when a model next loads.
    pub fn raise_no_model_selected(&self) {
        self.raise_dictation_notice(Notice::new(
            NoticeCode::NoModelSelected,
            NoticeSource::Dictation,
        ));
    }

    fn raise_dictation_notice(&self, notice: Notice) {
        // A recording in progress keeps the overlay; its transcription fails
        // next and reports that itself.
        if self.host.surface.overlay_session_showing() {
            self.host.notices.raise_without_overlay(notice);
        } else {
            self.host.notices.raise(notice);
        }
    }
}

/// DanyWhere: whether the model `wanted` has to be loaded before it is used:
/// nothing is loaded, a reload is pending, or another model is loaded (a
/// dictation into an app whose profile has another model, or the first one
/// after it). A file job in progress (`job_active`) keeps the model it holds.
pub(crate) fn needs_model_load(
    wanted: &str,
    loaded: Option<&str>,
    engine_loaded: bool,
    reload_pending: bool,
    job_active: bool,
) -> bool {
    if reload_pending || !engine_loaded {
        return true;
    }
    if job_active {
        return false;
    }
    !wanted.is_empty() && loaded != Some(wanted)
}

/// Where a model is held, as the log names it.
fn holder_name(holder: Engine) -> &'static str {
    match holder {
        Engine::Worker => "the transcription worker",
        Engine::Sharplight => "Sharplight",
        // A DanyWhere server or a Sharplight server.
        Engine::Server => "a server",
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::manager;
    use super::*;
    use danywhere_core::notice_board::testing::NoticeCall;
    use std::sync::PoisonError;

    #[test]
    fn a_server_is_named_without_its_kind() {
        // The same engine runs pieces in a DanyWhere server and in a
        // Sharplight server.
        assert_eq!(holder_name(Engine::Server), "a server");
        assert_eq!(holder_name(Engine::Worker), "the transcription worker");
        assert_eq!(holder_name(Engine::Sharplight), "Sharplight");
    }

    #[test]
    fn a_load_that_panics_still_ends_the_load_so_no_transcription_waits_for_ever() {
        let is_loading = Arc::new(Mutex::new(true));
        let loading_condvar = Arc::new(Condvar::new());
        let loading = LoadingGuard {
            is_loading: Arc::clone(&is_loading),
            loading_condvar: Arc::clone(&loading_condvar),
        };
        let load = load_in_background(loading, || panic!("a model load that panics (test)"));
        assert!(load.join().is_err());
        let still_loading = *is_loading.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(!still_loading, "the load flag stays set after a panic");
    }

    #[test]
    fn a_load_that_returns_ends_the_load() {
        let is_loading = Arc::new(Mutex::new(true));
        let loading = LoadingGuard {
            is_loading: Arc::clone(&is_loading),
            loading_condvar: Arc::new(Condvar::new()),
        };
        load_in_background(loading, || {}).join().unwrap();
        assert!(!*is_loading.lock().unwrap());
    }

    #[test]
    fn loads_when_nothing_is_loaded_or_a_reload_is_pending() {
        assert!(needs_model_load("parakeet", None, false, false, false));
        assert!(needs_model_load(
            "parakeet",
            Some("parakeet"),
            true,
            true,
            false
        ));
        assert!(!needs_model_load(
            "parakeet",
            Some("parakeet"),
            true,
            false,
            false
        ));
    }

    #[test]
    fn replaces_another_loaded_model() {
        assert!(needs_model_load(
            "whisper",
            Some("parakeet"),
            true,
            false,
            false
        ));
        assert!(needs_model_load("whisper", None, true, false, false));
    }

    #[test]
    fn keeps_the_model_a_file_job_holds_and_an_empty_wish_changes_nothing() {
        assert!(!needs_model_load(
            "whisper",
            Some("parakeet"),
            true,
            false,
            true
        ));
        assert!(!needs_model_load("", Some("parakeet"), true, false, false));
    }

    #[test]
    fn a_model_notice_keeps_the_overlay_while_it_shows_a_dictation() {
        let data = tempfile::tempdir().unwrap();
        let (manager, fakes) = manager(data.path());
        let notice = Notice::new(NoticeCode::NoModelSelected, NoticeSource::Dictation);

        manager.raise_no_model_selected();
        fakes.surface.set_session_showing(true);
        manager.raise_no_model_selected();

        assert_eq!(
            fakes.notices.take(),
            vec![
                NoticeCall::Raise(notice.clone()),
                NoticeCall::RaiseWithoutOverlay(notice)
            ]
        );
        assert!(!manager.is_model_loaded());
    }
}
