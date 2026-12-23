//! DanyWhere: the most recent dictation for "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service. The lookup is
//! danywhere-storage's (`latest_dictation`, strand A1); this module only
//! finds the History in the app's state.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use danywhere_storage::history::HistoryManager;
use danywhere_storage::latest_dictation::{latest_dictation_in, LatestDictation};

/// How long the last dictation is waited for where its entry is still on
/// its way into History (`danywhere_storage::save_queue`): as long as the
/// "Insert Last Dictation" service waits for a dictation that still runs,
/// and longer than a clearing's step ever held the database.
const ON_ITS_WAY: Duration = danywhere_platform::insert_service::WAIT_FOR_DICTATION;

/// How long the app's end waits for it: a Quit is to feel like one, and an
/// entry takes milliseconds unless a clearing holds the database.
pub(crate) const AT_THE_END: Duration = Duration::from_secs(1);

/// The most recent completed dictation, its text and whether its text
/// pieces stand in it, or `None` ([`latest_dictation_in`]). Waits until the
/// dictations before are in History, [`ON_ITS_WAY`] at most, and gives none
/// rather than the one before the last. Never on the main thread, which
/// [`latest_dictation_pumping`] is for.
pub fn latest_dictation(app: &AppHandle) -> Option<LatestDictation> {
    latest_dictation_pumping(app, || std::thread::sleep(Duration::from_millis(10)))
}

/// [`latest_dictation`] on the main thread, which `pump` keeps going while
/// it waits.
pub fn latest_dictation_pumping(app: &AppHandle, pump: impl FnMut()) -> Option<LatestDictation> {
    latest_within(&app.state::<Arc<HistoryManager>>(), ON_ITS_WAY, pump)
}

/// [`latest_dictation_pumping`] in `history`, within `limit`.
fn latest_within(
    history: &HistoryManager,
    limit: Duration,
    mut pump: impl FnMut(),
) -> Option<LatestDictation> {
    let started = Instant::now();
    let saving = history.save_queue().so_far();
    while !saving.done() {
        if started.elapsed() >= limit {
            log::warn!("The last dictation isn't in History yet; delivering none.");
            return None;
        }
        pump();
    }
    latest_dictation_in(history)
}

/// Gives what is still on its way into History [`AT_THE_END`] to get there
/// before the app ends; past it the next start saves the last dictation's
/// entry, from the note beside its recording.
pub fn save_before_the_end(app: &AppHandle) {
    if let Some(history) = app.try_state::<Arc<HistoryManager>>() {
        saved_within(&history, AT_THE_END);
    }
}

/// [`save_before_the_end`] in `history`, within `limit`; whether all of it
/// is there.
fn saved_within(history: &HistoryManager, limit: Duration) -> bool {
    let saved = history.save_queue().wait_until_done(limit);
    if !saved {
        log::warn!(
            "The app ends before History saved the last dictation (waited {limit:?}); the next \
             start saves it."
        );
    }
    saved
}

/// DanyWhere: entry `entry_id`'s text went in again, or on the clipboard:
/// the text pieces its dictation put in with it follow the text rule of
/// the exit that dictation took, as History keeps it with them
/// (`EntryTextPieces::after_use`; disabled for an entry from before), where
/// they are still collected (`ContextCollection::disable_after_use_by`), so
/// the next dictation doesn't put them in a second time.
pub fn text_went_in(app: &AppHandle, entry_id: i64) {
    let kept = app
        .state::<Arc<HistoryManager>>()
        .entry_text_pieces_or_none(entry_id);
    let ids = kept.piece_ids();
    if ids.is_empty() {
        return;
    }
    if let Some(collection) =
        app.try_state::<Arc<danywhere_core::context_collection::ContextCollection>>()
    {
        danywhere_core::context_collection::listing::disable_after_use_by(
            &collection,
            &ids,
            &kept.after_use(),
            &crate::app_ports::AppSide::of(app),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::history_entry::TranscribedWith;
    use std::sync::mpsc::channel;

    fn history_in(folder: &std::path::Path) -> Arc<HistoryManager> {
        let history = HistoryManager::open_without_flushes(
            folder,
            Arc::new(danywhere_core::events::testing::RecordingSink::default()),
            Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
        );
        Arc::new(history.expect("open history"))
    }

    /// A Quit right after a dictation waits until it is in History, but
    /// never longer than its limit.
    #[test]
    fn the_app_s_end_waits_for_the_last_dictation_within_its_limit() {
        let dir = tempfile::tempdir().expect("a folder");
        let history = history_in(dir.path());
        let (go_on, may_go_on) = channel::<()>();
        let saving = Arc::clone(&history);
        history.save_queue().push(Box::new(move || {
            let _ = may_go_on.recv_timeout(Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(50));
            let made_with = TranscribedWith::default();
            saving
                .save_entry("last.opus".into(), "last".into(), false, None, made_with)
                .expect("save");
        }));

        let began = Instant::now();
        assert!(!saved_within(&history, Duration::from_millis(50)));
        assert!(began.elapsed() < Duration::from_secs(30), "it gave up");
        drop(go_on);
        assert!(saved_within(&history, Duration::from_secs(60)));
        let last = latest_dictation_in(&history).expect("the last dictation");
        assert_eq!(last.text, "last");
    }

    /// The last dictation is the one whose entry is still on its way, never
    /// the one before it; where it doesn't come in time, there is none.
    #[test]
    fn the_last_dictation_is_the_one_still_on_its_way() {
        let dir = tempfile::tempdir().expect("a folder");
        let history = history_in(dir.path());
        let save = |history: &HistoryManager, text: &str| {
            let made_with = TranscribedWith::default();
            history
                .save_entry(format!("{text}.opus"), text.into(), false, None, made_with)
                .expect("save");
        };
        save(&history, "before");
        let (go_on, may_go_on) = channel::<()>();
        let saving = Arc::clone(&history);
        history.save_queue().push(Box::new(move || {
            let _ = may_go_on.recv_timeout(Duration::from_secs(60));
            save(&saving, "last");
        }));

        let none = latest_within(&history, Duration::from_millis(50), || ());
        assert!(none.is_none(), "it isn't there yet");
        let mut go_on = Some(go_on);
        let last = latest_within(&history, Duration::from_secs(60), || {
            drop(go_on.take());
            std::thread::sleep(Duration::from_millis(1));
        });
        assert_eq!(last.expect("the last dictation").text, "last");
    }
}
