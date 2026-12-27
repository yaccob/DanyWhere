//! Clearings of recordings only and of entries that overlap, each with its
//! own time and its own "Undo", in any order: every recording's file has an
//! entry that names it as there, and every such entry has its file.

use super::*;
use danywhere_core::history_entry::TranscribedWith;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

/// A time for "Undo" no test sees the end of; [`time_over`] ends one.
const LONG: Duration = Duration::from_secs(600);

fn recordings() -> ClearRequest {
    ClearRequest {
        recordings_only: true,
        ..all()
    }
}

fn open(dir: &std::path::Path) -> Arc<HistoryManager> {
    let history = HistoryManager::open_without_flushes(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    );
    Arc::new(history.unwrap())
}

/// Saves dictation `n` with its recording and, for every other one, the
/// audio of its spoken instruction; its id and its files.
fn dictate(history: &HistoryManager, n: usize) -> (i64, Vec<String>) {
    let file = format!("handy-{}.opus", 1_000 + n);
    let instruction = crate::history::spoken_instruction_file_name(&file);
    let made_with = TranscribedWith::default();
    let entry = history
        .save_entry(file.clone(), format!("text {n}"), false, None, made_with)
        .unwrap();
    let mut files = vec![file];
    if n.is_multiple_of(2) {
        let conn = history.connection_for_a_test().unwrap();
        conn.execute(
            "UPDATE transcription_history SET spoken_instruction_file = ?1 WHERE id = ?2",
            (&instruction, entry.id),
        )
        .unwrap();
        files.push(instruction);
    }
    for file in &files {
        fs::write(history.recordings_dir().join(file), "audio").unwrap();
    }
    (entry.id, files)
}

