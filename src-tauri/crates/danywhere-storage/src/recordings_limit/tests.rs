use super::*;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_clear::{ClearRequest, ClearScope};
use danywhere_core::history_keep::HistoryKeepFor;
use rusqlite::params;
use std::collections::BTreeSet;
use std::fs;
use std::sync::{Arc, Mutex};

const MB: u64 = 1_000_000;
const DAY: i64 = 24 * 60 * 60;
const T0: i64 = 1_790_000_000;

/// History in a folder of its own, with a limit the test chooses.
struct Open {
    _dir: tempfile::TempDir,
    history: HistoryManager,
    limit: Arc<Mutex<RecordingStorageLimit>>,
}

fn open() -> Open {
    let dir = tempfile::tempdir().expect("temp dir");
    let limit = Arc::new(Mutex::new(RecordingStorageLimit::Unlimited));
    let history =
        HistoryManager::open_without_flushes(dir.path(), Arc::new(RecordingSink::default()), {
            let limit = Arc::clone(&limit);
            Arc::new(move || *limit.lock().unwrap())
        })
        .expect("open history");
    Open {
        _dir: dir,
        history,
        limit,
    }
}

impl Open {
    /// An entry made at `timestamp` whose recording takes `bytes` (sparse:
    /// only its size counts); its id. `source`: a transcribed file's name.
    fn entry(&self, timestamp: i64, bytes: u64, saved: bool, source: Option<&str>) -> i64 {
        let conn = self.history.connection_for_a_test().unwrap();
        conn.execute(
            "INSERT INTO transcription_history
                (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES ('', ?1, ?2, 't', 'the text', ?3)",
            params![timestamp, saved, source],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE transcription_history SET file_name = ?1 WHERE id = ?2",
            params![file_of(id), id],
        )
        .unwrap();
        self.file(&file_of(id), bytes);
        id
    }

    fn dictation(&self, timestamp: i64, bytes: u64) -> i64 {
        self.entry(timestamp, bytes, false, None)
    }

    fn file(&self, name: &str, bytes: u64) {
        fs::File::create(self.history.recordings_dir().join(name))
            .and_then(|file| file.set_len(bytes))
            .expect("write recording");
    }

    fn has_file(&self, id: i64) -> bool {
        self.history.recordings_dir().join(file_of(id)).exists()
    }

    fn files(&self) -> BTreeSet<String> {
        fs::read_dir(self.history.recordings_dir())
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// Each entry's id, text and mark for a removed recording.
    fn rows(&self) -> Vec<(i64, String, Option<String>)> {
        let conn = self.history.connection_for_a_test().unwrap();
        let mut statement = conn
            .prepare(
                "SELECT id, transcription_text, recording_removed
                 FROM transcription_history ORDER BY id",
            )
            .unwrap();
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn count(&self, limit: RecordingStorageLimit) -> RecordingsOverLimit {
        self.history.count_over_limit(limit).expect("count")
    }

    /// Chooses `limit` as the settings do: stored, then applied.
    fn choose(&self, limit: RecordingStorageLimit) {
        *self.limit.lock().unwrap() = limit;
        self.history.apply_storage_limit().expect("apply the limit");
    }

    fn hide(&self, id: i64) -> i64 {
        self.history
            .hide_for_clearing(&ClearRequest {
                scope: ClearScope::Entries { ids: vec![id] },
                include_saved: true,
                recordings_only: false,
                counted_up_to: None,
            })
            .unwrap()
            .expect("hidden")
            .batch
    }
}

fn file_of(id: i64) -> String {
    format!("handy-{id}.opus")
}

fn over(recordings: u32, oldest: i64) -> RecordingsOverLimit {
    RecordingsOverLimit {
        recordings,
        oldest: Some(oldest),
    }
}

const NOTHING: RecordingsOverLimit = RecordingsOverLimit {
    recordings: 0,
    oldest: None,
};

#[test]
fn counting_names_what_goes_and_touches_nothing() {
    let h = open();
    // The oldest by its time, not by its id.
    let second = h.dictation(T0 + 20, 60 * MB);
    let oldest = h.dictation(T0 + 10, 60 * MB);
    let newest = h.dictation(T0 + 30, 60 * MB);
    let (files, rows) = (h.files(), h.rows());

    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(2, T0 + 10));
    assert_eq!(h.count(RecordingStorageLimit::Mb500), NOTHING);
    assert_eq!(h.count(RecordingStorageLimit::Unlimited), NOTHING);

    assert_eq!((h.files(), h.rows()), (files, rows));
    h.choose(RecordingStorageLimit::Mb100);
    assert!(!h.has_file(second) && !h.has_file(oldest) && h.has_file(newest));
    // The entries and their texts stay.
    assert!(h.rows().iter().all(|(_, text, _)| text == "the text"));
    assert_eq!(h.rows().len(), 3);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
}

#[test]
fn exactly_at_the_limit_nothing_goes_and_a_byte_more_takes_the_oldest() {
    let h = open();
    h.dictation(T0, 40 * MB);
    h.dictation(T0 + 1, 60 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
    h.dictation(T0 + 2, 1);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0));
}

#[test]
fn a_starred_entry_keeps_its_recording_and_is_not_counted() {
    let h = open();
    let starred = h.dictation(T0, 90 * MB);
    danywhere_core::runtime::block_on(h.history.toggle_saved_status(starred)).unwrap();
    let old = h.dictation(T0 + 1, 60 * MB);
    let newest = h.dictation(T0 + 2, 5 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0 + 1));
    h.choose(RecordingStorageLimit::Mb100);
    assert!(h.has_file(starred) && !h.has_file(old) && h.has_file(newest));
}

