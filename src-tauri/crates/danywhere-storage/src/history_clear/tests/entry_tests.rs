//! Tests of one entry deleted with its trash can: it comes back for ten
//! seconds as it was, whatever else goes meanwhile, and leaves nothing once
//! they are over, at the quit or after a crash.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::*;
use crate::history_clear::clearings::Clearings;

const LONG: Duration = Duration::from_secs(60);
/// One a test waits out: long enough for what it does before the end, also
/// on a busy computer.
const SHORT: Duration = Duration::from_secs(3);

struct Bin {
    clearings: Clearings,
    /// The entries whose jobs were stopped.
    stopped: Arc<Mutex<Vec<i64>>>,
    /// How often it was asked whether the database may be held to give
    /// space back.
    asked_idle: Arc<AtomicUsize>,
}

fn bin(h: &Open, undo_for: Duration) -> Bin {
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let asked_idle = Arc::new(AtomicUsize::new(0));
    let (tells, asks) = (stopped.clone(), asked_idle.clone());
    let clearings = Clearings::with_undo_for(
        h.history.clone(),
        undo_for,
        Arc::new(move || {
            asks.fetch_add(1, Ordering::SeqCst);
            true
        }),
        Arc::new(move |ids: &[i64]| tells.lock().unwrap().extend_from_slice(ids)),
    );
    Bin {
        clearings,
        stopped,
        asked_idle,
    }
}

impl Bin {
    fn delete(&self, id: i64) -> i64 {
        let batch = self.clearings.delete_entry(id).unwrap().expect("deleted");
        assert_eq!(batch.count, 1);
        batch.batch
    }

