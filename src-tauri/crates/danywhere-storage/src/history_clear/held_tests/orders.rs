//! A dictation saved at every moment of a clearing: what was there when the
//! question before it counted goes, and nothing that came later. Each order
//! is made, not hoped for: between two steps the clearing's own thread
//! saves, and during one the clearing is held in the middle of it until the
//! save waits for its turn.

use super::*;
use crate::history_clear::tests::{entries_without_files, wait_until};
use std::sync::atomic::{AtomicBool, Ordering};

/// Enough for three pages of deleting, so that a save during the second one
/// still has a step of the clearing after it.
const OLD: i64 = 2 * STEP as i64 + 1;

/// How often a clearing's statement is looked at: far more often than it
/// hides or deletes a page of entries.
const LOOK: std::os::raw::c_int = 100;

/// When the dictation is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saved {
    BeforeTheCount,
    BetweenCountAndHiding,
    DuringTheHiding,
    BetweenHidingAndDeleting,
    DuringTheDeleting,
    BetweenDeletingAndVacuum,
    DuringTheVacuum,
}

/// What the dictation has once the clearing is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Left {
    entry: bool,
    recording: bool,
}

const ALL_OF_IT: Left = Left {
    entry: true,
    recording: true,
};

/// Whether a write holds the database now, and what is committed is as
/// `query` asks; false where that can't be read.
fn writes_while(probe: &Connection, query: &str) -> bool {
    probe.query_row(query, [], |row| row.get(0)) == Ok(true) && locked(probe)
}

/// In the transaction that hides: its tables are made, nothing is hidden.
fn hides(probe: &Connection) -> bool {
    writes_while(
        probe,
        "SELECT EXISTS (SELECT 1 FROM transcription_history)
            AND NOT EXISTS (SELECT 1 FROM history_clear_entries)
            AND NOT EXISTS (SELECT 1 FROM history_clear_text_pieces)",
    )
}

/// In the second page of the deleting: the first is gone.
fn deletes_the_second_page(probe: &Connection) -> bool {
    writes_while(
        probe,
        &format!(
            "SELECT COUNT(*) = {} FROM history_clear_entries",
            OLD - STEP as i64
        ),
    )
}

const RECORDING: &str = "handy-new.opus";

/// Saves the dictation, its recording first, as the app does.
fn dictate(history: &HistoryManager) -> i64 {
    dictate_as(history, RECORDING)
}

fn dictate_as(history: &HistoryManager, recording: &str) -> i64 {
    fs::write(history.recordings_dir().join(recording), "audio").unwrap();
    save(history, recording).expect("the dictation's entry was not saved")
}

/// What dictation `id` has now.
fn left(history: &HistoryManager, id: i64) -> Left {
    let conn = history.get_connection().unwrap();
    Left {
        entry: HistoryManager::entry_if_there(&conn, id).unwrap().is_some(),
        recording: history.recordings_dir().join(RECORDING).exists(),
    }
}

/// Saves the dictation once the clearing is held (`hold_the_clearing`),
/// which goes on when the save waits for its turn.
fn dictate_beside(
    history: &Arc<HistoryManager>,
    (held, go_on): (Receiver<()>, Sender<()>),
    moment: &str,
) -> i64 {
    held.recv_timeout(LIMIT)
        .unwrap_or_else(|_| panic!("the clearing was never held: {moment}"));
    let saving = {
        let history = history.clone();
        std::thread::spawn(move || dictate(&history))
    };
    wait_until("the save waits for the clearing", || {
        history.write_turn.write_noted() || saving.is_finished()
    });
    go_on.send(()).unwrap();
    saving.join().expect("the save failed")
}

/// Runs `step` of a clearing and saves the dictation in the middle of its
/// first write.
fn dictate_during(
    history: &Arc<HistoryManager>,
    step: impl FnOnce(&HistoryManager) + Send + 'static,
) -> i64 {
    let hold = hold_the_clearing(history, locked);
    let clearing = {
        let history = history.clone();
        std::thread::Builder::new()
            .name(CLEARING.into())
            .spawn(move || step(&history))
            .unwrap()
    };
    let id = dictate_beside(history, hold, "its one step");
    clearing.join().expect("the clearing failed");
    id
}

/// Hides what is there now, as the question before it counted; the
/// clearing's number.
fn hide_counted(history: &HistoryManager) -> (i64, Option<i64>) {
    let newest = history.count_to_clear(&all()).unwrap().newest;
    let request = ClearRequest {
        counted_up_to: newest,
        ..all()
    };
    let hidden = history.hide_for_clearing(&request).unwrap();
    (hidden.expect("nothing was hidden").batch, newest)
}

