use danywhere_core::history_clear::{ClearBatch, ClearCount, ClearRequest};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_keep::HistoryKeepFor;
use danywhere_core::history_versions::named::VersionName;
use danywhere_core::settings::RecordingStorageLimit;
use danywhere_storage::history::{HistoryManager, PaginatedHistory, RecordingStorageUsage};
use danywhere_storage::history_clear::clearings::Clearings;
use danywhere_storage::recordings_limit::RecordingsOverLimit;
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
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    // DanyWhere: it waits for a clearing's step, as an entry's other changes.
    super::history_view::change_entry(&history_manager, move |history| {
        danywhere_core::runtime::block_on(history.toggle_saved_status(id))
    })
    .await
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

/// DanyWhere: what the storage limit `limit` would delete now, for the
/// question before it is chosen; deletes nothing.
#[tauri::command]
#[specta::specta]
pub async fn count_recordings_over_limit(
    history_manager: State<'_, Arc<HistoryManager>>,
    limit: RecordingStorageLimit,
) -> Result<RecordingsOverLimit, String> {
    let history_manager = Arc::clone(&history_manager);
    danywhere_core::runtime::spawn_blocking(move || history_manager.count_over_limit(limit))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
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
        .apply_storage_limit()
        .map_err(|e| e.to_string())
}

/// DanyWhere: deletes entry `id`, as a clearing of it alone: hidden at once
/// everywhere, back with [`undo_history_clear`] for ten seconds, deleted for
/// good after them, at the quit or at the next start. `None`: it was gone.
#[tauri::command]
#[specta::specta]
pub async fn delete_history_entry(
    clearings: State<'_, Arc<Clearings>>,
    id: i64,
) -> Result<Option<ClearBatch>, String> {
    let clearings = Arc::clone(&clearings);
    danywhere_core::runtime::spawn_blocking(move || clearings.delete_entry(id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// DanyWhere: what a clearing of History would take now, for the question
/// before it: the entries in its scope, those of them with ★, and the
/// newest, which the clearing is then held to (`history_clear`).
#[tauri::command]
#[specta::specta]
pub async fn count_history_to_clear(
    history_manager: State<'_, Arc<HistoryManager>>,
    request: ClearRequest,
) -> Result<ClearCount, String> {
    let history_manager = Arc::clone(&history_manager);
    danywhere_core::runtime::spawn_blocking(move || history_manager.count_to_clear(&request))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// DanyWhere: clears History as `request` says: hidden at once everywhere,
/// back with [`undo_history_clear`] for ten seconds, deleted for good after
/// them, at the quit or at the next start. `None`: it took nothing.
#[tauri::command]
#[specta::specta]
pub async fn clear_history(
    clearings: State<'_, Arc<Clearings>>,
    request: ClearRequest,
) -> Result<Option<ClearBatch>, String> {
    let clearings = Arc::clone(&clearings);
    danywhere_core::runtime::spawn_blocking(move || clearings.clear(&request))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// DanyWhere: takes the clearing `batch` back while it can; how many
/// entries came back (0 once its ten seconds are over).
#[tauri::command]
#[specta::specta]
pub async fn undo_history_clear(
    clearings: State<'_, Arc<Clearings>>,
    batch: i64,
) -> Result<u32, String> {
    let clearings = Arc::clone(&clearings);
    danywhere_core::runtime::spawn_blocking(move || clearings.undo(batch))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// DanyWhere: what keeping entries for `keep` would delete now, for the
/// question before it is chosen (entries with ★ stay and are counted apart).
#[tauri::command]
#[specta::specta]
pub async fn count_history_beyond(
    history_manager: State<'_, Arc<HistoryManager>>,
    keep: HistoryKeepFor,
) -> Result<ClearCount, String> {
    let history_manager = Arc::clone(&history_manager);
    danywhere_core::runtime::spawn_blocking(move || history_manager.count_beyond(keep))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// DanyWhere: how long History keeps its entries, stored and applied right
/// away; how many entries it deleted now.
#[tauri::command]
#[specta::specta]
pub async fn change_history_keep_for_setting(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    keep: HistoryKeepFor,
) -> Result<u32, String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.history_keep_for = keep;
        Ok(())
    })?;
    let history_manager = Arc::clone(&history_manager);
    let deleted =
        danywhere_core::runtime::spawn_blocking(move || history_manager.apply_age_limit())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
    Ok(u32::try_from(deleted).unwrap_or(u32::MAX))
}

/// Queues the entry to be transcribed or post-processed again, as `mode`
/// says. DanyWhere: `version` is the version a post-processing starts from,
/// as the window showed it (`history_versions::named`; `None`: the top);
/// nothing is sent when it is gone by the job's turn. Its result, like a new
/// transcription's, goes on top (`history_versions`). `prompt_ids`:
/// post-process with exactly those prompts of the library, in that order;
/// `None`: the profile's active ones (`prompt_library`). `use_spoken_instruction`: post-process with the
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
    version: Option<VersionName>,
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

/// DanyWhere: queues the entry to be post-processed again, `version` as the
/// window showed it (`None`: the top), as a dictation into its application would be
/// today: with the profile that application has, which History's menu named
/// `profile_id` (`entry_app_profile`). The result goes on top; nothing is
/// sent when that profile or that version is gone by then. Its progress and outcome arrive
/// as `TranscriptionJob` events.
#[tauri::command]
#[specta::specta]
pub fn post_process_history_entry_in_app_profile(
    app: AppHandle,
    jobs: State<'_, Arc<TranscriptionJobManager>>,
    id: i64,
    version: Option<VersionName>,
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

/// DanyWhere: the background jobs of History's entries that wait or run
/// now, for a window that opens while they do; what follows comes as
/// `TranscriptionJob`.
#[tauri::command]
#[specta::specta]
pub fn get_transcription_jobs(
    jobs: State<'_, Arc<TranscriptionJobManager>>,
) -> Vec<crate::app_events::TranscriptionJob> {
    jobs.under_way()
        .into_iter()
        .map(|(entry_id, status)| crate::app_events::TranscriptionJob { entry_id, status })
        .collect()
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

#[cfg(test)]
mod tests {
    use danywhere_core::history_versions::VersionStep;
    use specta_typescript::{BigIntExportBehavior, Typescript};

    /// A step holds the step it took the place of
    /// (`VersionStep::replaced`). The exporter's check never comes to an
    /// end in a type that holds itself as an `Option`, so that a debug
    /// build couldn't start.
    #[test]
    fn the_type_of_a_step_that_holds_a_step_can_be_exported() {
        let typescript = Typescript::default().bigint(BigIntExportBehavior::Number);
        let shown = specta_typescript::export::<VersionStep>(&typescript).unwrap();
        assert!(shown.contains("replaced?: VersionStep }"), "{shown}");
    }
}
