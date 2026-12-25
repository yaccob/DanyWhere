//! Commands of the History window: box heights, an entry's versions, the
//! search, and the entries that go along as context. Each takes what it
//! needs from the app and calls the core function that does the work.

use std::sync::Arc;

use tauri::{AppHandle, State};

use crate::settings_store::update_settings;
use danywhere_core::dictation_context;
use danywhere_core::dictation_context::DictationContextSettings;
use danywhere_core::history_box;
use danywhere_core::history_box::HistoryBoxKind;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_places::assign::{ChosenPlace, EntryPlace, PlaceChange};
use danywhere_core::history_places::{ChosenApp, KnownApp, KnownWindow};
use danywhere_core::history_search::{HistorySearchQuery, KnownProfile};
use danywhere_core::history_versions::deleted::{DeletedVersion, VersionDeleted, VersionRestored};
use danywhere_core::history_versions::named::VersionName;
use danywhere_core::history_versions::SaveVersionMode;
use danywhere_storage::history::{HistoryManager, PaginatedHistory};

/// Sets the height a History text box of `kind` may grow to, in pixels;
/// `None` puts the kind back to its default.
#[tauri::command]
#[specta::specta]
pub fn change_history_box_height_setting(
    app: AppHandle,
    kind: HistoryBoxKind,
    height: Option<u32>,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        history_box::set_box_height(settings, kind, height);
        Ok(())
    })?;
    Ok(())
}

/// Runs `change` of an entry on a thread for blocking work: it waits for a
/// clearing's step under way, which may take seconds
/// (`danywhere_storage::history_clear`), and neither the main thread nor one
/// of the async runtime's ever does.
pub(super) async fn change_entry<T: Send + 'static>(
    history: &Arc<HistoryManager>,
    change: impl FnOnce(&HistoryManager) -> anyhow::Result<T> + Send + 'static,
) -> std::result::Result<T, String> {
    let history = Arc::clone(history);
    danywhere_core::runtime::spawn_blocking(move || change(&history))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Saves the user's `text`, an edit of version `base` of the entry as the
/// window showed it (`history_versions::named`): `replace` changes the top
/// version (only the top), `new` puts a new version on top, also where
/// `base` is gone. Errors: `blank`, `not_top` (replacing a version below
/// the top), `no_such_version` (replacing one that is gone), or the
/// database's message.
#[tauri::command]
#[specta::specta]
pub async fn save_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    base: VersionName,
    text: String,
    mode: SaveVersionMode,
) -> std::result::Result<HistoryEntry, String> {
    change_entry(&history, move |history| {
        history.save_version(id, base, &text, mode)
    })
    .await
}

/// Deletes `version` of the entry as the window showed it, without asking:
/// any version, the transcription too. What the answer calls `deleted` is all
/// [`restore_history_version`] needs to take it back; `earlier` is that of
/// the version of this entry deleted last before it that can still come
/// back. Errors: `last_version` (the only one), `no_such_version` (it is
/// gone), or the database's message.
#[tauri::command]
#[specta::specta]
pub async fn delete_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    version: VersionName,
    earlier: Option<DeletedVersion>,
) -> std::result::Result<VersionDeleted, String> {
    change_entry(&history, move |history| {
        history.delete_version(id, version, earlier.as_ref())
    })
    .await
}

/// Takes the deletion of a version back: it is where it was, with all it
/// had, and what came since stays. `latest`: the version of this entry
/// deleted last that can still come back, this one included. The answer
/// names its place; `None`: the entry is gone. Errors: the database's
/// message.
#[tauri::command]
#[specta::specta]
pub async fn restore_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    deleted: DeletedVersion,
    latest: Option<DeletedVersion>,
) -> std::result::Result<Option<VersionRestored>, String> {
    change_entry(&history, move |history| {
        history.restore_version(id, &deleted, latest.as_ref())
    })
    .await
}

/// Moves version `from` of the entry to the place version `to` has, both as
/// the window showed them; the top one is the entry's result. Errors:
/// `no_such_version` (either is gone), or the database's message.
#[tauri::command]
#[specta::specta]
pub async fn move_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    from: VersionName,
    to: VersionName,
) -> std::result::Result<HistoryEntry, String> {
    change_entry(&history, move |history| history.move_version(id, from, to)).await
}

