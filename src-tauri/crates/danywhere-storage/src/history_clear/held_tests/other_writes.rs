//! What isn't a dictation's own write waits for a clearing's step the same
//! way: what History's background jobs and the redos store, what the person
//! changes about an entry, and the recordings converted at the start. And
//! what a clearing took stays gone, whoever waited to write about it.

use super::*;
use crate::history_clear::held::Held;
use danywhere_core::dictation_record::DictationRecord;
use danywhere_core::failed_request::FailedRequest;
use danywhere_core::failed_step::FailedStep;
use danywhere_core::history_entry::{EntrySelection, HistoryEntry};
use danywhere_core::history_versions::{
    AiStepDetails, NewTranscription, PostProcessTarget, PostProcessed, SaveVersionMode,
};
use danywhere_core::job_history::JobHistory;
use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::server_dictation::ServerNeeded;

/// Gives the entry what the writes below change: a post-processed version
/// on top of its transcript, and a selection not sent yet.
fn ready(history: &HistoryManager, id: i64) {
    post_process(history, id, "Words.").unwrap();
    let selection = EntrySelection {
        text: "selected".into(),
        chars: 8,
        truncated: false,
        app_name: None,
        sent_at: None,
    };
    history.record_entry_selection(id, &selection).unwrap();
}

fn post_process(history: &HistoryManager, id: i64, text: &str) -> Result<()> {
    let result = PostProcessed {
        text: text.into(),
        ..Default::default()
    };
    history
        .store_post_processing(id, PostProcessTarget::OnTop, result)
        .map(|_| ())
}

fn entry(history: &HistoryManager, id: i64) -> HistoryEntry {
    HistoryManager::entry_with_conn(&history.get_connection().unwrap(), id).unwrap()
}

/// What the entry keeps of its dictation.
fn record(history: &HistoryManager, id: i64) -> DictationRecord {
    entry(history, id).dictation.unwrap_or_default()
}

/// The texts of the entry's versions, the top one last.
fn versions(history: &HistoryManager, id: i64) -> Vec<String> {
    let versions = entry(history, id).versions;
    versions.into_iter().map(|version| version.text).collect()
}

/// A write about an entry, whatever it gives back.
struct OtherWrite {
    name: &'static str,
    write: EntryWrite,
    /// Whether what it wrote is there.
    landed: fn(&HistoryManager, i64) -> bool,
    /// Whether it says so when the entry is gone; one that has nothing to
    /// do then does not.
    says_gone: bool,
    /// Whether a hidden entry keeps it, to say it once "Undo" brings it back.
    kept_hidden: bool,
}

const fn other(
    name: &'static str,
    write: EntryWrite,
    landed: fn(&HistoryManager, i64) -> bool,
) -> OtherWrite {
    OtherWrite {
        name,
        write,
        landed,
        says_gone: true,
        kept_hidden: false,
    }
}

/// Every write about an entry beside a dictation's own; those a background
/// job makes go through its port.
const WRITES: [OtherWrite; 14] = [
    other(
        "transcribed again",
        |history, id| {
            let new = NewTranscription {
                text: "heard again".into(),
                ..Default::default()
            };
            JobHistory::add_transcription(history, id, new)
        },
        |history, id| versions(history, id) == ["words", "Words.", "heard again"],
    ),
    other(
        "post-processed again",
        |history, id| {
            let result = PostProcessed {
                text: "Words, again.".into(),
                ..Default::default()
            };
            JobHistory::store_post_processing(history, id, PostProcessTarget::OnTop, result)
                .map(|_| ())
        },
        |history, id| versions(history, id) == ["words", "Words.", "Words, again."],
    ),
    OtherWrite {
        name: "selection sent",
        write: |history, id| JobHistory::mark_selection_sent(history, id),
        landed: |history, id| {
            let selection = entry(history, id).selection;
            selection.is_some_and(|selection| selection.sent_at.is_some())
        },
        says_gone: false,
        kept_hidden: false,
    },
    OtherWrite {
        name: "context",
        write: |history, id| JobHistory::record_context(history, id, &[], Some(&[])),
        landed: |history, id| entry(history, id).window_context.context_requested,
        says_gone: false,
        kept_hidden: false,
    },
    OtherWrite {
        name: "failed request",
        write: |history, id| JobHistory::add_failed_request(history, id, &FailedRequest::new(1)),
        landed: |history, id| record(history, id).failed_requests.len() == 1,
        says_gone: false,
        kept_hidden: true,
    },
    other(
        "failed step",
        |history, id| {
            let details = AiStepDetails::default();
            let failure = PostProcessFailure::unknown();
            let step = FailedStep::new(1, &details, &failure, None, Reached::Yes);
            JobHistory::keep_failed_step(history, id, &step)
        },
        |history, id| record(history, id).failed_step.is_some(),
    ),
    other(
        "why the server didn't write it",
        |history, id| JobHistory::keep_server_needed(history, id, Some(ServerNeeded::NotSignedIn)),
        |history, id| record(history, id).server_needed == Some(ServerNeeded::NotSignedIn),
    ),
    OtherWrite {
        name: "transcription tried",
        write: |history, id| {
            let record = DictationRecord {
                not_transcribed: true,
                ..Default::default()
            };
            history.write(|conn| {
                crate::dictation_record_history::record_entry_made(conn, id, &record)
            })?;
            JobHistory::transcription_tried(history, id)
        },
        landed: |history, id| !record(history, id).not_transcribed,
        says_gone: false,
        kept_hidden: false,
    },
    other(
        "transcribed again by a redo",
        |history, id| {
            let made_with = TranscribedWith {
                language: None,
                model: None,
                server: None,
            };
            let text = "for the application".into();
            history
                .update_transcription(id, text, None, None, made_with, false)
                .map(|_| ())
        },
        |history, id| versions(history, id) == ["for the application"],
    ),
    other(
        "text pieces counted by a redo",
        |history, id| history.count_text_pieces_on_top(id, 2).map(|_| ()),
        |history, id| {
            let versions = entry(history, id).versions;
            let step = versions.last().and_then(|top| top.steps.last());
            step.is_some_and(|step| step.text_pieces == 2)
        },
    ),
    other(
        "version corrected",
        |history, id| {
            history
                .save_version(id, 1, "Corrected.", SaveVersionMode::New)
                .map(|_| ())
        },
        |history, id| versions(history, id) == ["words", "Words.", "Corrected."],
    ),
    other(
        "version deleted",
        |history, id| history.delete_version(id, 1, None).map(|_| ()),
        |history, id| versions(history, id) == ["words"],
    ),
    other(
        "version moved",
        |history, id| history.move_version(id, 0, 1).map(|_| ()),
        |history, id| versions(history, id) == ["Words.", "words"],
    ),
    other(
        "starred",
        |history, id| danywhere_core::runtime::block_on(history.toggle_saved_status(id)),
        |history, id| entry(history, id).saved,
    ),
];

