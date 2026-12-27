use crate::app_events::EventSinkExt;
use crate::app_ports::AppSide;
use crate::server_model_choice::ChosenBy;
use crate::settings_store::{get_settings, update_settings, AppSettingsFile};
use danywhere_core::events::{CoreEvent, DownloadEvent, ModelState, ModelStateKind};
use danywhere_core::model_choice;
use danywhere_core::model_note::NotedModel;
use danywhere_core::model_removal;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::notices;
use danywhere_core::notices::NoticeSource;
use danywhere_core::server_model_choice::{put_back, put_in_use};
use danywhere_core::settings::ModelUnloadTimeout;
use danywhere_core::speech_here::{self, SpeechHere};
use danywhere_transcription::model::{
    DroppedModel, ModelManager, RetiredModel, LANGUAGE_DETECTOR_ID,
};
use danywhere_transcription::transcription::TranscriptionManager;
use log::error;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
#[specta::specta]
pub async fn get_available_models(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<Vec<ModelInfo>, String> {
    Ok(model_manager.get_available_models())
}

#[tauri::command]
#[specta::specta]
pub async fn get_model_info(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<Option<ModelInfo>, String> {
    Ok(model_manager.get_model_info(&model_id))
}

/// Re-scan local sources (custom models dir + shared HF cache) for models added
/// since launch
#[tauri::command]
#[specta::specta]
pub async fn rescan_local_models(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    let mm = model_manager.inner().clone();
    tokio::task::spawn_blocking(move || mm.rescan_local_models())
        .await
        .map_err(|e| format!("rescan task panicked: {e}"))?
        .map_err(|e| e.to_string())
}

/// DanyWhere: whether speech models run on this computer, and if not, why
/// (`danywhere_core::speech_here`, the user's 172 a): an Intel Mac or an
/// x86_64 processor without AVX2 dictates on a server.
#[tauri::command]
#[specta::specta]
pub fn get_speech_here() -> SpeechHere {
    crate::local_llm::engine::speech_here()
}

/// The package this computer should run, where DanyWhere runs in the one
/// for another processor (`danywhere_core::package_fit`); `None` where it
/// fits or the system doesn't say.
#[tauri::command]
#[specta::specta]
pub fn get_right_package() -> Option<danywhere_core::package_fit::RightPackage> {
    crate::app_ports::package_fit::right_package()
}

#[tauri::command]
#[specta::specta]
pub async fn download_model(
    app_handle: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<(), String> {
    // DanyWhere (172 a): no speech model downloads where none runs.
    let result = match speech_here::download_refused(crate::local_llm::engine::speech_here()) {
        Some(refusal) => Err(refusal.to_string()),
        None => model_manager
            .download_model(&model_id)
            .await
            .map_err(|e| e.to_string()),
    };

    if let Err(ref error) = result {
        // Log as well as emit: failed downloads have historically been
        // undiagnosable because logs showed nothing (#1579).
        error!("Model download failed for {}: {}", model_id, error);
        app_handle.send(CoreEvent::Download(DownloadEvent::Failed {
            model_id: model_id.clone(),
            error: error.clone(),
        }));
    } else if let Some(speech) = app_handle.try_state::<crate::app_managers::SpeechHelper>() {
        // DanyWhere: the helper is prepared for the new model now, so that
        // its first dictation finds the GPU ready.
        speech.nudge();
    }

    result
}

/// DanyWhere: what there is to say of the speech models on this computer whose
/// dictations take longer than usual or don't work
/// (`danywhere_core::model_note`), for the Models page.
#[tauri::command(async)]
#[specta::specta]
pub fn get_model_notes(
    app_handle: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Vec<NotedModel> {
    let Some(speech) = app_handle.try_state::<crate::app_managers::SpeechHelper>() else {
        return Vec::new();
    };
    crate::app_managers::model_notes(
        &speech,
        &model_manager,
        danywhere_transcription::speech_devices::helper_on_cpu(
            get_settings(&app_handle).transcribe_accelerator,
            danywhere_transcription::speech_devices::gpu_disabled_for_host(),
        ),
    )
}

/// Whether the language detector this computer asks for Auto is on disk
/// (`ModelManager::language_detector_ready`).
#[tauri::command]
#[specta::specta]
pub fn is_language_detector_downloaded(model_manager: State<'_, Arc<ModelManager>>) -> bool {
    model_manager.language_detector_ready()
}

/// How many bytes the language detector this computer fetches for Auto has
/// (`ModelManager::language_detector_size_bytes`); 0 where there is none to
/// fetch.
#[tauri::command]
#[specta::specta]
pub fn get_language_detector_size_bytes(model_manager: State<'_, Arc<ModelManager>>) -> u64 {
    model_manager.language_detector_size_bytes()
}

/// Download the language detector on its own. Progress, completion,
/// cancellation and failure use the model download events under
/// `LANGUAGE_DETECTOR_ID`.
#[tauri::command]
#[specta::specta]
pub async fn download_language_detector(
    app_handle: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    let result = model_manager
        .download_language_detector()
        .await
        .map_err(|e| e.to_string());
    if let Err(ref error) = result {
        error!("Language detector download failed: {}", error);
        app_handle.send(CoreEvent::Download(DownloadEvent::Failed {
            model_id: LANGUAGE_DETECTOR_ID.to_string(),
            error: error.clone(),
        }));
    }
    result
}

#[tauri::command]
#[specta::specta]
pub fn get_retired_models(model_manager: State<'_, Arc<ModelManager>>) -> Vec<RetiredModel> {
    model_manager.get_retired_models()
}

#[tauri::command]
#[specta::specta]
pub async fn delete_retired_model(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<(), String> {
    model_manager.delete_retired_model(&model_id).map_err(|e| {
        error!("Retired model delete failed for {}: {}", model_id, e);
        e.to_string()
    })
}

/// DanyWhere: the files in the models folder DanyWhere doesn't run any more
/// (the user's 173 a), for the Models page.
#[tauri::command]
#[specta::specta]
pub fn get_dropped_models(model_manager: State<'_, Arc<ModelManager>>) -> Vec<DroppedModel> {
    model_manager.get_dropped_models()
}

/// DanyWhere: deletes the file of a model DanyWhere doesn't run any more.
#[tauri::command]
#[specta::specta]
pub async fn delete_dropped_model(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<(), String> {
    model_manager.delete_dropped_model(&model_id).map_err(|e| {
        error!("Dropped model delete failed for {}: {}", model_id, e);
        e.to_string()
    })
}

/// DanyWhere: tells the user, once at the start, which speech models chosen
/// in the settings DanyWhere doesn't run any more (the user's 173 a); their
/// choice was given up as one whose files are gone.
pub fn report_dropped_choices(app: &AppHandle) {
    let Some(models) = app.try_state::<Arc<ModelManager>>() else {
        return;
    };
    let names = models.take_dropped_choices();
    if let Some(notice) = danywhere_core::model_families::dropped_choice_notice(&names) {
        notices::raise_without_overlay(&AppSide::of(app), notice);
    }
}

/// The transcription side of deleting a model ([`model_removal::ModelRemoval`]).
struct Removal {
    models: Arc<ModelManager>,
    transcription: Arc<TranscriptionManager>,
}

impl model_removal::ModelRemoval for Removal {
    fn ensure_unlocked(&self) -> Result<(), String> {
        self.transcription.ensure_model_unlocked()
    }

    fn unload(&self) -> Result<(), String> {
        self.transcription
            .unload_model()
            .map_err(|e| format!("Failed to unload model: {}", e))
    }

    fn delete(&self, model_id: &str) -> Result<(), String> {
        self.models.delete_model(model_id).map_err(|e| {
            // The UI only shows a generic failure message, so the cause has to be logged.
            error!("Model delete failed for {}: {}", model_id, e);
            e.to_string()
        })
    }

    fn server_link(&self) -> Option<&dyn danywhere_core::speech_server::ServerLink> {
        self.transcription.server_link()
    }
}

#[tauri::command]
#[specta::specta]
pub async fn delete_model(
    app_handle: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
    transcription_manager: State<'_, Arc<TranscriptionManager>>,
    model_id: String,
) -> Result<(), String> {
    let removal = Removal {
        models: Arc::clone(&model_manager),
        transcription: Arc::clone(&transcription_manager),
    };
    // Unloading waits for the worker to exit (behind any transcription in
    // progress) before the file is deleted, so keep it off the async workers.
    danywhere_core::runtime::spawn_blocking(move || {
        model_removal::delete_model(&AppSettingsFile(&app_handle), &removal, &model_id)
    })
    .await
    .map_err(|e| format!("Failed to delete model: {}", e))?
}

/// DanyWhere: who dictates with speech model `model_id` (the defaults and
/// the profiles with it as their own), so that deleting it can name them,
/// and whether the server in use keeps the choice.
#[tauri::command]
#[specta::specta]
pub fn speech_model_users(
    app: AppHandle,
    transcription_manager: State<'_, Arc<TranscriptionManager>>,
    model_id: String,
) -> model_removal::ModelUsers {
    model_removal::speech_model_users(
        &get_settings(&app),
        transcription_manager.server_link(),
        &model_id,
    )
}

/// DanyWhere: deletes the speech models `ids` the way the model list's
/// delete does (`model_removal::delete_model`), one after the other; a model
/// that can't be deleted is logged and the others still go. Blocks while a
/// model unloads. Returns how many were deleted.
pub fn remove_models(app: &AppHandle, ids: &[String]) -> usize {
    let removal = Removal {
        models: Arc::clone(app.state::<Arc<ModelManager>>().inner()),
        transcription: Arc::clone(app.state::<Arc<TranscriptionManager>>().inner()),
    };
    ids.iter()
        .filter(
            |id| match model_removal::delete_model(&AppSettingsFile(app), &removal, id) {
                Ok(()) => {
                    log::info!(
                        "Deleted the speech model '{id}': the person dictates on the server now"
                    );
                    true
                }
                Err(error) => {
                    log::warn!("Cannot delete the speech model '{id}': {error}");
                    false
                }
            },
        )
        .count()
}

/// Shared logic for switching the active model, used by both the Tauri command
/// and the tray menu handler.
///
/// Validates the model, updates the persisted setting, and loads the model
/// unless the unload timeout is set to "Immediately" (in which case the model
/// will be loaded on-demand during the next transcription).
///
/// DanyWhere: who chose it (`by`) is stored in the same change as the model,
/// so that nothing asked while it loads takes a person's choice for nobody's
/// (`server_model_choice`).
pub fn switch_active_model(
    app: &AppHandle,
    model_id: &str,
    by: ChosenBy<'_>,
) -> Result<(), String> {
    let model_manager = app.state::<Arc<ModelManager>>();
    let transcription_manager = app.state::<Arc<TranscriptionManager>>();
    transcription_manager.ensure_model_unlocked()?;

    // DanyWhere: what the person takes names the place it runs in
    // (`model_choice`).
    let taken = match by {
        ChosenBy::Person => {
            let model = model_choice::model_of(model_id);
            let link = transcription_manager.server_link();
            let offered = danywhere_core::server_dictation::may_select_without_files(link, model);
            model_choice::taken(model_id, offered, transcription_manager.runs_here(model))
        }
        ChosenBy::App(_) | ChosenBy::Before => model_id.to_string(),
    };
    let model_id = taken.as_str();

    // Atomically claim the loading slot — prevents concurrent model loads
    // from tray double-clicks or overlapping commands. The guard resets the
    // flag on drop (including early returns, errors, and panics).
    let _loading_guard = transcription_manager
        .try_start_loading()
        .ok_or_else(|| "Model load already in progress".to_string())?;

    // Check if model exists and is available. DanyWhere: a model of the
    // catalog the app doesn't offer is listed for the server that offers it
    // now (Qwen3-ASR for Japanese), without files here.
    let model_info = model_manager
        .get_model_info(model_id)
        .or_else(|| {
            danywhere_core::server_dictation::may_select_without_files(
                transcription_manager.server_link(),
                model_id,
            )
            .then(|| model_manager.know_for_server(model_id))
            .flatten()
        })
        .ok_or_else(|| format!("Model not found: {}", model_choice::model_of(model_id)))?;

    // DanyWhere: a model without files here may be chosen while the server
    // in use offers it now, which then holds it alone (`server_dictation`).
    if !model_info.is_downloaded
        && !danywhere_core::server_dictation::may_select_without_files(
            transcription_manager.server_link(),
            model_id,
        )
    {
        return Err(format!(
            "Model not downloaded: {}",
            model_choice::model_of(model_id)
        ));
    }

    let settings = get_settings(app);
    let unload_timeout = settings.model_unload_timeout;

    // Persist the new selection early so the frontend sees the correct model
    // when it reacts to events emitted by load_model.
    let mut replaced = None;
    update_settings(app, |settings| {
        let stands = match by {
            ChosenBy::Person => true,
            ChosenBy::App(still) => still(settings),
            ChosenBy::Before => settings.selected_model == model_id,
        };
        if !stands {
            return Err("Another speech model was chosen meanwhile".to_string());
        }
        if !matches!(by, ChosenBy::Before) {
            let by_person = matches!(by, ChosenBy::Person);
            replaced = Some(put_in_use(settings, model_id, by_person));
        }
        Ok(())
    })?;

    // Skip eager loading if unload is set to "Immediately" — the model
    // will be loaded on-demand during the next transcription.
    if unload_timeout == ModelUnloadTimeout::Immediately {
        // Notify frontend — load_model won't be called so no events
        // would otherwise be emitted.
        app.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::SelectionChanged,
            model_id: Some(model_id.to_string()),
            model_name: Some(model_info.name.clone()),
            error: None,
        }));
        log::info!(
            "Model selection changed to {} (not loading — unload set to Immediately).",
            model_choice::for_log(model_id)
        );
        return Ok(());
    }

    // Load the model. On failure, revert the persisted selection.
    if let Err(e) = transcription_manager.load_model(model_id) {
        notices::raise(
            &AppSide::of(app),
            transcription_manager.model_load_notice(model_id, &e, NoticeSource::Model),
        );
        if let Some(replaced) = &replaced {
            update_settings(app, |settings| {
                put_back(settings, replaced);
                Ok(())
            })?;
        }
        return Err(e.to_string());
    }

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_active_model(
    app_handle: AppHandle,
    _model_manager: State<'_, Arc<ModelManager>>,
    _transcription_manager: State<'_, Arc<TranscriptionManager>>,
    model_id: String,
) -> Result<(), String> {
    switch_active_model(&app_handle, &model_id, ChosenBy::Person)
}

/// DanyWhere: chooses the speech model the Sharplight server in use writes
/// the person's languages with, where no choice of theirs can run now
/// (`danywhere_core::server_model_choice`): the chosen model's id, or `None`
/// where nothing was to choose. The onboarding asks it once the server lets
/// the person in; the app also asks on its own whenever the link changes.
#[tauri::command]
#[specta::specta]
pub async fn choose_server_model(app_handle: AppHandle) -> Result<Option<String>, String> {
    crate::server_model_choice::choose_now(&app_handle)
}

/// DanyWhere: dictates with the server's speech model `catalog_id` (an id of
/// the catalog, as the server's offer names it), whose files need not be on
/// this computer: the id the app knows it under, once it is chosen. The
/// page Server offers it, so that a person has a way to the server's models
/// besides the onboarding (finding 5 b of the sidecar's
/// qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md).
#[tauri::command]
#[specta::specta]
pub async fn use_server_model(app_handle: AppHandle, catalog_id: String) -> Result<String, String> {
    let model_id = danywhere_core::catalog::app_model_id(&catalog_id)
        .ok_or_else(|| format!("No model of the catalog: {catalog_id}"))?;
    switch_active_model(&app_handle, model_id, ChosenBy::Person)?;
    Ok(model_id.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_current_model(app_handle: AppHandle) -> Result<String, String> {
    let settings = get_settings(&app_handle);
    Ok(settings.selected_model)
}

#[tauri::command]
#[specta::specta]
pub async fn get_transcription_model_status(
    transcription_manager: State<'_, Arc<TranscriptionManager>>,
) -> Result<Option<String>, String> {
    Ok(transcription_manager.get_current_model())
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_download(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<(), String> {
    model_manager
        .cancel_download(&model_id)
        .map_err(|e| e.to_string())
}