/// A whole clearing of History as `request` says, from its question's count
/// to the space given back, with a dictation saved at the moment `saved`.
fn clear_with_a_dictation(saved: Saved, request: ClearRequest) -> Left {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    entries_without_files(&history, OLD);
    // Beside the `VACUUM` nothing can be read, so what is committed doesn't
    // tell its moment: the clearing says that it comes next.
    let vacuum_next = Arc::new(AtomicBool::new(false));
    let hold = match saved {
        Saved::DuringTheHiding => Some(hold_the_clearing_looking_every(LOOK, &history, hides)),
        Saved::DuringTheDeleting => Some(hold_the_clearing_looking_every(
            LOOK,
            &history,
            deletes_the_second_page,
        )),
        Saved::DuringTheVacuum => {
            let vacuum_next = vacuum_next.clone();
            Some(hold_the_clearing(&history, move |probe| {
                vacuum_next.load(Ordering::SeqCst) && locked(probe)
            }))
        }
        _ => None,
    };
    let clearing = {
        let history = history.clone();
        std::thread::Builder::new()
            .name(CLEARING.into())
            .spawn(move || {
                let mut id = None;
                let mut now = |moment| {
                    if moment == saved {
                        id = Some(dictate(&history));
                    }
                };
                now(Saved::BeforeTheCount);
                let counted = history.count_to_clear(&request).unwrap();
                now(Saved::BetweenCountAndHiding);
                let request = ClearRequest {
                    counted_up_to: counted.newest,
                    ..request
                };
                let batch = history.hide_for_clearing(&request).unwrap().unwrap();
                now(Saved::BetweenHidingAndDeleting);
                let finished = history.finish_clearing(batch.batch).unwrap();
                // Whether one too many went, `Left` says.
                assert!(finished.deleted >= counted.entries as usize);
                now(Saved::BetweenDeletingAndVacuum);
                vacuum_next.store(true, Ordering::SeqCst);
                history.give_space_back().unwrap();
                id
            })
            .unwrap()
    };
    let saved_beside = hold.map(|hold| dictate_beside(&history, hold, &format!("{saved:?}")));
    let id = clearing.join().expect("the clearing failed");
    left(&history, id.or(saved_beside).expect("nothing was dictated"))
}

#[test]
fn only_a_dictation_saved_before_the_count_goes_with_a_clearing() {
    let outcomes = [
        Saved::BeforeTheCount,
        Saved::BetweenCountAndHiding,
        Saved::DuringTheHiding,
        Saved::BetweenHidingAndDeleting,
        Saved::DuringTheDeleting,
        Saved::BetweenDeletingAndVacuum,
        Saved::DuringTheVacuum,
    ]
    .map(|saved| (saved, clear_with_a_dictation(saved, all())));
    let gone = Left {
        entry: false,
        recording: false,
    };
    assert_eq!(
        outcomes,
        [
            (Saved::BeforeTheCount, gone),
            (Saved::BetweenCountAndHiding, ALL_OF_IT),
            (Saved::DuringTheHiding, ALL_OF_IT),
            (Saved::BetweenHidingAndDeleting, ALL_OF_IT),
            (Saved::DuringTheDeleting, ALL_OF_IT),
            (Saved::BetweenDeletingAndVacuum, ALL_OF_IT),
            (Saved::DuringTheVacuum, ALL_OF_IT),
        ]
    );
}

/// A clearing of recordings only leaves every entry, and the recording of
/// one that came after its count.
#[test]
fn only_a_recording_saved_before_the_count_goes_with_a_clearing_of_recordings() {
    let recordings = ClearRequest {
        recordings_only: true,
        ..all()
    };
    let outcomes = [
        Saved::BeforeTheCount,
        Saved::BetweenCountAndHiding,
        Saved::BetweenHidingAndDeleting,
        Saved::BetweenDeletingAndVacuum,
    ]
    .map(|saved| (saved, clear_with_a_dictation(saved, recordings.clone())));
    let without_its_recording = Left {
        entry: true,
        recording: false,
    };
    assert_eq!(
        outcomes,
        [
            (Saved::BeforeTheCount, without_its_recording),
            (Saved::BetweenCountAndHiding, ALL_OF_IT),
            (Saved::BetweenHidingAndDeleting, ALL_OF_IT),
            (Saved::BetweenDeletingAndVacuum, ALL_OF_IT),
        ]
    );
}

