use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::settings::RecordingStorageLimit;
use danywhere_storage::history::{HistoryManager, PaginatedHistory, RecordingStorageUsage};
use danywhere_transcription::transcription_jobs::{ReprocessMode, TranscriptionJobManager};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
#[specta::specta]
pub async fn get_history_entries(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    cursor: Option<i64>,
    limit: Option<usize>,
) -> Result<PaginatedHistory, String> {
    history_manager
        .get_history_entries(cursor, limit)
        .await
        .map_err(|e| e.to_string())
}

/// DanyWhere: the dictation between the end of its recording and its
/// History entry, for History's page when it opens; each change after that
/// comes as `DictationInProgressChanged`. `None`: none is in progress.
#[tauri::command]
#[specta::specta]
pub fn get_dictation_in_progress(
    board: State<'_, danywhere_core::dictation_flow::in_progress::InProgressBoard>,
) -> Option<danywhere_core::dictation_flow::in_progress::DictationInProgress> {
    board.current()
}

#[tauri::command]
#[specta::specta]
pub async fn toggle_history_entry_saved(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    history_manager
        .toggle_saved_status(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_audio_file_path(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    file_name: String,
) -> Result<String, String> {
    let path = history_manager.get_audio_file_path(&file_name);
    path.to_str()
        .ok_or_else(|| "Invalid file path".to_string())
        .map(|s| s.to_string())
}

/// A WAV of the recording for the history player: Opus recordings are
/// decoded into a short-lived copy, because the webview of older macOS
/// versions can't play Ogg Opus. A quiet recording's copy is raised to a
/// normal loudness; the recording stays as it was.
#[tauri::command]
#[specta::specta]
pub async fn get_recording_playback_path(
    history_manager: State<'_, Arc<HistoryManager>>,
    file_name: String,
) -> Result<String, String> {
    let history_manager = Arc::clone(&history_manager);
    let path = danywhere_core::runtime::spawn_blocking(move || {
        history_manager.playback_wav_path(&file_name)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    path.to_str()
        .ok_or_else(|| "Invalid file path".to_string())
        .map(|s| s.to_string())
}

/// What History's recordings take, for the storage setting.
#[tauri::command]
#[specta::specta]
pub async fn get_recording_storage_usage(
    history_manager: State<'_, Arc<HistoryManager>>,
) -> Result<RecordingStorageUsage, String> {
    history_manager.storage_usage().map_err(|e| e.to_string())
}

/// Set how much space recordings may take, and apply it right away.
#[tauri::command]
#[specta::specta]
pub async fn update_recording_storage_limit(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    limit: RecordingStorageLimit,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.recording_storage_limit = limit;
        Ok(())
    })?;

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn delete_history_entry(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
) -> Result<(), String> {
    jobs.cancel(id);
    history_manager
        .delete_entry(id)
        .await
        .map_err(|e| e.to_string())
}

/// Queues the entry to be transcribed again with the current model. Its
/// progress and outcome arrive as `TranscriptionJob` events.
#[tauri::command]
#[specta::specta]
pub fn retry_history_entry_transcription(
    app: AppHandle,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
) {
    // DanyWhere: a Sharplight server is asked first where its offer is old.
    crate::chosen_server::about_to_use(&app);
    jobs.retry(id);
}

/// Queues the entry to be transcribed or post-processed again, as `mode`
/// says. DanyWhere: `version` is the version a post-processing starts from
/// (`None`: the top); its result, like a new transcription's, goes on top
/// (`history_versions`). `prompt_ids`: post-process with exactly those
/// prompts of the library, in that order; `None`: the profile's active ones
/// (`prompt_library`). `use_spoken_instruction`: post-process with the
/// entry's spoken instruction, if it has one; false for the wand's "Without
/// the spoken instruction". `instruction`: one the user typed for this
/// post-processing, which runs instead of the entry's spoken one, with the
/// prompts as `prompt_ids` says; `None` or blank: none. Its progress and
/// outcome arrive as `TranscriptionJob` events.
#[tauri::command]
#[specta::specta]
// The `AppHandle` beside the frontend's seven arguments, which grouping would
// change in `src/bindings.ts`.
#[allow(clippy::too_many_arguments)]
pub fn reprocess_history_entry(
    app: AppHandle,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
    mode: ReprocessMode,
    version: Option<u32>,
    prompt_ids: Option<Vec<String>>,
    use_spoken_instruction: bool,
    instruction: Option<String>,
) {
    // DanyWhere: a Sharplight server is asked first where its offer is old.
    crate::chosen_server::about_to_use(&app);
    jobs.reprocess_with_prompts(
        id,
        mode,
        version,
        prompt_ids,
        use_spoken_instruction,
        instruction,
    );
}

/// DanyWhere: queues the entry to be post-processed again, version
/// `version` (`None`: the top), as a dictation into its application would be
/// today: with the profile that application has, which History's menu named
/// `profile_id` (`entry_app_profile`). The result goes on top; nothing is
/// sent when that profile is gone by then. Its progress and outcome arrive
/// as `TranscriptionJob` events.
#[tauri::command]
#[specta::specta]
pub fn post_process_history_entry_in_app_profile(
    app: AppHandle,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
    version: Option<u32>,
    profile_id: String,
) {
    // DanyWhere: a Sharplight server is asked first where its offer is old.
    crate::chosen_server::about_to_use(&app);
    jobs.post_process_in_app_profile(id, version, profile_id);
}

/// Stops the entry's background transcription: a queued one is dropped, a
/// running one stops after the chunk it is on. The entry keeps the text it
/// had before.
#[tauri::command]
#[specta::specta]
pub fn cancel_history_entry_transcription(jobs: State<'_, Arc<TranscriptionJobManager>>, id: i64) {
    jobs.cancel(id);
}

/// Adds an audio or video file to History and queues its transcription.
/// Fails without adding anything if the file has no audio Handy can read.
#[tauri::command]
#[specta::specta]
pub async fn transcribe_file(
    app: AppHandle,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    path: String,
) -> Result<HistoryEntry, String> {
    // DanyWhere: a Sharplight server is asked first where its offer is old.
    crate::chosen_server::about_to_use(&app);
    let jobs = Arc::clone(&jobs);
    danywhere_core::runtime::spawn_blocking(move || jobs.transcribe_file(PathBuf::from(path)))
        .await
        .map_err(|e| format!("Failed to read the file: {}", e))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn update_history_limit(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    limit: usize,
) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.history_limit = limit;
        Ok(())
    })?;

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn update_recording_retention_period(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    period: String,
) -> Result<(), String> {
    use danywhere_core::settings::RecordingRetentionPeriod;

    let retention_period = match period.as_str() {
        "never" => RecordingRetentionPeriod::Never,
        "preserve_limit" => RecordingRetentionPeriod::PreserveLimit,
        "days3" => RecordingRetentionPeriod::Days3,
        "weeks2" => RecordingRetentionPeriod::Weeks2,
        "months3" => RecordingRetentionPeriod::Months3,
        _ => return Err(format!("Invalid retention period: {}", period)),
    };

    crate::settings_store::update_settings(&app, |settings| {
        settings.recording_retention_period = retention_period;
        Ok(())
    })?;

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}