    fn wait_for_the_end(&self) {
        let waited = Instant::now();
        while self.clearings.at_work() {
            assert!(waited.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn everything(recordings_only: bool) -> ClearRequest {
    ClearRequest {
        scope: ClearScope::All,
        include_saved: true,
        recordings_only,
        counted_up_to: None,
    }
}

fn recording_of(h: &Open, id: i64) -> (PathBuf, bool) {
    let (file, removed): (String, Option<String>) = h
        .history
        .get_connection()
        .unwrap()
        .query_row(
            "SELECT file_name, recording_removed FROM transcription_history WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    (h.history.recordings_dir().join(file), removed.is_some())
}

#[test]
fn it_comes_back_to_its_place_with_all_it_had_also_with_a_star() {
    let h = open();
    let ids: Vec<i64> = (0..4)
        .map(|n| h.entry(100 - n, &format!("entry {n}"), n == 1))
        .collect();
    let (before, files) = (h.snapshot(), h.recordings());
    let bin = bin(&h, LONG);
    for id in &ids {
        let batch = bin.delete(*id);
        assert!(!h.ids().contains(id));
        assert_eq!(h.recordings(), files, "the files wait too");
        assert!(bin.clearings.at_work(), "a restart waits for it");
        assert_eq!(bin.clearings.undo(batch).unwrap(), 1);
        assert_eq!(h.snapshot(), before);
        assert_eq!(h.recordings(), files);
        assert!(!bin.clearings.at_work());
    }
    // Its jobs stop before it is hidden, and one that came in between.
    let twice: Vec<i64> = ids.iter().flat_map(|id| [*id, *id]).collect();
    assert_eq!(*bin.stopped.lock().unwrap(), twice);
}

#[test]
fn one_gone_already_is_no_deletion() {
    let h = open();
    let bin = bin(&h, LONG);
    assert_eq!(bin.clearings.delete_entry(7).unwrap(), None);
    let id = h.entry(1, "a", false);
    bin.delete(id);
    assert_eq!(bin.clearings.delete_entry(id).unwrap(), None);
}

#[test]
fn several_come_back_in_any_order_and_the_others_go() {
    let h = open();
    let ids: Vec<i64> = (0..4)
        .map(|n| h.entry(100 - n, &secret(n as usize), false))
        .collect();
    let before = h.snapshot();
    for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0], [2, 1, 0]] {
        let bin = bin(&h, LONG);
        let batches: Vec<i64> = ids[..3].iter().map(|id| bin.delete(*id)).collect();
        assert_eq!(h.ids(), vec![ids[3]]);
        for at in order {
            assert_eq!(bin.clearings.undo(batches[at]).unwrap(), 1);
        }
        assert_eq!(h.snapshot(), before);
    }
    let bin = bin(&h, LONG);
    bin.delete(ids[0]);
    let second = bin.delete(ids[1]);
    bin.delete(ids[2]);
    bin.clearings.undo(second).unwrap();
    bin.clearings.finish_all();
    assert_eq!(h.ids(), vec![ids[1], ids[3]]);
    assert_eq!(h.recordings().len(), 4, "two entries' two files each");
    for (n, there) in [(0, false), (1, true), (2, false), (3, true)] {
        assert_eq!(!h.files_holding(&secret(n)).is_empty(), there, "{n}");
    }
}

#[test]
fn a_version_deleted_before_comes_back_in_the_entry_that_came_back() {
    let h = open();
    let id = h.entry(5, "spoken", false);
    let before = h.snapshot();
    let deleted = h.history.delete_version(id, 0, None).unwrap().deleted;
    let without = h.snapshot();
    let bin = bin(&h, LONG);
    let batch = bin.delete(id);
    bin.clearings.undo(batch).unwrap();
    assert_eq!(h.snapshot(), without);
    h.history
        .restore_version(id, &deleted, None)
        .unwrap()
        .expect("the entry is there");
    assert_ne!(h.snapshot(), without);
    let texts = |snapshot: &str| snapshot.matches("spoken (improved)").count();
    assert_eq!(texts(&h.snapshot()), texts(&before));
}

#[test]
fn a_clearing_of_everything_meanwhile_leaves_it_to_its_own_undo() {
    let h = open();
    let first = h.entry(9, &secret(1), false);
    let mine = h.entry(8, &secret(2), false);
    let bin = bin(&h, LONG);
    let batch = bin.delete(mine);
    let all = bin.clearings.clear(&everything(false)).unwrap().unwrap();
    assert_eq!(all.count, 1, "the one in the bin isn't counted again");
    h.history.finish_clearing(all.batch).unwrap();
    assert_eq!(bin.clearings.undo(batch).unwrap(), 1);
    assert_eq!(h.ids(), vec![mine]);
    assert!(!h.ids().contains(&first));
    assert!(recording_of(&h, mine).0.exists());
    assert!(h.files_holding(&secret(1)).is_empty());
}

/// "Clear …" takes the recordings, the entry goes into the bin, and the
/// recordings' ten seconds are over first.
#[test]
fn a_recording_cleared_before_is_gone_when_the_entry_comes_back() {
    let h = open();
    let id = h.entry(9, "a", false);
    let bin = bin(&h, LONG);
    let recordings = bin.clearings.clear(&everything(true)).unwrap().unwrap();
    let batch = bin.delete(id);
    h.history.finish_clearing(recordings.batch).unwrap();
    assert_eq!(h.recordings(), Vec::<String>::new());
    bin.clearings.undo(batch).unwrap();
    let (file, removed) = recording_of(&h, id);
    assert!(removed && !file.exists());
}

#[test]
fn a_recording_taken_back_meanwhile_is_there_when_the_entry_comes_back() {
    let h = open();
    let id = h.entry(9, "a", false);
    let before = h.snapshot();
    let bin = bin(&h, LONG);
    let recordings = bin.clearings.clear(&everything(true)).unwrap().unwrap();
    let batch = bin.delete(id);
    bin.clearings.undo(recordings.batch).unwrap();
    bin.clearings.undo(batch).unwrap();
    assert_eq!(h.snapshot(), before);
    assert!(recording_of(&h, id).0.exists());
}

#[test]
fn once_the_time_is_over_nothing_of_it_is_left_and_no_space_is_given_back() {
    let h = open();
    let id = h.entry(3, &secret(3), true);
    let bin = bin(&h, SHORT);
    let batch = bin.delete(id);
    // A player's copy made while it waited.
    let stem = h.recordings()[0].split('.').next().unwrap().to_string();
    let copy = h.history.playback_dir().join(format!("{stem}-5.wav"));
    fs::write(&copy, "copy").unwrap();
    bin.wait_for_the_end();
    assert_eq!(bin.clearings.undo(batch).unwrap(), 0);
    assert!(h.ids().is_empty());
    assert_eq!(h.recordings(), Vec::<String>::new());
    assert!(!copy.exists());
    assert!(h.files_holding(&secret(3)).is_empty());
    assert_eq!(bin.asked_idle.load(Ordering::SeqCst), 0);
}

#[test]
fn a_quit_in_the_time_deletes_it_with_its_recording() {
    let h = open();
    let id = h.entry(3, &secret(4), false);
    let bin = bin(&h, LONG);
    bin.delete(id);
    bin.clearings.finish_all();
    drop(bin);
    assert!(h.files_holding(&secret(4)).is_empty());
    let Open { dir, history, .. } = h;
    drop(history);
    let h = open_in(dir);
    assert!(h.ids().is_empty());
    assert_eq!(h.recordings(), Vec::<String>::new());
    assert!(h
        .history
        .keep_recordings_without_entry()
        .unwrap()
        .is_empty());
}

/// Nothing ran at the app's end: the next start looks for recordings
/// without an entry, and must not make one of this one's.
#[test]
fn a_crash_in_the_time_deletes_it_at_the_next_start_and_leaves_no_recording() {
    let h = open();
    let id = h.entry(3, &secret(5), false);
    let request = request(ClearScope::Entries { ids: vec![id] });
    h.history.hide_for_clearing(&request).unwrap().unwrap();
    let Open { dir, history, .. } = h;
    drop(history);
    let h = open_in(dir);
    assert!(h.ids().is_empty());
    assert!(h
        .history
        .keep_recordings_without_entry()
        .unwrap()
        .is_empty());
    let bin = bin(&h, LONG);
    bin.clearings.at_start();
    bin.wait_for_the_end();
    assert!(h.ids().is_empty());
    assert_eq!(h.recordings(), Vec::<String>::new());
    assert!(h.files_holding(&secret(5)).is_empty());
}

/// A job that transcribes it again and comes to its end too late.
#[test]
fn a_job_s_late_result_changes_nothing_in_the_entry_that_comes_back() {
    let h = open();
    let id = h.entry(3, "a", false);
    let before = h.snapshot();
    let bin = bin(&h, LONG);
    let batch = bin.delete(id);
    assert!(h
        .history
        .save_version(
            id,
            1,
            "late",
            danywhere_core::history_versions::SaveVersionMode::New
        )
        .is_err());
    bin.clearings.undo(batch).unwrap();
    assert_eq!(h.snapshot(), before);
}

#[test]
fn an_undo_that_failed_can_be_asked_for_again_within_the_time() {
    let h = open();
    let id = h.entry(3, "a", false);
    let before = h.snapshot();
    let bin = bin(&h, LONG);
    let batch = bin.delete(id);
    let conn = h.history.connection_for_a_test().unwrap();
    // Something stands where the entry was: it can't be put back.
    conn.execute(
        "INSERT INTO transcription_history (id, file_name, timestamp, title, transcription_text)
         VALUES (?1, '', 1, '', '')",
        [id],
    )
    .unwrap();
    assert!(bin.clearings.undo(batch).is_err());
    assert!(bin.clearings.at_work());
    conn.execute("DELETE FROM transcription_history WHERE id = ?1", [id])
        .unwrap();
    assert_eq!(bin.clearings.undo(batch).unwrap(), 1);
    assert_eq!(h.snapshot(), before);
}

#[test]
fn an_undo_that_failed_ends_with_the_time() {
    let h = open();
    let id = h.entry(3, &secret(6), false);
    let bin = bin(&h, SHORT);
    let batch = bin.delete(id);
    let conn = h.history.connection_for_a_test().unwrap();
    conn.execute(
        "INSERT INTO transcription_history (id, file_name, timestamp, title, transcription_text)
         VALUES (?1, '', 1, '', '')",
        [id],
    )
    .unwrap();
    assert!(bin.clearings.undo(batch).is_err());
    bin.wait_for_the_end();
    assert!(h.files_holding(&secret(6)).is_empty());
    assert_eq!(h.recordings(), Vec::<String>::new());
}

/// A request that was out when its entry was deleted: "Sent" names whom it
/// went to once the entry is back, also where a clearing brought it back.
#[test]
fn whom_a_request_went_to_meanwhile_is_known_when_the_entry_comes_back() {
    use danywhere_core::failed_request::{FailedRequest, ProviderReached, Reached};
    let request = FailedRequest {
        provider: Some(ProviderReached {
            id: "anthropic".to_string(),
            model: None,
            reached: Reached::Yes,
            through_server: false,
        }),
        ..FailedRequest::new(1_795_300_030)
    };
    let h = open();
    let id = h.entry(3, "a", false);
    let bin = bin(&h, LONG);
    let batch = bin.delete(id);
    h.announced.take();
    h.history.add_failed_request(id, &request).unwrap();
    // The window hears nothing of an entry that is gone for it.
    assert!(h.announced.take().is_empty());
    assert!(h.ids().is_empty());
    bin.clearings.undo(batch).unwrap();
    let cleared = h.history.hide_for_clearing(&everything(false)).unwrap();
    h.history.add_failed_request(id, &request).unwrap();
    h.history.undo_clearing(cleared.unwrap().batch).unwrap();
    let conn = h.history.get_connection().unwrap();
    let entry = HistoryManager::entry_with_conn(&conn, id).unwrap();
    let kept = entry.dictation.map(|made| made.failed_requests);
    assert_eq!(kept, Some(vec![request.clone(), request.clone()]));
    // One gone for good is told as before.
    assert!(h.history.add_failed_request(id + 1, &request).is_err());
}

/// The same for an entry that went along as context of a request.
#[test]
fn that_it_went_along_as_context_meanwhile_is_known_when_the_entry_comes_back() {
    use danywhere_core::dictation_context::SentAsContext;
    use danywhere_core::failed_request::Reached;
    let h = open();
    let (surely, maybe) = (h.entry(3, "a", false), h.entry(2, "b", false));
    let bin = bin(&h, LONG);
    let batches = [bin.delete(surely), bin.delete(maybe)];
    h.history.sent_as_context(&[surely], Reached::Yes);
    h.history.sent_as_context(&[maybe], Reached::Maybe);
    assert!(h.ids().is_empty());
    for batch in batches {
        assert_eq!(bin.clearings.undo(batch).unwrap(), 1);
    }
    let conn = h.history.get_connection().unwrap();
    let of = |id| {
        HistoryManager::entry_with_conn(&conn, id)
            .unwrap()
            .window_context
    };
    assert!(of(surely).sent_as_context_at.is_some());
    assert!(of(maybe).maybe_sent_as_context_at.is_some());
}

/// A version deleted while an entry its request took along was in the bin,
/// and brought back after that entry's time was over: the version comes
/// back, the deleted entry's text doesn't.
#[test]
fn a_version_that_comes_back_later_brings_no_text_of_an_entry_gone_meanwhile() {
    let h = open();
    let old = h.entry(5 * DAY, &secret(7), false);
    let newer = h.entry(DAY, "newer", false);
    let conn = h.history.connection_for_a_test().unwrap();
    let versions = serde_json::json!([
        { "text": "newer", "steps": [{ "by": "transcription" }] },
        { "text": "newer, improved", "steps": [{ "by": "ai", "request": {
            "system": format!("Rules\n<earlier number=\"1\">\n{}\n</earlier>", secret(7)),
            "user": "newer",
            "context_entry_ids": [old]
        }}]},
    ]);
    conn.execute(
        "UPDATE transcription_history
         SET versions = ?1, post_processed_text = 'newer, improved' WHERE id = ?2",
        params![versions.to_string(), newer],
    )
    .unwrap();
    let bin = bin(&h, SHORT);
    bin.delete(old);
    let texts = |entry: &danywhere_core::history_entry::HistoryEntry| -> Vec<String> {
        entry.versions.iter().map(|v| v.text.clone()).collect()
    };
    let before = texts(&HistoryManager::entry_with_conn(&conn, newer).unwrap());
    let improved = before.iter().position(|text| text == "newer, improved");
    let index = u32::try_from(improved.unwrap()).unwrap();
    let gone = h.history.delete_version(newer, index, None);
    let gone = gone.unwrap().deleted;
    bin.wait_for_the_end();
    assert!(h.files_holding(&secret(7)).is_empty());
    let back = h
        .history
        .restore_version(newer, &gone, None)
        .unwrap()
        .unwrap();
    assert_eq!(texts(&back.entry), before);
    assert!(h.files_holding(&secret(7)).is_empty());
}
