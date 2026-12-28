//! Clearing again after an "Undo": the new clearing has its own whole time,
//! an "Undo" of an earlier one never reaches it, and nothing goes that
//! nobody cleared; at last whole sequences against a plain model.

use super::*;
use danywhere_core::history_entry::TranscribedWith;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

/// A time for "Undo" no test sees the end of.
const LONG: Duration = Duration::from_secs(600);

/// Runs `test` with a time for "Undo" that is over soon, and again with a
/// longer one where the computer was too busy to take a clearing back
/// within it (`None`).
fn soon_over(test: impl Fn(Duration) -> Option<()>) {
    let times = [300, 1_200, 4_800, 19_200].map(Duration::from_millis);
    assert!(
        times.into_iter().any(|time| test(time).is_some()),
        "no \"Undo\" came within its time"
    );
}

fn only(ids: &[i64]) -> ClearRequest {
    ClearRequest {
        scope: ClearScope::Entries { ids: ids.to_vec() },
        ..all()
    }
}

/// Clears what `request` takes and takes it back; its number, or `None`
/// where that came too late.
fn cleared_and_back(clearings: &Clearings, request: &ClearRequest) -> Option<i64> {
    let cleared = clearings.clear(request).unwrap().unwrap();
    (clearings.undo(cleared.batch).unwrap() == cleared.count).then_some(cleared.batch)
}

