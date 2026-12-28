//! Made-up sequences of dictations, stars, deletions with "Undo", limits
//! chosen, starts and damage to the settings file, against a description of
//! its own ([`Told`]): after every step only that is gone which the person
//! deleted or a limit they chose, and that could be read since, takes away.

use std::collections::BTreeSet;
use std::path::Path;

use chrono::Utc;
use danywhere_core::history_clear::{ClearRequest, ClearScope};
use danywhere_core::history_keep::HistoryKeepFor;
use danywhere_core::settings::{self, RecordingStorageLimit};
use serde_json::json;

use super::unreadable_tests::{dictation, edit, start, DAY, FILE_NAME, MB};
use crate::history::HistoryManager;
use crate::settings_disk::SettingsDisk;

/// Small numbers in a fixed sequence for each seed.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = self.0.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % end
    }
}

/// An entry as the person knows it.
#[derive(Clone, Debug)]
struct Made {
    id: i64,
    name: String,
    days_old: i64,
    megabytes: u64,
    starred: bool,
    from_file: bool,
    hidden: Option<i64>,
    has_recording: bool,
}

/// What the person did and chose. `None`: unlimited, or for ever.
#[derive(Default)]
struct Told {
    entries: Vec<Made>,
    megabytes: Option<u64>,
    days: Option<i64>,
}

impl Told {
    fn seen(&self) -> impl Iterator<Item = &Made> {
        self.entries.iter().filter(|made| made.hidden.is_none())
    }

    fn age(&mut self) {
        if let Some(days) = self.days {
            self.entries
                .retain(|made| made.hidden.is_some() || made.starred || made.days_old < days);
        }
    }

    /// A recording goes where everything, less what is older and may go, is
    /// still over the limit; the last one made never.
    fn storage(&mut self) {
        let Some(limit) = self.megabytes else {
            return;
        };
        let all: u64 = (self.seen().filter(|made| made.has_recording))
            .map(|made| made.megabytes)
            .sum();
        let may_go: Vec<Made> = self
            .seen()
            .filter(|made| made.has_recording && !made.starred && !made.from_file)
            .cloned()
            .collect();
        let before = |a: &Made, b: &Made| (-a.days_old, a.id) < (-b.days_old, b.id);
        for made in &may_go {
            let older: u64 = may_go
                .iter()
                .filter(|other| before(other, made))
                .map(|other| other.megabytes)
                .sum();
            let is_last = !may_go.iter().any(|other| before(made, other));
            if !is_last && all - older > limit {
                let gone = self.entries.iter_mut().find(|other| other.id == made.id);
                gone.unwrap().has_recording = false;
            }
        }
    }
}

const STORAGE: [(RecordingStorageLimit, Option<u64>); 4] = [
    (RecordingStorageLimit::Mb100, Some(100)),
    (RecordingStorageLimit::Mb500, Some(500)),
    (RecordingStorageLimit::Gb1, Some(1_000)),
    (RecordingStorageLimit::Unlimited, None),
];
const KEEP: [(HistoryKeepFor, Option<i64>); 4] = [
    (HistoryKeepFor::Days7, Some(7)),
    (HistoryKeepFor::Days30, Some(30)),
    (HistoryKeepFor::Days90, Some(90)),
    (HistoryKeepFor::Forever, None),
];