/// Saves the settings for context from earlier dictations. Errors: `invalid`
/// when a number is out of range.
#[tauri::command]
#[specta::specta]
pub fn set_dictation_context_settings(
    app: AppHandle,
    value: DictationContextSettings,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        dictation_context::set_context_settings(settings, value)
    })?;
    Ok(())
}

/// The History filtered to one window (the criterion context is chosen by).
#[tauri::command]
#[specta::specta]
pub fn get_history_entries_in_window(
    history: State<'_, Arc<HistoryManager>>,
    app_id: String,
    title: String,
) -> Result<Vec<HistoryEntry>, String> {
    danywhere_storage::history_context::history_in_window(&history, &app_id, &title)
}

/// How many entries History has of the app `app_id`, whatever their window:
/// the number beside History's "same app" filter.
#[tauri::command]
#[specta::specta]
pub fn count_history_entries_in_app(
    history: State<'_, Arc<HistoryManager>>,
    app_id: String,
) -> Result<u32, String> {
    danywhere_storage::history_context::history_count_in_app(&history, &app_id)
}

/// The entries that went along as context, for the History to show them.
#[tauri::command]
#[specta::specta]
pub fn get_history_entries_by_ids(
    history: State<'_, Arc<HistoryManager>>,
    ids: Vec<i64>,
) -> Result<Vec<HistoryEntry>, String> {
    danywhere_storage::history_context::history_by_ids(&history, &ids)
}

/// One page of History's entries that match `query`, newest first, older
/// than the entry `cursor` (`None`: from the newest). Errors:
/// `invalid_text_pattern`, `invalid_app_pattern` or `invalid_title_pattern`
/// when that field's regular expression doesn't compile.
#[tauri::command]
#[specta::specta]
pub async fn search_history_entries(
    history: State<'_, Arc<HistoryManager>>,
    query: HistorySearchQuery,
    cursor: Option<i64>,
    limit: usize,
) -> Result<PaginatedHistory, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::search_page(&history, &query, cursor, limit)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// How many of History's entries match `query`, all of them: the number
/// History's search shows. Asked beside the first page, never before it.
/// Errors as for [`search_history_entries`].
#[tauri::command]
#[specta::specta]
pub async fn count_history_search_matches(
    history: State<'_, Arc<HistoryManager>>,
    query: HistorySearchQuery,
) -> Result<u32, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::search_count(&history, &query)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The profiles History's entries name, each once, with the name its newest
/// entry keeps and when that was made, newest first: History's choice
/// "Profile" lists those the settings no longer have as deleted.
#[tauri::command]
#[specta::specta]
pub async fn get_history_profiles(
    history: State<'_, Arc<HistoryManager>>,
) -> Result<Vec<KnownProfile>, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::history_profiles(&history)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The apps History's entries were dictated in, each once with how many
/// entries it has, the one used last first: the list of the search field
/// "App", read each time it opens.
#[tauri::command]
#[specta::specta]
pub async fn get_history_apps(
    history: State<'_, Arc<HistoryManager>>,
) -> Result<Vec<KnownApp>, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_places::history_apps(&history)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The windows History's entries were dictated in and the files they were
/// transcribed from, as [`get_history_apps`] gives the apps: the list of
/// the search field for the title. `within`: only the windows of these
/// apps; empty for every one.
#[tauri::command]
#[specta::specta]
pub async fn get_history_windows(
    history: State<'_, Arc<HistoryManager>>,
    within: Vec<ChosenApp>,
) -> Result<Vec<KnownWindow>, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_places::history_windows(&history, &within)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Gives the entry `id` the app and the window `chosen`, of those History
/// has: from then on it counts for that app everywhere, and nothing else of
/// it changes. The answer says what it had, which
/// [`restore_history_entry_place`] puts back. An entry deleted meanwhile is
/// no error (`PlaceChange::EntryGone`). Errors: the database's message.
#[tauri::command]
#[specta::specta]
pub async fn change_history_entry_place(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    chosen: ChosenPlace,
) -> std::result::Result<PlaceChange, String> {
    change_entry(&history, move |history| history.change_place(id, &chosen)).await
}