/// Waits until the time of every clearing is over but of the `still` ones
/// that have [`LONG`]: each one's thread holds `waiting` until it ends.
fn earlier_times_over(clearings: &Clearings, still: usize) {
    let waited = Instant::now();
    while Arc::strong_count(&clearings.waiting) > 1 + still {
        assert!(waited.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `before` clears some of three entries and takes them back; everything
/// cleared then can be taken back after the times of those before are over.
fn then_everything(before: impl Fn(&Clearings, [i64; 3]) -> Option<()>) {
    soon_over(|time| {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        let ids = ["a", "b", "c"].map(|text| add(&history, text));
        let (mut clearings, _) = clearings(&history, time);
        before(&clearings, ids)?;
        let there = count(&history);
        clearings.undo_for = LONG;
        let last = clearings.clear(&all()).unwrap().unwrap();
        earlier_times_over(&clearings, 1);
        assert_eq!(
            history.clearings_waiting().unwrap(),
            [last.batch],
            "it waits for its own time"
        );
        assert_eq!(i64::from(clearings.undo(last.batch).unwrap()), there);
        assert_eq!(count(&history), there);
        Some(())
    });
}

#[test]
fn everything_cleared_again_after_an_undo_has_its_whole_time() {
    then_everything(|clearings, _| cleared_and_back(clearings, &all()).map(|_| ()));
}

#[test]
fn everything_cleared_after_one_entry_came_back_has_its_whole_time() {
    then_everything(|clearings, [a, ..]| cleared_and_back(clearings, &only(&[a])).map(|_| ()));
}

#[test]
fn everything_cleared_after_two_entries_came_back_has_its_whole_time() {
    for newest_first in [true, false] {
        then_everything(|clearings, [a, b, _]| {
            let mut taken = [a, b].map(|id| clearings.clear(&only(&[id])).unwrap().unwrap().batch);
            if newest_first {
                taken.reverse();
            }
            taken
                .into_iter()
                .all(|batch| clearings.undo(batch).unwrap() == 1)
                .then_some(())
        });
    }
}

#[test]
fn everything_cleared_several_times_in_a_row_has_its_whole_time() {
    then_everything(|clearings, [a, b, _]| {
        for request in [all(), only(&[b]), all(), only(&[a, b]), all()] {
            cleared_and_back(clearings, &request)?;
        }
        Some(())
    });
}

/// As `HistoryManager::delete_entry` does it, between the two.
#[test]
fn everything_cleared_after_an_entry_deleted_at_once_has_its_whole_time() {
    then_everything(|clearings, [a, ..]| {
        cleared_and_back(clearings, &all())?;
        let history = &clearings.history;
        let deleted = history.hide_for_clearing(&only(&[a])).unwrap().unwrap();
        assert_eq!(history.finish_clearing(deleted.batch).unwrap().deleted, 1);
        Some(())
    });
}

#[test]
fn everything_cleared_after_an_undo_that_failed_first_has_its_whole_time() {
    then_everything(|clearings, [a, ..]| {
        let history = &clearings.history;
        let batch = clearings.clear(&only(&[a])).unwrap().unwrap().batch;
        stand_in_its_place(history, a);
        if clearings.undo(batch).is_ok() {
            return None;
        }
        let conn = history.connection_for_a_test().unwrap();
        conn.execute("DELETE FROM transcription_history WHERE id = ?1", [a])
            .unwrap();
        (clearings.undo(batch).unwrap() == 1).then_some(())
    });
}

/// The new clearing ends too, after its own time.
#[test]
fn a_clearing_after_an_undo_ends_with_its_own_time() {
    soon_over(|time| {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        add(&history, "a");
        let (clearings, _) = clearings(&history, time);
        cleared_and_back(&clearings, &all())?;
        std::thread::sleep(time / 2);
        let cleared = Instant::now();
        clearings.clear(&all()).unwrap().unwrap();
        while !history.clearings_waiting().unwrap().is_empty() {
            assert!(cleared.elapsed() < time + Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            cleared.elapsed() >= time,
            "deleted after {:?} of {time:?}",
            cleared.elapsed()
        );
        Some(())
    });
}

/// Whatever became of the earlier clearing, its "Undo", still in a window,
/// takes nothing else back and leaves the new one its time.
#[test]
fn an_undo_of_an_earlier_clearing_takes_nothing_else_back() {
    for came_back in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        let a = add(&history, "a");
        let (mut clearings, _) = clearings(&history, LONG);
        let earlier = if came_back {
            cleared_and_back(&clearings, &only(&[a])).unwrap()
        } else {
            clearings.undo_for = Duration::from_millis(1);
            let batch = clearings.clear(&all()).unwrap().unwrap().batch;
            earlier_times_over(&clearings, 0);
            batch
        };
        add(&history, "b");
        let there = count(&history);
        clearings.undo_for = LONG;
        let last = clearings.clear(&all()).unwrap().unwrap();
        assert_eq!(
            clearings.undo(earlier).unwrap(),
            0,
            "came back: {came_back}"
        );
        assert_eq!(count(&history), 0);
        assert_eq!(i64::from(clearings.undo(last.batch).unwrap()), there);
    }
}

/// The start finishes what the run before left, page by page, while the
/// person may clear already: no clearing gets a number that is being
/// finished.
#[test]
fn a_clearing_after_a_start_has_another_number_than_the_ones_finished_there() {
    let dir = tempfile::tempdir().unwrap();
    let before = history(dir.path());
    add(&before, "a");
    let left = before.hide_for_clearing(&all()).unwrap().unwrap();
    drop(before);
    let history = history(dir.path());
    let (clearings, _) = clearings(&history, LONG);
    clearings.at_start();
    assert!(history.clearings_waiting().unwrap().is_empty());
    add(&history, "b");
    let new = clearings.clear(&all()).unwrap().unwrap();
    assert_ne!(new.batch, left.batch);
}

/// Saves a dictation as the app does, with its recording's file; its id.
fn dictate(history: &HistoryManager, name: &str) -> i64 {
    let file = format!("handy-{name}.wav");
    fs::write(history.recordings_dir().join(&file), name).unwrap();
    let made_with = TranscribedWith::default();
    let entry = history.save_entry(file, name.into(), false, None, made_with);
    entry.unwrap().id
}

#[test]
fn dictations_saved_while_history_is_cleared_and_brought_back_stay() {
    let dir = tempfile::tempdir().unwrap();
    let history = quick(dir.path());
    let mut saved: Vec<i64> = (0..5)
        .map(|n| dictate(&history, &format!("a{n}")))
        .collect();
    let (clearings, told) = clearings(&history, LONG);
    let meanwhile = std::thread::scope(|scope| {
        let dictations =
            scope.spawn(|| Vec::from_iter((0..60).map(|n| dictate(&history, &format!("b{n}")))));
        while !dictations.is_finished() {
            let newest = clearings.history.count_to_clear(&all()).unwrap().newest;
            let counted = ClearRequest {
                counted_up_to: newest,
                ..all()
            };
            cleared_and_back(&clearings, &counted).expect("within its time");
        }
        dictations.join().unwrap()
    });
    saved.extend(meanwhile);
    told.lock().unwrap().clear();
    let shown = saved[30];
    let counted = ClearRequest {
        counted_up_to: Some(shown),
        ..all()
    };
    clearings.clear(&counted).unwrap().unwrap();
    clearings.finish_all();
    assert_eq!(*told.lock().unwrap(), saved[..=30]);
    assert_eq!(
        count(&history),
        65 - 31,
        "those after the counted ones stay"
    );
}

fn quick(dir: &std::path::Path) -> Arc<HistoryManager> {
    let history = HistoryManager::open_without_flushes(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .unwrap();
    crate::history_clear::complete_mirrors(&history.connection_for_a_test().unwrap()).unwrap();
    Arc::new(history)
}

/// xorshift64*: the same numbers on every system and every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % limit
    }
}

/// An entry nobody has deleted for good.
struct Kept {
    text: String,
    saved: bool,
    timestamp: i64,
    recording: bool,
}

/// A clearing neither taken back nor finished, as the window has it.
struct Cleared {
    handle: usize,
    ids: Vec<i64>,
    recordings_only: bool,
    /// Its time isn't over before this.
    until: Instant,
}

/// What went wrong, and how often each thing worth a look happened.
#[derive(Default, Debug)]
struct Found {
    /// Entries nobody deleted that are gone or changed, or that a clearing
    /// took without being asked to.
    others: Vec<String>,
    /// Clearings deleted for good before their time was over.
    too_early: Vec<String>,
    /// Clearings an "Undo" of another one brought back.
    wrong_undo: Vec<String>,
    looked_at: usize,
    came_back: usize,
    finished: usize,
    refused: usize,
}

struct World {
    dir: tempfile::TempDir,
    history: Arc<HistoryManager>,
    clearings: Clearings,
    told: Arc<Mutex<Vec<i64>>>,
    entries: BTreeMap<i64, Kept>,
    waiting: Vec<Cleared>,
    /// The clearings of this run, each with its number.
    numbers: Vec<(usize, i64)>,
    made: usize,
    seed: u64,
    found: Found,
}

impl World {
    fn new(seed: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let history = quick(dir.path());
        let (clearings, told) = clearings(&history, LONG);
        Self {
            dir,
            history,
            clearings,
            told,
            entries: BTreeMap::new(),
            waiting: Vec::new(),
            numbers: Vec::new(),
            made: 0,
            seed,
            found: Found::default(),
        }
    }

    fn ids(&self, sql: &str) -> BTreeSet<i64> {
        let conn = self.history.get_connection().unwrap();
        let mut statement = conn.prepare(sql).unwrap();
        let ids = statement.query_map([], |row| row.get(0)).unwrap();
        ids.collect::<rusqlite::Result<_>>().unwrap()
    }

    /// The entries History shows: text, ★ and whether the recording is there.
    fn shown(&self) -> BTreeMap<i64, (String, bool, bool)> {
        let conn = self.history.get_connection().unwrap();
        let mut statement = conn
            .prepare(
                "SELECT id, transcription_text, saved, recording_removed IS NULL
                 FROM transcription_history",
            )
            .unwrap();
        let rows = statement
            .query_map([], |row| {
                Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?)))
            })
            .unwrap();
        rows.collect::<rusqlite::Result<_>>().unwrap()
    }

    fn file_there(&self, id: i64) -> bool {
        let file = format!("handy-{}.wav", self.entries[&id].text);
        self.history.recordings_dir().join(file).is_file()
    }

    fn dictate(&mut self, dice: &mut Dice) {
        self.made += 1;
        let text = format!("s{}n{}", self.seed, self.made);
        let id = dictate(&self.history, &text);
        let saved = dice.below(4) == 0;
        let timestamp = if dice.below(3) == 0 { 1_000 } else { 2_000_000 };
        let conn = self.history.connection_for_a_test().unwrap();
        conn.execute(
            "UPDATE transcription_history SET saved = ?1, timestamp = ?2 WHERE id = ?3",
            (saved, timestamp, id),
        )
        .unwrap();
        let kept = Kept {
            text,
            saved,
            timestamp,
            recording: true,
        };
        assert!(self.entries.insert(id, kept).is_none(), "an id used again");
    }

    fn away(&self) -> BTreeSet<i64> {
        let hiding = self.waiting.iter().filter(|c| !c.recordings_only);
        hiding.flat_map(|c| c.ids.iter().copied()).collect()
    }

    fn clear(&mut self, dice: &mut Dice) {
        // One of recordings only stands alone here: the window offers the
        // "Undo" of the latest clearing only.
        if self.waiting.iter().any(|c| c.recordings_only) {
            return self.undo_latest();
        }
        let here: Vec<i64> = {
            let away = self.away();
            let ids = self.entries.keys().copied();
            ids.filter(|id| !away.contains(id)).collect()
        };
        let scope = match dice.below(4) {
            0 => ClearScope::OlderThan { before: 1_500 },
            1 if !here.is_empty() => ClearScope::Entries {
                ids: vec![here[dice.below(here.len())]],
            },
            2 => ClearScope::Entries {
                ids: here
                    .iter()
                    .copied()
                    .filter(|_| dice.below(2) == 0)
                    .collect(),
            },
            _ => ClearScope::All,
        };
        let mut request = ClearRequest {
            scope,
            include_saved: dice.below(2) == 0,
            recordings_only: self.waiting.is_empty() && dice.below(5) == 0,
            counted_up_to: None,
        };
        if dice.below(2) == 0 {
            // The question counts, and a dictation ends before the answer.
            request.counted_up_to = self.history.count_to_clear(&request).unwrap().newest;
            self.dictate(dice);
        }
        let away = self.away();
        let wanted: Vec<i64> = self
            .entries
            .iter()
            .filter(|(id, _)| !away.contains(id))
            .filter(|(id, kept)| match &request.scope {
                ClearScope::All => true,
                ClearScope::OlderThan { before } => kept.timestamp < *before,
                ClearScope::Entries { ids } => ids.contains(id),
            })
            .filter(|(_, kept)| request.include_saved || !kept.saved)
            .filter(|(_, kept)| !request.recordings_only || kept.recording)
            .filter(|(id, _)| request.counted_up_to.is_none_or(|newest| **id <= newest))
            .map(|(id, _)| *id)
            .collect();
        self.clearings.undo_for = match dice.below(2) {
            0 => MOST_OF_A_SEQUENCE,
            _ => Duration::from_millis(5 + dice.below(60) as u64),
        };
        self.told.lock().unwrap().clear();
        let until = Instant::now() + self.clearings.undo_for;
        let cleared = self.clearings.clear(&request).unwrap();
        let took = std::mem::take(&mut *self.told.lock().unwrap());
        if took != wanted {
            let what = format!(
                "seed {}: {request:?} took {took:?}, not {wanted:?}",
                self.seed
            );
            self.found.others.push(what);
        }
        if let Some(cleared) = cleared {
            let handle = self.numbers.last().map_or(0, |(handle, _)| handle + 1);
            self.numbers.push((handle, cleared.batch));
            self.waiting.push(Cleared {
                handle,
                ids: took,
                recordings_only: request.recordings_only,
                until,
            });
        }
    }

    /// "Undo" of the clearing the window shows last, or a late one of the
    /// last there was.
    fn undo_latest(&mut self) {
        let waits = self.waiting.last().map(|cleared| cleared.handle);
        if let Some(handle) = waits.or(self.numbers.last().map(|(handle, _)| *handle)) {
            self.undo(handle);
        }
    }

    fn undo(&mut self, handle: usize) {
        let number = self.numbers.iter().find(|(of, _)| *of == handle).unwrap().1;
        let count = self.clearings.undo(number).unwrap() as usize;
        let now = Instant::now();
        let shown = self.shown();
        let (back, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|c| {
                let is_back = |id| shown.get(id).is_some_and(|e| !c.recordings_only || e.2);
                c.ids.iter().all(is_back)
            });
        self.waiting = waiting;
        let handles: Vec<usize> = back.iter().map(|c| c.handle).collect();
        let what = format!(
            "seed {}: \"Undo\" of {handle} brought {handles:?} back",
            self.seed
        );
        if handles.iter().any(|of| *of != handle)
            || count != back.iter().map(|c| c.ids.len()).sum::<usize>()
        {
            self.found.wrong_undo.push(what);
        } else if handles == [handle] {
            self.found.came_back += 1;
        } else if let Some(own) = self.waiting.iter_mut().find(|c| c.handle == handle) {
            if now < own.until {
                own.until = now;
                self.found.too_early.push(what);
            }
        } else {
            self.found.refused += 1;
        }
    }

    /// One entry deleted for good at once, as `HistoryManager::delete_entry`
    /// does it.
    fn delete_one(&mut self, dice: &mut Dice) {
        let away = self.away();
        let here = self.entries.keys().filter(|id| !away.contains(id));
        let here: Vec<i64> = here.copied().collect();
        if here.is_empty() || self.waiting.iter().any(|c| c.recordings_only) {
            return;
        }
        let id = here[dice.below(here.len())];
        let hidden = self.history.hide_for_clearing(&only(&[id])).unwrap();
        self.history.finish_clearing(hidden.unwrap().batch).unwrap();
        self.entries.remove(&id);
    }

    fn gone(&mut self, cleared: &Cleared) {
        for id in &cleared.ids {
            if cleared.recordings_only {
                self.entries.get_mut(id).unwrap().recording = false;
            } else {
                self.entries.remove(id);
            }
        }
    }

    /// The app ends, by a quit or a crash, and starts again.
    fn restart(&mut self, quit: bool) {
        if quit {
            self.clearings.finish_all();
        } else {
            self.clearings.waiting.lock().unwrap().clear();
        }
        self.settle();
        self.history = quick(self.dir.path());
        (self.clearings, self.told) = clearings(&self.history, LONG);
        self.clearings.at_start();
        self.settle();
        for cleared in std::mem::take(&mut self.waiting) {
            self.gone(&cleared);
        }
        self.numbers.clear();
    }

    /// Until none of its steps runs.
    fn settle(&self) {
        while self.clearings.steps.load(Ordering::SeqCst) > 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// History holds what the model says.
    fn look(&mut self) {
        let hidden = self.ids("SELECT id FROM history_clear_entries");
        let recordings = self.ids("SELECT entry_id FROM history_clear_recordings");
        for mut cleared in std::mem::take(&mut self.waiting) {
            let from = if cleared.recordings_only {
                &recordings
            } else {
                &hidden
            };
            let held = cleared.ids.iter().all(|id| from.contains(id));
            let with_its_files = cleared
                .ids
                .iter()
                .all(|id| !self.entries[id].recording || self.file_there(*id));
            let now = Instant::now();
            if !(held && with_its_files) && now < cleared.until {
                cleared.until = now;
                self.found.too_early.push(format!(
                    "seed {}: clearing {} of {:?} was deleted before its time",
                    self.seed, cleared.handle, cleared.ids
                ));
            }
            if held {
                self.waiting.push(cleared);
            } else {
                self.found.finished += 1;
                self.gone(&cleared);
            }
        }
        let away = self.away();
        let shown = self.shown();
        let without_recording: BTreeSet<i64> = {
            let of = self.waiting.iter().filter(|c| c.recordings_only);
            of.flat_map(|c| c.ids.iter().copied()).collect()
        };
        let mut wrong = Vec::new();
        for (id, kept) in self.entries.iter().filter(|(id, _)| !away.contains(id)) {
            let recording = kept.recording && !without_recording.contains(id);
            let as_it_was = (kept.text.clone(), kept.saved, recording);
            self.found.looked_at += 1;
            if shown.get(id) != Some(&as_it_was) || (recording && !self.file_there(*id)) {
                wrong.push(*id);
            }
        }
        for id in wrong {
            let what = format!("seed {}: entry {id} is {:?}", self.seed, shown.get(&id));
            self.found.others.push(what);
            self.entries.remove(&id);
        }
        for id in shown.keys() {
            if away.contains(id) || !self.entries.contains_key(id) {
                let what = format!("seed {}: entry {id} came back by itself", self.seed);
                self.found.wrong_undo.push(what);
            }
        }
    }

    fn run(seed: u64) -> Found {
        let mut dice = Dice((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut world = Self::new(seed);
        for _ in 0..3 {
            world.dictate(&mut dice);
        }
        for _ in 0..30 {
            match dice.below(20) {
                0..=3 => world.dictate(&mut dice),
                4..=9 => world.clear(&mut dice),
                10..=13 => world.undo_latest(),
                14 if !world.numbers.is_empty() => {
                    let any = dice.below(world.numbers.len());
                    world.undo(world.numbers[any].0);
                }
                15 => world.delete_one(&mut dice),
                18 => world.restart(true),
                19 => world.restart(false),
                _ => std::thread::sleep(Duration::from_millis(5 + dice.below(60) as u64)),
            }
            world.look();
        }
        // What still can comes back, and the rest is as it was.
        let waited = Instant::now();
        while let Some(last) = world.waiting.last().map(|cleared| cleared.handle) {
            assert!(waited.elapsed() < Duration::from_secs(60), "seed {seed}");
            world.undo(last);
            world.look();
            std::thread::sleep(Duration::from_millis(1));
        }
        world.found
    }
}

/// A time for "Undo" that a sequence seldom sees the end of; each one's
/// thread lives that long, and a process has only so many.
const MOST_OF_A_SEQUENCE: Duration = Duration::from_secs(4);

/// How many sequences run, and on how many threads.
const SEQUENCES: u64 = 80;
const THREADS: u64 = 8;

/// Clearing, deleting one entry, "Undo", dictating and restarts in any
/// order: an entry nobody deleted stays as it was, a clearing can be taken
/// back for its whole time, and "Undo" takes back its own clearing only.
#[test]
fn any_sequence_takes_only_what_was_cleared_and_no_earlier_than_its_time() {
    let found: Vec<Found> = std::thread::scope(|scope| {
        let of_thread = |thread| {
            (thread..SEQUENCES)
                .step_by(THREADS as usize)
                .map(World::run)
        };
        let threads: Vec<_> = (0..THREADS)
            .map(|thread| scope.spawn(move || Vec::from_iter(of_thread(thread))))
            .collect();
        let found = threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap());
        found.collect()
    });
    let wrong = |of: fn(&Found) -> &Vec<String>| Vec::from_iter(found.iter().flat_map(of));
    let seen = |of: fn(&Found) -> usize| found.iter().map(of).sum::<usize>();
    let others = wrong(|f| &f.others);
    let too_early = wrong(|f| &f.too_early);
    let wrong_undo = wrong(|f| &f.wrong_undo);
    let report = format!(
        "{SEQUENCES} sequences: {} times an entry nobody deleted looked at, {} clearings taken \
         back, {} finished, {} late \"Undo\"s refused; wrong with other entries {} {:?}, \
         clearings deleted too early {} {:?}, wrong \"Undo\"s {} {:?}",
        seen(|f| f.looked_at),
        seen(|f| f.came_back),
        seen(|f| f.finished),
        seen(|f| f.refused),
        others.len(),
        others.first(),
        too_early.len(),
        too_early.first(),
        wrong_undo.len(),
        wrong_undo.first(),
    );
    println!("{report}");
    assert!(
        others.is_empty() && too_early.is_empty() && wrong_undo.is_empty(),
        "{report}"
    );
    for happened in [
        seen(|f| f.came_back),
        seen(|f| f.finished),
        seen(|f| f.refused),
    ] {
        assert!(happened > 0, "{report}");
    }
}