/// Damages the settings in `dir` between two runs, and says in `told` which
/// choice nobody can read any more; what it did.
fn damage(n: &mut Numbers, dir: &Path, told: &mut Told) -> &'static str {
    let path = dir.join(FILE_NAME);
    let backups = dir.join("settings-backups");
    let unread = [json!("gb_50"), json!(500), json!(null), json!({ "gb": 5 })];
    let unread = unread[n.below(4) as usize].clone();
    let what = n.below(9);
    match what {
        0 => {
            edit(dir, |settings| {
                settings.insert("recording_storage_limit".into(), unread);
            });
            told.megabytes = None;
            return "the storage limit";
        }
        1 => {
            edit(dir, |settings| {
                settings.insert("history_keep_for".into(), unread);
            });
            told.days = None;
            return "the time";
        }
        2 => {
            let beside_damage = n.below(2) == 0;
            edit(dir, |settings| {
                settings.remove("recording_storage_limit");
                if beside_damage {
                    settings.insert("bindings".into(), json!(7));
                }
            });
            told.megabytes = None;
            return "a missing limit";
        }
        3 => {
            // The version before knows no time.
            edit(dir, |settings| {
                settings.remove("history_keep_for");
            });
            told.days = None;
            return "written by the version before";
        }
        4 => {
            edit(dir, |settings| {
                settings.insert("profiles".into(), json!(["?", 3]));
                settings.insert("sound_theme".into(), json!(null));
            });
            return "other entries";
        }
        5 => {
            let bytes = std::fs::read(&path).unwrap();
            let cut = n.below(bytes.len() as u64) as usize;
            std::fs::write(&path, &bytes[..cut]).unwrap();
        }
        6 => std::fs::write(&path, r#"{"settings": {}}"#).unwrap(),
        7 => std::fs::remove_file(&path).unwrap(),
        _ => {
            // A start that ended once it had set the file aside.
            std::fs::write(&path, "{").unwrap();
            let _ = std::fs::remove_dir_all(&backups);
            drop(SettingsDisk::open(&path));
        }
    }
    if n.below(2) == 0 {
        let _ = std::fs::remove_dir_all(&backups);
    }
    (told.megabytes, told.days) = (None, None);
    ["", "", "", "", "", "cut off", "empty", "deleted", "aside"][what as usize]
}

/// The entries shown, and all files of recordings.
fn there(history: &HistoryManager) -> (BTreeSet<i64>, BTreeSet<String>) {
    let conn = history.connection_for_a_test().unwrap();
    let mut statement = conn
        .prepare("SELECT id FROM transcription_history")
        .unwrap();
    let ids = statement.query_map([], |row| row.get(0)).unwrap();
    let files = std::fs::read_dir(history.recordings_dir()).unwrap();
    (
        ids.map(Result::unwrap).collect(),
        files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect(),
    )
}