fn files_there(history: &HistoryManager) -> BTreeSet<String> {
    let files = fs::read_dir(history.recordings_dir()).unwrap();
    files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// The entries History shows, each with the files it names as there.
fn shown(history: &HistoryManager) -> BTreeMap<i64, Vec<String>> {
    let conn = history.get_connection().unwrap();
    let mut statement = conn
        .prepare(
            "SELECT id, file_name, spoken_instruction_file, recording_removed IS NULL
             FROM transcription_history",
        )
        .unwrap();
    let rows = statement
        .query_map([], |row| {
            let mut files: Vec<String> = vec![row.get(1)?];
            files.extend(row.get::<_, Option<String>>(2)?);
            if !row.get::<_, bool>(3)? {
                files.clear();
            }
            Ok((row.get(0)?, files))
        })
        .unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

/// What the thread of clearing `batch` does once its time is over, now.
fn time_over(clearings: &Clearings, batch: i64) {
    let due = clearings.waiting.lock().unwrap().remove(&batch);
    assert!(due.is_some(), "taken back or finished before");
    finish(&clearings.history, batch);
}

/// Clears the recordings, then the `entries`; the recordings' time ends
/// first, and the entries come back.
fn recordings_then(entries: impl Fn(&[i64]) -> ClearRequest) {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let ids: Vec<i64> = (0..4).map(|n| dictate(&history, n).0).collect();
    let (clearings, _) = clearings(&history, LONG);
    let first = clearings.clear(&recordings()).unwrap().unwrap();
    let second = clearings.clear(&entries(&ids)).unwrap().unwrap();
    // One that came in between keeps its recording.
    let (new, its_files) = dictate(&history, 4);
    time_over(&clearings, first.batch);
    assert_eq!(clearings.undo(second.batch).unwrap(), second.count);
    let mut expected: BTreeMap<i64, Vec<String>> = ids.iter().map(|id| (*id, vec![])).collect();
    expected.insert(new, its_files.clone());
    assert_eq!(shown(&history), expected);
    assert_eq!(files_there(&history), BTreeSet::from_iter(its_files));
    assert!(history.clearings_waiting().unwrap().is_empty());
}

#[test]
fn recordings_cleared_before_everything_are_gone_when_the_entries_come_back() {
    recordings_then(|_| all());
}

#[test]
fn recordings_cleared_before_some_entries_are_gone_when_those_come_back() {
    recordings_then(|ids| ClearRequest {
        scope: ClearScope::Entries {
            ids: ids[1..3].to_vec(),
        },
        ..all()
    });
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

/// An entry not deleted for good, as it should be.
struct Kept {
    /// Its files; none once a clearing of recordings deleted them.
    files: Vec<String>,
    /// The clearing that hides it.
    hidden_by: Option<i64>,
    /// The clearing that took its recording and may still give it back.
    recording_with: Option<i64>,
}

/// How often what the sequences are about happened.
#[derive(Debug, Default)]
struct Seen {
    /// Recordings deleted for good while a clearing hid their entries.
    under_hidden: usize,
    /// Entries that came back without the recording deleted meanwhile.
    back_without: usize,
    recordings_back: usize,
    restarts_with_one_waiting: usize,
}

struct World {
    dir: tempfile::TempDir,
    history: Arc<HistoryManager>,
    entries: BTreeMap<i64, Kept>,
    /// The clearings that wait, each with whether it took recordings only.
    waiting: Vec<(i64, bool)>,
    made: usize,
    log: Vec<String>,
    seen: Seen,
}

impl World {
    fn dictate(&mut self) {
        let (id, files) = dictate(&self.history, self.made);
        self.made += 1;
        self.log.push(format!("entry {id}"));
        let kept = Kept {
            files,
            hidden_by: None,
            recording_with: None,
        };
        assert!(self.entries.insert(id, kept).is_none(), "an id used again");
    }

    fn clear(&mut self, dice: &mut Dice) {
        let recordings_only = dice.below(2) == 0;
        let scope = match dice.below(3) {
            0 => ClearScope::All,
            _ => ClearScope::Entries {
                ids: (self.entries.keys().copied())
                    .filter(|_| dice.below(2) == 0)
                    .collect(),
            },
        };
        let wanted: Vec<i64> = (self.entries.iter())
            .filter(|(id, _)| match &scope {
                ClearScope::Entries { ids } => ids.contains(id),
                _ => true,
            })
            .filter(|(_, kept)| kept.hidden_by.is_none())
            .filter(|(_, kept)| {
                !recordings_only || (kept.recording_with.is_none() && !kept.files.is_empty())
            })
            .map(|(id, _)| *id)
            .collect();
        let request = ClearRequest {
            scope,
            recordings_only,
            ..all()
        };
        let cleared = self.history.hide_with_ids(&request).unwrap();
        let took = cleared.as_ref().map_or(&[][..], |(_, ids)| ids);
        assert_eq!(took, wanted, "{:?}", self.log);
        let Some((cleared, ids)) = cleared else {
            return;
        };
        let batch = cleared.batch;
        (self.log).push(format!("{batch}: recordings {recordings_only}, {ids:?}"));
        for id in ids {
            let kept = self.entries.get_mut(&id).unwrap();
            match recordings_only {
                true => kept.recording_with = Some(batch),
                false => kept.hidden_by = Some(batch),
            }
        }
        self.waiting.push((batch, recordings_only));
    }

    /// "Undo" of one that waits.
    fn undo(&mut self, dice: &mut Dice) {
        let (batch, _) = self.waiting.remove(dice.below(self.waiting.len()));
        self.log.push(format!("undo {batch}"));
        self.history.undo_clearing(batch).unwrap();
        for kept in self.entries.values_mut() {
            if kept.recording_with == Some(batch) {
                kept.recording_with = None;
                self.seen.recordings_back += 1;
            }
            if kept.hidden_by == Some(batch) {
                kept.hidden_by = None;
                self.seen.back_without += usize::from(kept.files.is_empty());
            }
        }
    }

    /// The time of one that waits is over; mostly the oldest one's.
    fn time_over(&mut self, dice: &mut Dice) {
        let at = match dice.below(3) {
            0 => dice.below(self.waiting.len()),
            _ => 0,
        };
        let (batch, _) = self.waiting.remove(at);
        self.log.push(format!("time over {batch}"));
        assert_eq!(self.history.finish_clearing(batch).unwrap().left, 0);
        self.gone(batch);
    }

    fn gone(&mut self, batch: i64) {
        self.entries.retain(|_, kept| kept.hidden_by != Some(batch));
        for kept in self.entries.values_mut() {
            if kept.recording_with == Some(batch) {
                kept.recording_with = None;
                kept.files.clear();
                self.seen.under_hidden += usize::from(kept.hidden_by.is_some());
            }
        }
    }

    /// The app ends, by a quit or a crash, and starts again.
    fn restart(&mut self, quit: bool) {
        self.log.push(format!("restart, quit {quit}"));
        self.seen.restarts_with_one_waiting += usize::from(!self.waiting.is_empty());
        if quit {
            self.history.finish_every_clearing().unwrap();
        }
        self.history = open(self.dir.path());
        self.history.finish_every_clearing().unwrap();
        for (batch, _) in std::mem::take(&mut self.waiting) {
            self.gone(batch);
        }
        let made = self.history.keep_recordings_without_entry().unwrap();
        assert!(made.is_empty(), "a recording without entry: {:?}", self.log);
    }

    /// History and its folder hold what the model says.
    fn look(&self) {
        let expected: BTreeMap<i64, Vec<String>> = (self.entries.iter())
            .filter(|(_, kept)| kept.hidden_by.is_none())
            .map(|(id, kept)| match kept.recording_with {
                Some(_) => (*id, vec![]),
                None => (*id, kept.files.clone()),
            })
            .collect();
        assert_eq!(shown(&self.history), expected, "{:?}", self.log);
        // The files of what may still come back wait with it.
        let files = self.entries.values().flat_map(|kept| kept.files.clone());
        let files: BTreeSet<String> = files.collect();
        assert_eq!(files_there(&self.history), files, "{:?}", self.log);
        let waiting: Vec<i64> = self.waiting.iter().map(|(batch, _)| *batch).collect();
        assert_eq!(self.history.clearings_waiting().unwrap(), waiting);
    }

    fn run(seed: u64) -> Seen {
        let mut dice = Dice((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let dir = tempfile::tempdir().unwrap();
        let mut world = Self {
            history: open(dir.path()),
            dir,
            entries: BTreeMap::new(),
            waiting: Vec::new(),
            made: 0,
            log: vec![format!("seed {seed}")],
            seen: Seen::default(),
        };
        (0..3).for_each(|_| world.dictate());
        for _ in 0..30 {
            match dice.below(16) {
                0..=2 => world.dictate(),
                3..=8 => world.clear(&mut dice),
                9..=11 if !world.waiting.is_empty() => world.undo(&mut dice),
                12..=14 if !world.waiting.is_empty() => world.time_over(&mut dice),
                15 => {
                    let quit = dice.below(2) == 0;
                    world.restart(quit);
                }
                _ => continue,
            }
            world.look();
        }
        // Nothing waits any more: what is there names what is there.
        world.restart(true);
        world.look();
        let named: BTreeSet<String> = shown(&world.history).into_values().flatten().collect();
        assert_eq!(files_there(&world.history), named, "{:?}", world.log);
        world.seen
    }
}

fn sequences(seeds: std::ops::Range<u64>) {
    let mut all = Seen::default();
    for seen in seeds.map(World::run) {
        all.under_hidden += seen.under_hidden;
        all.back_without += seen.back_without;
        all.recordings_back += seen.recordings_back;
        all.restarts_with_one_waiting += seen.restarts_with_one_waiting;
    }
    println!("{all:?}");
    for happened in [
        all.under_hidden,
        all.back_without,
        all.recordings_back,
        all.restarts_with_one_waiting,
    ] {
        assert!(happened > 0, "{all:?}");
    }
}

#[test]
fn any_sequence_leaves_each_recording_with_an_entry_that_names_it() {
    sequences(0..40);
}

#[test]
#[ignore = "takes long: for a change to the clearings"]
fn many_more_sequences_do_too() {
    sequences(40..1_000);
}