#[test]
fn a_dictation_saved_during_undo_stays_beside_the_entries_that_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    for n in 0..3 {
        save(&history, &format!("handy-{n}.opus")).unwrap();
    }
    let (batch, _) = hide_counted(&history);
    let id = dictate_during(&history, move |history| {
        assert_eq!(history.undo_clearing(batch).unwrap().len(), 3);
    });
    assert_eq!(left(&history, id), ALL_OF_IT);
    assert_eq!(files(&history).len(), 4);
}

/// A clearing an earlier run left is finished at the next start, which
/// takes neither what was dictated after its count in that run nor what is
/// dictated while it is finished.
#[test]
fn a_clearing_finished_at_the_next_start_takes_no_dictation_saved_since() {
    let dir = tempfile::tempdir().unwrap();
    let before_the_quit = {
        let history = open(dir.path());
        save(&history, "handy-old.opus").unwrap();
        hide_counted(&history);
        dictate_as(&history, "handy-before-the-quit.opus")
    };
    let history = Arc::new(open(dir.path()));
    let id = dictate_during(&history, |history| {
        assert_eq!(history.finish_every_clearing().unwrap().deleted, 1);
    });
    assert_eq!(left(&history, id), ALL_OF_IT);
    assert!(before_the_quit < id);
    assert_eq!(
        files(&history),
        ["handy-before-the-quit.opus", RECORDING],
        "the entries left"
    );
    assert!(history
        .recordings_dir()
        .join("handy-before-the-quit.opus")
        .exists());
}

/// One round: four threads dictate while a fifth clears three times, each
/// taken back or finished as `seed` says. Afterwards exactly the
/// dictations up to the newest one a finished clearing counted are gone,
/// each with its recording.
fn round(seed: u64) {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    dictate_as(&history, "handy-first.opus");
    let stop = AtomicBool::new(false);
    let (saved, gone_up_to) = std::thread::scope(|scope| {
        let savers = [0, 1, 2, 3].map(|saver| {
            let (history, stop) = (&history, &stop);
            scope.spawn(move || {
                let mut saved = Vec::new();
                // One at least, so that every clearing has something to count.
                while saved.is_empty() || !stop.load(Ordering::SeqCst) {
                    // Writes go first, so four threads that never pause
                    // would hold up each of the clearing's steps for the
                    // ten seconds it waits at most.
                    wait_until("the clearing's step begins", || {
                        !history.write_turn.step_waits()
                    });
                    let name = format!("handy-{saver}-{}.opus", saved.len());
                    saved.push((dictate_as(history, &name), name));
                }
                saved
            })
        });
        let mut gone_up_to = 0;
        for clearing in 0..3 {
            let counted = history.count_to_clear(&all()).unwrap().newest;
            let Some(counted) = counted else { continue };
            let request = ClearRequest {
                counted_up_to: Some(counted),
                ..all()
            };
            let hidden = history.hide_for_clearing(&request).unwrap().unwrap();
            if seed >> clearing & 1 == 0 {
                history.undo_clearing(hidden.batch).unwrap();
            } else {
                history.finish_clearing(hidden.batch).unwrap();
                gone_up_to = counted;
            }
            if seed >> (3 + clearing) & 1 == 0 {
                history.give_space_back().unwrap();
            }
        }
        stop.store(true, Ordering::SeqCst);
        let saved: Vec<_> = savers
            .into_iter()
            .flat_map(|saver| saver.join().unwrap())
            .collect();
        (saved, gone_up_to)
    });
    let conn = history.get_connection().unwrap();
    for (id, name) in saved {
        let entry = HistoryManager::entry_if_there(&conn, id).unwrap().is_some();
        let recording = history.recordings_dir().join(&name).exists();
        let stays = id > gone_up_to;
        assert_eq!(
            (entry, recording),
            (stays, stays),
            "seed {seed}: dictation {id}, gone up to {gone_up_to}"
        );
    }
}

#[test]
fn four_threads_that_dictate_beside_clearings_lose_nothing() {
    // Finished and taken back in every order, with the space given back
    // after each.
    (0..8).for_each(round);
}

#[test]
#[ignore = "takes minutes: for a change to clearing History or to its turns"]
fn two_thousand_rounds_lose_nothing_either() {
    (0..2_000).for_each(round);
}