#[test]
fn every_other_write_waits_while_a_clearing_holds_the_database() {
    let writes = WRITES.map(
        |OtherWrite {
             name,
             write,
             landed,
             ..
         }| {
            let written = move |history: &HistoryManager, id| {
                write(history, id)?;
                anyhow::ensure!(landed(history, id), "it isn't there");
                Ok(())
            };
            (name, written)
        },
    );
    assert_eq!(failed_beside_a_clearing(writes, ready), NONE);
}

/// The entry a write waits to write about is what the clearing takes: the
/// write ends with the sentence a job ends with whose entry was deleted
/// before it began, or has nothing to do; nothing of the entry is in
/// History, and "Undo" brings it back as it was.
#[test]
fn what_a_clearing_took_isn_t_made_again_by_a_write_that_waited_for_it() {
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let running = WRITES.map(
            |OtherWrite {
                 name,
                 write,
                 says_gone,
                 kept_hidden,
                 ..
             }| {
                scope.spawn(move || {
                    let dir = tempfile::tempdir().unwrap();
                    let history = Arc::new(open(dir.path()));
                    let id = save(&history, "handy-1.opus").unwrap();
                    ready(&history, id);
                    let before = entry(&history, id);
                    let said = write_while_held(
                        history.clone(),
                        move |history| hide_entry(history, id),
                        move |history| write(history, id),
                    );
                    let said = said.err().map(|e| e.to_string());
                    let expected = says_gone.then(|| format!("History entry {id} not found"));
                    assert_eq!(files(&history), Vec::<String>::new(), "{name}");
                    let batch = history.clearings_waiting().unwrap()[0];
                    assert_eq!(history.undo_clearing(batch).unwrap(), [id], "{name}");
                    let unchanged = entry(&history, id) == before;
                    assert!(unchanged != kept_hidden, "{name}: {unchanged}");
                    (said != expected).then(|| format!("{name}: {said:?}"))
                })
            },
        );
        running
            .into_iter()
            .filter_map(|run| run.join().unwrap())
            .collect()
    });
    assert_eq!(wrong, NONE);
}

/// The entry a write waits to write about is what an "Undo" brings back:
/// the write finds it, and what it wrote is there.
#[test]
fn a_write_finds_the_entry_an_undo_brings_back_meanwhile() {
    assert_eq!(failed_beside_an_undo(locked), NONE);
}

/// So it does where the "Undo" is held up only after its step, while it
/// reads the entry it brought back to tell the window of it.
#[test]
fn a_write_finds_the_entry_an_undo_reads_back_meanwhile() {
    let brought_back = |probe: &Connection| {
        read_from(probe) && is_so(probe, "SELECT COUNT(*) = 1 FROM transcription_history")
    };
    assert_eq!(failed_beside_an_undo(brought_back), NONE);
}

