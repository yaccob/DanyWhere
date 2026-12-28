//! Loading the dictation's model and letting it go: one load at a time,
//! whichever engine takes the model (`recognition`), what the frontend and
//! the notices are told of it, and when a use has to load first.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use anyhow::Result;
use log::{debug, error, info, warn};

use super::{recognition, without_files, TranscriptionManager};
use crate::engine_types::LoadSpec;
use danywhere_core::events::{CoreEvent, ModelState, ModelStateKind};
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::Engine;
use danywhere_core::settings::ModelUnloadTimeout;
use danywhere_core::speech_failure::SpeechFailed;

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
    ///
    /// DanyWhere: the dictation under way doesn't load again for it, unless
    /// it loads at its end; its overlay's sign keeps what it holds
    /// (`dictation_holder`).
    pub fn reload_model_on_next_use(&self) {
        self.load_due_for_the_next();
        self.reload_model_on_next_use.store(true, Ordering::Release);
    }

    /// A change of "Hardware Acceleration" is the user's way of trying the
    /// GPU again: forget the speech helper's failures so far, with its rest,
    /// so the next load may use the GPU.
    pub fn retry_gpu(&self) {
        if let Some(recognition) = &self.host.recognition {
            recognition.engine().forget_failures();
        }
    }

    /// The engine gives up on a model when nothing is left to try (e.g. it
    /// fails on the CPU too). Keep the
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
            danywhere_core::model_choice::for_log(model_id),
            error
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
        self.load_begins();
        Some(LoadingGuard {
            is_loading: self.is_loading.clone(),
            loading_condvar: self.loading_condvar.clone(),
        })
    }

    /// Unload the model. Returns once the speech helper has let it go, which
    /// frees all of its memory (e.g. before its file is deleted).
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

    /// Unload the model without waiting for the speech helper to let it go,
    /// so it never blocks the caller (e.g. the event loop) behind a
    /// transcription in progress. The model reads as unloaded at once.
    pub fn request_unload(&self) {
        drop(self.begin_unload());
    }

    /// Every state change of an unload, done now on the caller's thread: a
    /// dictation started right after sees no model and loads it again, and
    /// its load is queued behind this unload, so the unload can never affect
    /// it. Only the helper's end is left to wait for.
    ///
    /// DanyWhere: the person asked for it (the tray, a model deleted, a run
    /// without a window that ends), so it goes on during a recording, whose
    /// preview then ends; an unload owed is made up for with it.
    pub(super) fn begin_unload(&self) -> recognition::LettingGo {
        let unloading = self.unload_dictation_model();
        self.tell_unloaded();
        self.unload_beside_unless(|| false, Self::now_ms());
        unloading
    }

    /// The state changes of the dictation's model's unload, done at once;
    /// only its helper's end is left to wait for. It tells nobody: whoever
    /// calls it under a lock first lets that go, then tells it
    /// ([`tell_unloaded_unless_loaded_again`](Self::tell_unloaded_unless_loaded_again)).
    #[must_use = "the unload is told, and the helper's end waited for"]
    pub(super) fn unload_dictation_model(&self) -> recognition::LettingGo {
        let unloading = self.let_go();
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }
        unloading
    }

    /// Tells an unload decided under the lock every load takes, once that
    /// lock is let go: whoever hears it looks at the model on this very
    /// thread (the tray, the overlay's sign: [`holder`](Self::holder)) and
    /// takes the lock itself. A load that began meanwhile tells its own
    /// state, which nothing about the unload comes after.
    pub(super) fn tell_unloaded_unless_loaded_again(&self) {
        let loading = *self
            .is_loading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !loading && !self.is_model_loaded() {
            self.tell_unloaded();
        }
    }

    /// Never under a lock: who hears it looks at the model on this thread.
    fn tell_unloaded(&self) {
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::Unloaded,
            model_id: None,
            model_name: None,
            error: None,
        }));
    }

    /// Unloads the model immediately if the setting is enabled and the model
    /// is loaded. Never waits for the helper to end, so it is safe on any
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
            // DanyWhere: not while a recording runs: another dictation's,
            // whose model and preview are in use (`unasked_unload`).
            self.unload_unasked();
        }
    }

    pub fn load_model(&self, model_id: &str) -> Result<()> {
        let load_start = std::time::Instant::now();
        debug!(
            "Starting to load model: {}",
            danywhere_core::model_choice::for_log(model_id)
        );
        self.note_load_failure(None);

        // Emit loading started event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::LoadingStarted,
            model_id: Some(model_id.to_string()),
            model_name: None,
            error: None,
        }));

        // DanyWhere: a model of the catalog the app doesn't offer, which a
        // profile chose for the server in an earlier run, is listed only
        // once asked for (`ModelManager::know_for_server`); while the
        // settings use a server, or the server offers it now, the load
        // lists it itself.
        let known = self.model_manager.get_model_info(model_id).or_else(|| {
            (danywhere_core::server_dictation::may_select_without_files(
                self.server_link(),
                model_id,
            ) || danywhere_core::server_dictation::keeps_selection_without_files(
                &self.stored_settings(),
                model_id,
            ))
            .then(|| self.model_manager.know_for_server(model_id))
            .flatten()
        });
        let model_info = match known {
            Some(model_info) => model_info,
            None => {
                let error_msg = format!(
                    "Model not found: {}",
                    danywhere_core::model_choice::model_of(model_id)
                );
                self.events.send(CoreEvent::ModelState(ModelState {
                    kind: ModelStateKind::LoadingFailed,
                    model_id: Some(model_id.to_string()),
                    model_name: None,
                    error: Some(error_msg.clone()),
                }));
                return Err(danywhere_core::speech_failure::ModelMissing::error(
                    error_msg,
                ));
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

        // DanyWhere: where the model doesn't run here, the server in use
        // alone may hold it (`danywhere_core::server_dictation`).
        let runs_here = self.model_runs_here(&model_info);
        let model_path = self
            .path_to_load(model_id, &model_info)
            .inspect_err(|error| {
                emit_loading_failed(&error.to_string());
                self.note_load_failure(error.downcast_ref::<SpeechFailed>().cloned());
            })?;

        // Clear the id before loading: if the new load fails, status should
        // read "no loaded model", not the model that is being replaced.
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }

        // The device is chosen at load time, so an accelerator change marked
        // for reload takes effect here.
        let spec = LoadSpec {
            path: model_path,
            cpu_only: self.helper_on_cpu(),
        };
        // DanyWhere: by the server that is set and offers the model, else by
        // this computer's speech helper (`recognition`).
        let (info, holder) = self
            .load_in_either(model_id, &model_info, spec.clone(), runs_here)
            .map_err(|e| {
                // The error already says that the model wasn't loaded.
                emit_loading_failed(&e.to_string());
                let error = without_files::engine_error_as_is(e);
                self.note_load_failure(error.downcast_ref::<SpeechFailed>().cloned());
                error
            })?;
        #[cfg(test)]
        self.after_load_turn();
        let caps = &info.capabilities;
        // What it runs on may differ from the request (e.g. the CPU after a
        // failure of the GPU); log what loaded.
        info!(
            "Loaded the speech model '{}' in {} (requested the CPU alone: {}, backend '{}', \
             device '{}', supports_streaming={}, supports_translate={}, \
             supports_language_detect={})",
            danywhere_core::model_choice::for_log(model_id),
            holder_name(holder),
            spec.cpu_only,
            info.backend,
            info.device,
            caps.supports_streaming,
            caps.supports_translate,
            caps.supports_language_detect
        );

        // The current model's id was set in the load's turn
        // (`load_in_either`), where the look that the server is reached
        // again finds it.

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
            danywhere_core::model_choice::for_log(model_id),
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
        // DanyWhere: the start of a use (a dictation's, a file job's) counts
        // as use, under the lock the idle watcher decides under
        // (`unload_if_idle`): an unloading only decided is called off.
        self.touch_activity();
        if *is_loading {
            return false;
        }
        self.take_as_here(model);

        // DanyWhere: a model the CPU runs while the speech helper rests on
        // the GPU or is prepared for it there goes to the GPU after that, and
        // one the helper holds where it rests now goes to the CPU
        // (`recognition`).
        if !self.job_active() {
            if self.helper_is_due() {
                info!("The speech helper is ready on the GPU: the model is loaded there");
                self.reload_model_on_next_use();
            } else if self.helper_rests_where_it_holds() {
                info!("The speech helper hung on the GPU: the model is loaded on the CPU");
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
        // DanyWhere: a load that can go nowhere (the model doesn't run here,
        // and the server in use doesn't take the model now) isn't started; the
        // start says why, and the dictation's end
        // (`danywhere_core::server_dictation`).
        if self.load_goes_nowhere(&wanted) {
            info!(
                "Not loading the model '{}': it doesn't run here, and the server can't take it now",
                danywhere_core::model_choice::for_log(&wanted)
            );
            return false;
        }

        *is_loading = true;
        self.load_begins();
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
                error!(
                    "Failed to load model {}: {}",
                    danywhere_core::model_choice::for_log(&wanted),
                    e
                );
                // DanyWhere: a server that didn't take a model that doesn't
                // run here is said by the dictation's end, with why.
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
        self.wait_for_load();
        self.initiate_model_load(model, raise_notice);
    }

    /// Ends when a model next loads.
    pub fn model_load_notice(
        &self,
        model_id: &str,
        error: &anyhow::Error,
        source: NoticeSource,
    ) -> Notice {
        // DanyWhere: a failure the person can be told about in their own
        // words comes as its id (`speech_failure`).
        let detail = match (
            error.downcast_ref::<SpeechFailed>(),
            self.model_manager.get_model_info(model_id),
        ) {
            (Some(failed), _) => failed.why.id().to_string(),
            (None, Some(model)) => format!("{}: {error}", model.name),
            (None, None) => error.to_string(),
        };
        // A model without files here, or one that went, is the person's.
        Notice::new(NoticeCode::ModelLoadFailed, source)
            .with_detail(detail)
            .with_origin(danywhere_core::speech_failure::notice_origin(error))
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
        // Owed to the overlay where it is still taken, decided in one step
        // with the hide that frees it.
        if self.host.surface.owe_overlay_notice(&notice) {
            // Said in the window and the menu now, and on the overlay once
            // that dictation lets it go.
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
        Engine::Sharplight => "the speech helper",
        // A DanyWhere server or a Sharplight server.
        Engine::Server => "a server",
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::manager;
    use super::*;
    use danywhere_core::notice_board::testing::NoticeCall;
    use danywhere_core::surface::testing::SurfaceCall;
    use std::sync::PoisonError;

    #[test]
    fn a_server_is_named_without_its_kind() {
        // The same engine runs pieces in a DanyWhere server and in a
        // Sharplight server.
        assert_eq!(holder_name(Engine::Server), "a server");
        assert_eq!(holder_name(Engine::Sharplight), "the speech helper");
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
                NoticeCall::RaiseWithoutOverlay(notice.clone())
            ]
        );
        // The overlay owes it a moment later.
        let owed: Vec<_> = fakes
            .surface
            .take()
            .into_iter()
            .filter(|call| matches!(call, SurfaceCall::OwedOverlayNotice(_)))
            .collect();
        assert_eq!(owed, vec![SurfaceCall::OwedOverlayNotice(notice)]);
        assert!(!manager.is_model_loaded());
    }
}