#[test]
fn a_transcribed_file_keeps_its_recording_and_is_not_counted() {
    let h = open();
    let file = h.entry(T0, 300 * MB, false, Some("talk.mp3"));
    let old = h.dictation(T0 + 1, MB);
    let newest = h.dictation(T0 + 2, MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0 + 1));
    h.choose(RecordingStorageLimit::Mb100);
    assert!(h.has_file(file) && !h.has_file(old) && h.has_file(newest));
}

/// A recording under way has a file and no entry yet.
#[test]
fn a_recording_under_way_is_neither_counted_nor_deleted() {
    let h = open();
    let old = h.dictation(T0, 60 * MB);
    h.dictation(T0 + 1, 30 * MB);
    h.file("handy-under-way.opus", 400 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
    h.dictation(T0 + 2, 30 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0));
    h.choose(RecordingStorageLimit::Mb100);
    assert!(!h.has_file(old));
    assert!(h.files().contains("handy-under-way.opus"));
}

/// Hidden by a deletion that "Undo" can still take back: the question counts
/// it, choosing the limit leaves it alone, and what the next dictation
/// deletes after the "Undo" was counted.
#[test]
fn a_hidden_entry_is_counted_but_keeps_its_recording_while_it_is_hidden() {
    let h = open();
    let hidden = h.dictation(T0, 60 * MB);
    let old = h.dictation(T0 + 1, 60 * MB);
    let newest = h.dictation(T0 + 2, 60 * MB);
    let batch = h.hide(hidden);
    let (files, rows) = (h.files(), h.rows());
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(2, T0));
    assert_eq!(
        (h.files(), h.rows()),
        (files, rows),
        "counting touches nothing"
    );
    h.choose(RecordingStorageLimit::Mb100);
    assert!(h.has_file(hidden) && !h.has_file(old));
    h.history.undo_clearing(batch).unwrap();
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0));
    h.history.apply_limits();
    assert!(!h.has_file(hidden) && h.has_file(newest));
}

/// The limit would delete nothing now, only once the entry is back.
#[test]
fn a_hidden_entry_alone_makes_the_question_come() {
    let h = open();
    let hidden = h.dictation(T0, 60 * MB);
    h.dictation(T0 + 1, 60 * MB);
    let batch = h.hide(hidden);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0));
    // Over for good, it counts no more.
    h.history.finish_clearing(batch).unwrap();
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
}

