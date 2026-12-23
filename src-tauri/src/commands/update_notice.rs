//! DanyWhere: the window's side of updates that announce themselves
//! (`danywhere_core::updates`): what a version found is to the person, the
//! choices that put it off, the way of the last step, the notes the view
//! shows and the news counted as seen. Each command gets the state, asks a
//! rule of the core and stores what it answers.

use danywhere_core::update_notes::VersionNotes;
use danywhere_core::update_notes::{NotesFailure, NotesKept};
use danywhere_core::updates::after_update::{news_shown_after_update, seen_after};
use danywhere_core::updates::notice::{offer, Moment, UpdateChoice, UpdateOffer};
use danywhere_core::updates::shown::{notes_shown, UpdateNotesShown};
use danywhere_core::updates::UpdateWay;
use danywhere_llm::update_notes::NotesRequest;
use tauri::{AppHandle, Manager, State};

/// Now on the wall clock, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn installed(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

fn moment(app: &AppHandle) -> Moment {
    let phase = app
        .try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        .map(|coordinator| coordinator.phase())
        .unwrap_or_default();
    Moment {
        phase,
        // Whether to announce is the announcer's alone
        // (`app_ports::update_announce`), which keeps the minute after a
        // dictation; the window asks only what the version is to the person.
        idle_since: None,
        now: now_ms(),
    }
}

fn store_notice(
    app: &AppHandle,
    change: impl FnOnce(&danywhere_core::updates::UpdateNotice) -> danywhere_core::updates::UpdateNotice,
) -> Result<(), String> {
    crate::settings_store::update_settings(app, |settings| {
        settings.update_notice = change(&settings.update_notice);
        Ok(())
    })?;
    Ok(())
}

/// What `found`, the version `latest.json` named, is to the person now:
/// `None` where it is no update.
#[tauri::command]
#[specta::specta]
pub fn get_update_offer(app: AppHandle, found: String) -> Option<UpdateOffer> {
    let settings = crate::settings_store::get_settings(&app);
    // A version Homebrew or apt put on disk meanwhile is no update.
    offer(
        &settings.update_notice,
        &crate::app_ports::package_replaced::installed_now(&app),
        &found,
        moment(&app),
    )
}

/// The person chose "Later" (or the cross), "Remind me in a week" or
/// "Skip this version" for `found`.
#[tauri::command]
#[specta::specta]
pub fn choose_for_update(
    app: AppHandle,
    found: String,
    choice: UpdateChoice,
) -> Result<(), String> {
    let now = now_ms();
    store_notice(&app, |notice| notice.chose(&found, choice, now))
}

/// The person took the skip of the version back (App Settings › Updates).
#[tauri::command]
#[specta::specta]
pub fn take_back_update_skip(app: AppHandle) -> Result<(), String> {
    store_notice(&app, |notice| notice.skip_taken_back())
}

/// How an update reaches this copy: the view's last step.
#[tauri::command]
#[specta::specta]
pub fn get_update_way() -> UpdateWay {
    UpdateWay::of(crate::update_checks::packaging())
}

/// What the view of what is new shows before the update to `offered`, in
/// `language`: the notes from the newest release, or why there are none.
#[tauri::command]
#[specta::specta]
pub async fn get_update_notes_shown(
    app: AppHandle,
    offered: String,
    language: String,
    kept: State<'_, NotesKept>,
) -> Result<UpdateNotesShown, NotesFailure> {
    let notes = kept.notes_for(&offered, &NotesRequest::github()).await?;
    Ok(notes_shown(&notes, &installed(&app), &offered, &language))
}

/// What shows once after an update, out of `notes`, the notes inside the
/// program (the window has them, so no network is asked), in `language`:
/// every version with a note since the one whose news were seen
/// (`news_shown_after_update`). Nothing for a new installation, for news
/// read before the update, or with the setting `news_after_update` off.
#[tauri::command]
#[specta::specta]
pub fn get_news_after_update(
    app: AppHandle,
    notes: Vec<VersionNotes>,
    language: String,
) -> UpdateNotesShown {
    let settings = crate::settings_store::get_settings(&app);
    news_shown_after_update(
        &notes,
        &settings.whats_new_last_seen_version,
        &installed(&app),
        settings.news_after_update,
        &language,
    )
}

/// The view showed the news up to `opened`: they count as seen, so that
/// they don't show once more after the update.
#[tauri::command]
#[specta::specta]
pub fn update_news_seen(app: AppHandle, opened: String) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.whats_new_last_seen_version =
            seen_after(&settings.whats_new_last_seen_version, &opened);
        Ok(())
    })?;
    Ok(())
}

/// DanyWhere: a key, a click or a scroll came in one of the app's windows
/// (told at most every `replaced::WINDOW_USE_TOLD_EVERY`): a restart into
/// a package replaced on disk waits while somebody works in it.
#[tauri::command]
#[specta::specta]
pub fn note_window_use(app: AppHandle) {
    crate::app_ports::package_replaced::window_heard(
        &app,
        danywhere_core::updates::replaced::WindowSignal::Input,
    );
}

/// DanyWhere: whether the window that asks holds text the person typed and
/// nothing saved yet (`useUnsavedInputNote`): a restart into a package
/// replaced on disk waits for it, whether the window is shown, closed to
/// the tray or minimized. `lost`: a restart the person asks for loses some
/// of it, as leaving its field doesn't save it.
#[tauri::command]
#[specta::specta]
pub fn note_unsaved_input(app: AppHandle, window: tauri::WebviewWindow, unsaved: bool, lost: bool) {
    crate::app_ports::package_replaced::unsaved_input(&app, window.label(), unsaved, lost);
}

/// DanyWhere: the window's answer to `UnsavedInputAsked` (the restart into
/// a replaced package, once it took the window off the screen): whether it
/// holds text typed and not saved.
#[tauri::command]
#[specta::specta]
pub fn answer_unsaved_input(
    app: AppHandle,
    window: tauri::WebviewWindow,
    asked: u32,
    unsaved: bool,
) {
    crate::app_ports::package_replaced::unsaved_input_answered(
        &app,
        window.label(),
        asked,
        unsaved,
    );
}

/// DanyWhere: what the notice "New version installed" offers with its
/// button "Restart Now" (`replaced::RestartNow`).
#[tauri::command]
#[specta::specta]
pub fn get_restart_now(app: AppHandle) -> danywhere_core::updates::replaced::RestartNow {
    crate::app_ports::package_replaced::restart_now_state(&app)
}

/// DanyWhere: the person pressed "Restart Now": DanyWhere starts again as
/// the version on disk, with its window, as soon as nothing runs that a
/// restart would cut off; `RestartNowChanged` says what it waits for.
#[tauri::command]
#[specta::specta]
pub fn restart_now(app: AppHandle) {
    crate::app_ports::package_replaced::restart_now(&app);
}
