//! What a clearing reads after its step, to tell the window or to go on
//! with the next one, belongs to its turn too. SQLite lets a write begin
//! beside a reading statement but not commit, so a write that waited for
//! the step and was let go with its commit met the clearing's own reading:
//! where the reading thread was held up for longer than SQLite waits (a
//! busy machine), the write failed with "database is locked".

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A clearing of the three entries, by its number.
fn hidden(history: &HistoryManager) -> i64 {
    hide(history);
    history.clearings_waiting().unwrap()[0]
}

fn recordings() -> ClearRequest {
    ClearRequest {
        recordings_only: true,
        ..all()
    }
}

/// Saves a dictation while `clearing`, begun after `before`, is held in the
/// middle of reading at the moment `holds` names, on a History of three
/// entries.
fn saved_while_it_reads(
    holds: fn(&Connection) -> bool,
    before: impl FnOnce(&HistoryManager) -> i64,
    clearing: fn(&HistoryManager, i64),
) {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    for n in 0..3 {
        save(&history, &format!("handy-{n}.opus")).unwrap();
    }
    let batch = before(&history);
    let saved = write_while(
        history.clone(),
        holds,
        move |history| clearing(history, batch),
        |history| save(history, "handy-new.opus"),
    );
    if let Err(e) = saved {
        panic!("a dictation's entry was not saved: {e}");
    }
    assert!(files(&history).contains(&"handy-new.opus".to_string()));
}

#[test]
fn a_dictation_is_saved_while_an_undo_reads_what_it_brought_back() {
    saved_while_it_reads(
        |probe| read_from(probe) && is_so(probe, "SELECT COUNT(*) = 3 FROM transcription_history"),
        hidden,
        |history, batch| assert_eq!(history.undo_clearing(batch).unwrap().len(), 3),
    );
}

#[test]
fn a_dictation_is_saved_while_a_clearing_of_recordings_reads_what_it_changed() {
    saved_while_it_reads(
        |probe| {
            read_from(probe)
                && is_so(
                    probe,
                    "SELECT COUNT(recording_removed) = 3 FROM transcription_history",
                )
        },
        |_| 0,
        |history, _| assert!(history.hide_for_clearing(&recordings()).unwrap().is_some()),
    );
}

#[test]
fn a_dictation_is_saved_while_the_deleting_reads_its_next_page() {
    saved_while_it_reads(
        |probe| read_from(probe) && is_so(probe, "SELECT COUNT(*) = 0 FROM history_clear_entries"),
        hidden,
        |history, batch| assert_eq!(history.finish_clearing(batch).unwrap().deleted, 3),
    );
}

/// Every statement of every clearing, from its beginning to its end: none
/// holds the database without the clearing's turn, so no write that waits
/// for its turn meets one.
#[test]
fn a_clearing_never_holds_the_database_outside_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    for n in 0..3 {
        save(&history, &format!("handy-{n}.opus")).unwrap();
    }
    let (inside, outside) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let path = history.db_path().to_path_buf();
    let on_connect = {
        let (history, inside, outside) =
            (Arc::downgrade(&history), inside.clone(), outside.clone());
        move |conn: &mut Connection| {
            if std::thread::current().name() != Some(CLEARING) {
                return;
            }
            let (history, inside, outside) = (history.clone(), inside.clone(), outside.clone());
            let probe = probe(&path);
            let handler = move || {
                if let Some(history) = history.upgrade() {
                    if locked(&probe) || read_from(&probe) {
                        let turn = if history.write_turn.step_runs() {
                            &inside
                        } else {
                            &outside
                        };
                        turn.fetch_add(1, Ordering::SeqCst);
                    }
                }
                false
            };
            conn.progress_handler(1, Some(handler)).unwrap();
        }
    };
    assert!(history.on_connect.set(Box::new(on_connect)).is_ok());

    type Clearing = fn(&HistoryManager, i64);
    let undo: Clearing = |history, batch| {
        assert_eq!(history.undo_clearing(batch).unwrap().len(), 3);
    };
    let finish: Clearing = |history, batch| {
        assert_eq!(history.finish_clearing(batch).unwrap().deleted, 3);
    };
    let hide_recordings: Clearing = |history, _| {
        history.hide_for_clearing(&recordings()).unwrap().unwrap();
    };
    let hide_entries: Clearing = |history, _| {
        history.hide_for_clearing(&all()).unwrap().unwrap();
    };
    let clearings = [
        ("hiding recordings", hide_recordings),
        ("undo of recordings", undo),
        ("hiding recordings again", hide_recordings),
        ("deleting recordings", finish),
        ("hiding entries", hide_entries),
        ("undo of entries", undo),
        ("hiding entries again", hide_entries),
        ("deleting entries", finish),
    ];
    let mut wrong = Vec::new();
    for (name, clearing) in clearings {
        let on = history.clone();
        // The one waiting, for what goes on with it.
        let batch = history.clearings_waiting().unwrap().first().copied();
        std::thread::Builder::new()
            .name(CLEARING.into())
            .spawn(move || clearing(&on, batch.unwrap_or_default()))
            .unwrap()
            .join()
            .expect("the clearing failed");
        assert!(inside.swap(0, Ordering::SeqCst) > 0, "{name}: nothing seen");
        let seen = outside.swap(0, Ordering::SeqCst);
        if seen > 0 {
            wrong.push(format!("{name}: {seen}"));
        }
    }
    assert_eq!(wrong, NONE);
}