/// A clearing of recordings only marks them removed until its end.
#[test]
fn hidden_recordings_of_entries_that_stay_are_counted_too() {
    let h = open();
    h.dictation(T0, 60 * MB);
    let both = h.dictation(T0 + 1, 60 * MB);
    h.dictation(T0 + 2, 60 * MB);
    let recordings = h
        .history
        .hide_for_clearing(&ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: true,
            counted_up_to: None,
        })
        .unwrap()
        .expect("hidden")
        .batch;
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(2, T0));
    // An entry hidden after its recording counts once.
    h.hide(both);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(2, T0));
    h.history.finish_clearing(recordings).unwrap();
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
}

/// One with ★ takes its space but doesn't go, hidden or not.
#[test]
fn a_hidden_starred_entry_only_takes_its_space() {
    let h = open();
    let starred = h.entry(T0, 90 * MB, true, None);
    h.dictation(T0 + 1, 60 * MB);
    h.dictation(T0 + 2, 5 * MB);
    h.hide(starred);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0 + 1));
}

/// Why the settings count before a larger limit too: what "Undo" brings back
/// can take more than the limit in use and more than a larger one.
#[test]
fn a_larger_limit_deletes_what_an_undo_brought_back_over_it() {
    let h = open();
    let old: Vec<i64> = (0..3).map(|n| h.dictation(T0 + n, 200 * MB)).collect();
    let newest = h.dictation(T0 + 9, 50 * MB);
    let batches: Vec<i64> = old.iter().map(|id| h.hide(*id)).collect();
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(3, T0));
    h.choose(RecordingStorageLimit::Mb100);
    for batch in batches {
        h.history.undo_clearing(batch).unwrap();
    }
    assert!(old.iter().all(|id| h.has_file(*id)));

    assert_eq!(h.count(RecordingStorageLimit::Mb500), over(1, T0));
    h.choose(RecordingStorageLimit::Mb500);
    let kept: Vec<bool> = old.iter().map(|id| h.has_file(*id)).collect();
    assert_eq!(kept, [false, true, true]);
    assert!(h.has_file(newest));
}

#[test]
fn an_entry_whose_file_is_missing_is_not_counted() {
    let h = open();
    let missing = h.dictation(T0, 60 * MB);
    fs::remove_file(h.history.recordings_dir().join(file_of(missing))).unwrap();
    h.dictation(T0 + 1, 60 * MB);
    h.dictation(T0 + 2, 30 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
    h.dictation(T0 + 3, 30 * MB);
    assert_eq!(h.count(RecordingStorageLimit::Mb100), over(1, T0 + 1));
}

#[test]
fn without_recordings_nothing_is_counted() {
    let h = open();
    assert_eq!(h.count(RecordingStorageLimit::Mb100), NOTHING);
    h.choose(RecordingStorageLimit::Mb100);
}

/// The question says that the texts stay: choosing a storage limit deletes
/// no entry that is past the time entries stay; the next dictation does.
#[test]
fn choosing_a_storage_limit_deletes_no_entry_by_its_age() {
    let h = open();
    let now = Utc::now().timestamp();
    let expired = h.dictation(now - 30 * DAY, 60 * MB);
    let old = h.dictation(now - 2, 60 * MB);
    h.dictation(now - 1, 30 * MB);
    h.history.set_age_limit(crate::history_clear::AgeLimit {
        keep: Arc::new(|| HistoryKeepFor::Days7),
        uptime: Arc::new(danywhere_core::history_keep::NoUptime),
        clock: crate::history_clear::AgeLimit::computer_clock(),
    });
    assert_eq!(
        h.count(RecordingStorageLimit::Mb100),
        over(1, now - 30 * DAY)
    );
    h.choose(RecordingStorageLimit::Mb100);
    assert_eq!(h.rows().len(), 3, "every entry and its text stays");
    assert!(!h.has_file(expired) && h.has_file(old));
    h.history.cleanup_old_entries().unwrap();
    assert_eq!(h.rows().len(), 2);
}

/// Small numbers in a fixed sequence for each seed.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }
}