/// Takes a change of the entry's app and window back: it has exactly
/// `before` again. Whether the entry is still there. Errors: the database's
/// message.
#[tauri::command]
#[specta::specta]
pub async fn restore_history_entry_place(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    before: EntryPlace,
) -> std::result::Result<bool, String> {
    change_entry(&history, move |history| history.restore_place(id, &before)).await
}

/// Whether the entry `id` matches `query`: a new or changed entry joins a
/// search History shows only if it does. Errors as for
/// [`search_history_entries`].
#[tauri::command]
#[specta::specta]
pub async fn history_entry_matches_search(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    query: HistorySearchQuery,
) -> Result<bool, String> {
    danywhere_storage::history_query::entry_matches_query(&history, id, &query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::history::toggle_history_entry_saved;
    use danywhere_core::history_entry::TranscribedWith;
    use danywhere_storage::history_clear::held::Held;
    use std::future::Future;
    use std::pin::Pin;
    use tauri::Manager;

    /// What the History page changes about an entry waits for a clearing's
    /// step without the thread that asked: it goes on meanwhile, and here it
    /// is the one that ends the step. A change that waited on it would keep
    /// it for a minute and fail then.
    #[test]
    fn a_change_of_an_entry_waits_for_a_clearing_beside_the_thread_that_asked() {
        let dir = tempfile::tempdir().expect("a folder");
        let history = HistoryManager::open_without_flushes(
            dir.path(),
            Arc::new(danywhere_core::events::testing::RecordingSink::default()),
            Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
        );
        let history = Arc::new(history.expect("open history"));
        let made_with = TranscribedWith::default();
        let id = history
            .save_entry(
                "handy-1.opus".into(),
                "words".into(),
                false,
                None,
                made_with,
            )
            .expect("save")
            .id;
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        app.manage(Arc::clone(&history));
        let state = || app.state::<Arc<HistoryManager>>();
        // Version `index` as the window shows it by then.
        let shown = async |index: usize| {
            let entry = history.get_entry_by_id(id).await.expect("read");
            VersionName::of(&entry.expect("the entry").versions, index)
        };

        type Change<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + 'a>>;
        let changes: [(&str, Change); 6] = [
            (
                "saved",
                Box::pin(async {
                    let text = "Words.".into();
                    save_history_version(state(), id, shown(0).await, text, SaveVersionMode::New)
                        .await
                        .map(|_| ())
                }),
            ),
            (
                "moved",
                Box::pin(async {
                    let (from, to) = (shown(0).await, shown(1).await);
                    move_history_version(state(), id, from, to)
                        .await
                        .map(|_| ())
                }),
            ),
            (
                "deleted",
                Box::pin(async {
                    delete_history_version(state(), id, shown(0).await, None)
                        .await
                        .map(|_| ())
                }),
            ),
            (
                "starred",
                Box::pin(async { toggle_history_entry_saved(state(), id).await }),
            ),
            (
                "given back its app",
                Box::pin(async {
                    let before = EntryPlace {
                        app_id: Some("com.example.notes".into()),
                        ..EntryPlace::default()
                    };
                    let there = restore_history_entry_place(state(), id, before).await;
                    there.map(|there| assert!(there))
                }),
            ),
            (
                "given an app",
                Box::pin(async {
                    let chosen = ChosenPlace {
                        app: ChosenApp::Id {
                            id: "com.example.notes".into(),
                        },
                        title: None,
                    };
                    let change = change_history_entry_place(state(), id, chosen).await;
                    change.map(|change| assert_eq!(change, PlaceChange::Unchanged))
                }),
            ),
        ];
        let asking = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime of one thread");
        for (name, change) in changes {
            let clearing = history.hold_as_a_clearing(Held::Writes);
            // The change first, then the end of the step it waits for.
            let step_ends = async move { drop(clearing) };
            let (changed, ()) = asking.block_on(futures_util::future::join(change, step_ends));
            assert_eq!(changed, Ok(()), "{name}");
        }
        let entry = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
            .expect("read")
            .expect("the entry");
        assert_eq!(entry.versions.len(), 1);
        assert_eq!(entry.versions[0].text, "words");
        assert!(entry.saved);
    }
}