/// Plays the sequence of `seed`; how many recordings and entries a limit
/// took, and how often the settings were damaged.
fn play(seed: u64) -> (usize, usize, usize) {
    let mut n = Numbers(seed);
    let dir = tempfile::tempdir().unwrap();
    let mut open = Some(start(dir.path()));
    let mut told = Told {
        megabytes: Some(500),
        ..Told::default()
    };
    let (mut recordings_gone, mut entries_gone, mut damaged) = (0, 0, 0);
    let mut did = Vec::new();
    for step in 0..30 {
        let (disk, history) = open.as_ref().unwrap();
        let count = told.seen().count();
        let any = (count > 0).then(|| n.below(count as u64) as usize);
        let any = any.and_then(|at| told.seen().nth(at)).map(|made| made.id);
        let before = (
            told.entries.len(),
            told.entries.iter().filter(|m| m.has_recording).count(),
        );
        let mut by_a_limit = true;
        match n.below(16) {
            0..=5 => {
                let name = format!("handy-{step}.opus");
                let (days_old, megabytes) = (n.below(120) as i64, n.below(260));
                let time = Utc::now().timestamp() - days_old * DAY - DAY / 2;
                dictation(history, &name, time, megabytes * MB);
                let conn = history.connection_for_a_test().unwrap();
                let id = conn
                    .query_row("SELECT MAX(id) FROM transcription_history", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                let from_file = n.below(6) == 0;
                if from_file {
                    conn.execute(
                        "UPDATE transcription_history SET source_name = 'a.mp3' WHERE id = ?1",
                        [id],
                    )
                    .unwrap();
                }
                drop(conn);
                history.apply_limits();
                told.entries.push(Made {
                    id,
                    name,
                    days_old,
                    megabytes,
                    starred: false,
                    from_file,
                    hidden: None,
                    has_recording: true,
                });
                told.age();
                told.storage();
                did.push(format!("dictation {id}, {days_old} days, {megabytes} MB"));
            }
            6 => {
                let Some(id) = any else { continue };
                danywhere_core::runtime::block_on(history.toggle_saved_status(id)).unwrap();
                let made = told.entries.iter_mut().find(|m| m.id == id).unwrap();
                made.starred = !made.starred;
                did.push(format!("star {id}"));
            }
            7 | 8 => {
                let Some(id) = any else { continue };
                let batch = history
                    .hide_for_clearing(&ClearRequest {
                        scope: ClearScope::Entries { ids: vec![id] },
                        include_saved: true,
                        recordings_only: false,
                        counted_up_to: None,
                    })
                    .unwrap()
                    .unwrap()
                    .batch;
                let made = told.entries.iter_mut().find(|m| m.id == id).unwrap();
                made.hidden = Some(batch);
                did.push(format!("delete {id}"));
            }
            9 | 10 => {
                let Some(batch) = told.entries.iter().find_map(|m| m.hidden) else {
                    continue;
                };
                if n.below(3) == 0 {
                    history.finish_clearing(batch).unwrap();
                    told.entries.retain(|made| made.hidden != Some(batch));
                    by_a_limit = false;
                    did.push(format!("the end of deletion {batch}"));
                } else {
                    history.undo_clearing(batch).unwrap();
                    for made in &mut told.entries {
                        made.hidden = made.hidden.filter(|hidden| *hidden != batch);
                    }
                    did.push(format!("undo {batch}"));
                }
            }
            11 | 12 => {
                let (limit, megabytes) = STORAGE[n.below(4) as usize];
                settings::update(&**disk, |settings| {
                    settings.recording_storage_limit = limit;
                    Ok(())
                })
                .unwrap();
                history.apply_storage_limit().unwrap();
                told.megabytes = megabytes;
                told.storage();
                did.push(format!("choose {limit:?}"));
            }
            13 => {
                let (keep, days) = KEEP[n.below(4) as usize];
                settings::update(&**disk, |settings| {
                    settings.history_keep_for = keep;
                    Ok(())
                })
                .unwrap();
                history.apply_age_limit().unwrap();
                told.days = days;
                told.age();
                did.push(format!("choose {keep:?}"));
            }
            _ => {
                let damages = n.below(3) > 0;
                disk.finish().unwrap();
                drop(open.take());
                if damages {
                    damaged += 1;
                    did.push(format!("damage: {}", damage(&mut n, dir.path(), &mut told)));
                }
                // The start finishes what was deleted before.
                let history =
                    HistoryManager::open(dir.path(), std::sync::Arc::new(Quiet::default()), {
                        std::sync::Arc::new(|| RecordingStorageLimit::Unlimited)
                    });
                history.unwrap().finish_every_clearing().unwrap();
                told.entries.retain(|made| made.hidden.is_none());
                let left = told.entries.len();
                open = Some(start(dir.path()));
                told.age();
                told.storage();
                entries_gone += left - told.entries.len();
                by_a_limit = false;
                did.push("start".into());
            }
        }
        if by_a_limit {
            let now = (
                told.entries.len(),
                told.entries.iter().filter(|m| m.has_recording).count(),
            );
            entries_gone += before.0.saturating_sub(now.0);
            recordings_gone += before.1.saturating_sub(now.1);
        }
        let (_, history) = open.as_ref().unwrap();
        let expected = (
            told.seen().map(|made| made.id).collect(),
            (told.entries.iter().filter(|made| made.has_recording))
                .map(|made| made.name.clone())
                .collect(),
        );
        assert_eq!(there(history), expected, "seed {seed}: {did:#?}");
    }
    (recordings_gone, entries_gone, damaged)
}

type Quiet = danywhere_core::events::testing::RecordingSink;

#[test]
fn in_any_sequence_only_a_readable_choice_deletes() {
    let (mut recordings, mut entries, mut damaged) = (0, 0, 0);
    let seeds = std::env::var("DANYWHERE_TEST_SEQUENCES").ok();
    let seeds = seeds.and_then(|seeds| seeds.parse().ok()).unwrap_or(40);
    for seed in 1..=seeds {
        let counted = play(seed);
        recordings += counted.0;
        entries += counted.1;
        damaged += counted.2;
    }
    eprintln!("{recordings} recordings and {entries} entries gone, {damaged} damages");
    assert!(
        recordings > 30 && entries > 30 && damaged > 60,
        "limits delete and files break: {recordings}, {entries}, {damaged}"
    );
}