/// Whatever happened before, exactly the counted recordings go where nothing
/// is hidden; where something is, none goes that wasn't counted, now or at
/// the next dictation after every "Undo".
#[test]
fn in_any_sequence_no_recording_goes_uncounted() {
    const LIMITS: [RecordingStorageLimit; 5] = [
        RecordingStorageLimit::Mb100,
        RecordingStorageLimit::Mb500,
        RecordingStorageLimit::Gb1,
        RecordingStorageLimit::Gb5,
        RecordingStorageLimit::Unlimited,
    ];
    let (mut gone_in_all, mut gone_after_undo) = (0, 0);
    for seed in 1..=20u64 {
        let mut n = Numbers(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let h = open();
        let mut times = std::collections::BTreeMap::new();
        let mut hidden = Vec::new();
        for step in 0..40 {
            let ids: Vec<i64> = h.rows().iter().map(|row| row.0).collect();
            let any = |n: &mut Numbers| {
                (!ids.is_empty()).then(|| ids[n.below(ids.len() as u64) as usize])
            };
            match n.below(10) {
                0..=4 => {
                    // Few different times, so that some are alike.
                    let time = T0 + n.below(30) as i64;
                    let bytes = n.below(150) * MB;
                    let (saved, file) = (n.below(6) == 0, n.below(6) == 0);
                    let id = h.entry(time, bytes, saved, file.then_some("talk.mp3"));
                    times.insert(id, time);
                }
                5 => {
                    if let Some(id) = any(&mut n) {
                        let toggled = h.history.toggle_saved_status(id);
                        danywhere_core::runtime::block_on(toggled).unwrap();
                    }
                }
                6 => {
                    if let Some(id) = any(&mut n) {
                        let _ = fs::remove_file(h.history.recordings_dir().join(file_of(id)));
                    }
                }
                7 => {
                    if let Some(id) = any(&mut n) {
                        hidden.push(h.hide(id));
                    }
                }
                8 => {
                    if let Some(batch) = hidden.pop() {
                        h.history.undo_clearing(batch).unwrap();
                    }
                }
                _ => {
                    let limit = LIMITS[n.below(5) as usize];
                    let before = h.files();
                    let counted = h.count(limit);
                    assert_eq!(h.files(), before, "seed {seed}, step {step}");
                    h.choose(limit);
                    let gone = |after: BTreeSet<String>| -> Vec<i64> {
                        let missing = |id: &i64| {
                            before.contains(&file_of(*id)) && !after.contains(&file_of(*id))
                        };
                        let gone = times.iter().filter(|(id, _)| missing(id));
                        gone.map(|(_, time)| *time).collect()
                    };
                    let now = gone(h.files());
                    let case = format!("seed {seed}, step {step}, {limit:?}");
                    if hidden.is_empty() {
                        let gone = (now.len(), now.iter().min().copied());
                        assert_eq!(
                            (counted.recordings as usize, counted.oldest),
                            gone,
                            "{case}"
                        );
                    } else {
                        for batch in hidden.drain(..) {
                            h.history.undo_clearing(batch).unwrap();
                        }
                        h.choose(limit);
                        let then = gone(h.files());
                        assert!(then.len() <= counted.recordings as usize, "{case}");
                        assert!(
                            then.iter().all(|time| Some(*time) >= counted.oldest),
                            "{case}"
                        );
                        gone_after_undo += then.len() - now.len();
                    }
                    gone_in_all += now.len();
                }
            }
        }
    }
    assert!(gone_in_all > 50, "the sequences delete: {gone_in_all}");
    assert!(gone_after_undo > 2, "also after an Undo: {gone_after_undo}");
}