/// Runs each of [`WRITES`] on the one entry of a History of its own, side
/// by side, while the "Undo" that brings it back is held at the moment
/// `holds` names; those that failed, with why.
fn failed_beside_an_undo(holds: fn(&Connection) -> bool) -> Vec<String> {
    std::thread::scope(|scope| {
        let running = WRITES.map(
            |OtherWrite {
                 name,
                 write,
                 landed,
                 ..
             }| {
                scope.spawn(move || {
                    let dir = tempfile::tempdir().unwrap();
                    let history = Arc::new(open(dir.path()));
                    let id = save(&history, "handy-1.opus").unwrap();
                    ready(&history, id);
                    hide_entry(&history, id);
                    let batch = history.clearings_waiting().unwrap()[0];
                    let written = write_while(
                        history.clone(),
                        holds,
                        move |history| assert_eq!(history.undo_clearing(batch).unwrap(), [id]),
                        move |history| write(history, id),
                    );
                    match written {
                        Err(e) => Some(format!("{name}: {e}")),
                        Ok(()) if !landed(&history, id) => Some(format!("{name}: it isn't there")),
                        Ok(()) => None,
                    }
                })
            },
        );
        running
            .into_iter()
            .filter_map(|run| run.join().unwrap())
            .collect()
    })
}

/// Pieces waiting for the entry they belong to go nowhere once it is gone.
#[test]
fn text_pieces_of_an_entry_a_clearing_took_are_stored_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    let id = save(&history, "handy-1.opus").unwrap();
    let pieces = EntryTextPieces {
        pieces: vec![EntryTextPiece {
            text: "a piece".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let stored = write_while_held(
        history.clone(),
        move |history| hide_entry(history, id),
        move |history| JobHistory::record_text_pieces(history, id, &pieces),
    );
    stored.expect("nothing to store is no failure");
    assert!(history.entry_text_pieces(id).unwrap().is_empty());
}

/// A WAV converted at the start while a clearing holds the database: its
/// entry names the new file. One left behind by an entry that couldn't be
/// changed would keep every later start from converting it.
#[test]
fn a_recording_is_converted_while_a_clearing_holds_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    let old = save(&history, "handy-old.opus").unwrap();
    let wav = history.recordings_dir().join("handy-1.wav");
    crate::recording::save_wav_file(&wav, &[0.1; 3_000]).unwrap();
    let id = save(&history, "handy-1.wav").unwrap();
    let converted = write_while_held(
        history.clone(),
        move |history| hide_entry(history, old),
        |history| history.convert_wav_recordings(),
    );
    converted.expect("converted");
    assert_eq!(entry(&history, id).file_name, "handy-1.opus");
    assert!(!wav.exists(), "the WAV is still there");
}

/// What a job reads of its entry before and between its writes, while a
/// step keeps reading from everybody too: it waits as they do, rather than
/// fail, or go on as if the entry had no pieces.
#[test]
fn a_job_reads_its_entry_after_a_step_beside_which_nothing_can_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    let id = save(&history, "handy-1.opus").unwrap();
    let pieces = EntryTextPieces {
        pieces: vec![EntryTextPiece {
            text: "a piece".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    history.record_entry_text_pieces(id, &pieces).unwrap();
    let context = ContextPiece {
        text: "beside it".into(),
        app: None,
    };
    history.record_entry_pieces(id, &[context]).unwrap();
    let shorter = |conn: &mut Connection| conn.busy_timeout(SQLITE_WAITS).unwrap();
    assert!(history.on_connect.set(Box::new(shorter)).is_ok());

    let reads: [fn(&dyn JobHistory, i64) -> bool; 3] = [
        |job, id| matches!(job.entry(id), Ok(Some(_))),
        |job, id| job.text_pieces(id).pieces.len() == 1,
        |job, id| job.context_pieces(id).len() == 1,
    ];
    let clearing = history.hold_as_a_clearing(Held::Everything);
    let (read, came) = channel();
    for one in reads {
        let (read, history) = (read.clone(), history.clone());
        std::thread::spawn(move || read.send(one(&*history, id)).unwrap());
    }
    // One that went without beside the hold needs no more of it.
    let early = came.recv_timeout(HELD_FOR);
    drop(clearing);
    let mut found = Vec::from_iter(early);
    while found.len() < reads.len() {
        found.push(came.recv_timeout(LIMIT).expect("a read never ended"));
    }
    assert_eq!(found, [true; 3]);
}

/// The connection everybody gets only reads, so a write that takes no turn
/// fails at once, in every test that runs it, instead of now and then
/// beside a clearing; one lent for a write only reads again afterwards.
#[test]
fn a_connection_writes_only_in_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = save(&history, "handy-1.opus").unwrap();
    let star = |conn: &Connection| {
        conn.execute("UPDATE transcription_history SET saved = 1", [])
            .map_err(|e| e.to_string())
    };
    let refused = Err("attempt to write a readonly database".to_string());
    let mut conn = history.get_connection().unwrap();
    assert_eq!(star(&conn), refused);
    assert_eq!(
        star(&history.connection_within(LIMIT, None).unwrap()),
        refused
    );
    assert!(!entry(&history, id).saved);

    let starred = history.write_on(&mut conn, |conn| Ok(star(conn)));
    assert_eq!(starred.unwrap(), Ok(1));
    assert!(entry(&history, id).saved);
    assert_eq!(star(&conn), refused);
    let failed: Result<()> = history.step_on(&mut conn, |_| anyhow::bail!("a test's failure"));
    assert!(failed.is_err());
    assert_eq!(star(&conn), refused);
}
