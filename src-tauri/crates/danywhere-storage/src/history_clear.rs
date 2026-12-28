//! DanyWhere: clearing History (the core's `history_clear`) and the limit
//! by age (`history_keep`) in the database and the recordings' folder.
//!
//! A clearing hides its entries at once: in one transaction their rows and
//! their pieces move into tables of their own beside the entries
//! ([`MIRRORS`], `history_clear_*`), so nothing that reads History (the
//! list, the search, "Paste Last Transcript", the context of the next
//! dictation) finds them any more, and "Undo" moves them back as they were:
//! the same ids, so the same order, ★, versions and pieces. Finishing it
//! ([`HistoryManager::finish_clearing`]) deletes their files first and then
//! their rows; an entry whose file can't be deleted now (a locked file)
//! stays hidden and is finished at the next start
//! ([`HistoryManager::finish_every_clearing`]), and so is a clearing a crash
//! interrupted: hidden entries never come back after one.
//!
//! Every connection deletes with `secure_delete` (`HistoryManager::
//! get_connection`), so a deleted row's bytes are overwritten in the file;
//! after a clearing [`HistoryManager::give_space_back`] runs `VACUUM`, and a
//! clearing of everything also removes the databases set aside earlier
//! (`history.unreadable-….db`). The requests newer entries kept lose a
//! deleted entry's text where they sent it along as context
//! (`history_clear::scrub_deleted_context`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::Utc;
use log::{debug, info, warn};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::history::{remove_recording_file, HistoryManager, StoredRecording};
use danywhere_core::events::HistoryChange;
use danywhere_core::history_clear::{
    scrub_deleted_context, texts_of, ClearBatch, ClearCount, ClearRequest, ClearScope,
};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_keep::{HistoryKeepFor, InstallSigns, TrustedClock, Uptime};

/// The tables beside the entries that a clearing's rows wait in, with the
/// table each mirrors: made from it (`CREATE TABLE … AS`), with the
/// clearing's number first.
const MIRRORS: [(&str, &str); 2] = [
    ("history_clear_entries", "transcription_history"),
    ("history_clear_text_pieces", "entry_text_pieces"),
];

/// Where an entry's row is: in History, or in the clearing that hides it and
/// may still give it back.
const ENTRY_TABLES: [&str; 2] = ["transcription_history", "history_clear_entries"];

/// The one of [`ENTRY_TABLES`] entry `id`'s row is in; History where it is in
/// neither. A request that was out when its entry was hidden is noted there,
/// so that the entry says whom it went to when "Undo" brings it back.
pub(crate) fn table_of(conn: &Connection, id: i64) -> Result<&'static str> {
    let [history, hidden] = ENTRY_TABLES;
    let holds = |table: &str| {
        conn.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"),
            [id],
            |row| row.get::<_, bool>(0),
        )
    };
    let is_hidden = !holds(history)? && !columns(conn, hidden)?.is_empty() && holds(hidden)?;
    Ok(if is_hidden { hidden } else { history })
}

/// The tables of a fixed form beside them: the clearings, the context
/// pieces with their texts (whose table keeps each text once), the
/// recordings of a clearing of recordings only, and History's own clock
/// (`history_keep::TrustedClock`).
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history_clear_batches (
    batch INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    whole INTEGER NOT NULL,
    recordings_only INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS history_clear_context_pieces (
    clear_batch INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    app TEXT,
    digest TEXT NOT NULL,
    text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS history_clear_recordings (
    clear_batch INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    recording_removed TEXT
);
CREATE TABLE IF NOT EXISTS history_clock (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    trusted INTEGER NOT NULL,
    uptime INTEGER,
    stamped_up_to INTEGER
);
";

/// The column of `transcription_history` an entry is noted in at History's
/// own clock (Unix seconds), shortly after it was made
/// ([`HistoryManager::note_clock`], `history_keep::aged_beyond`); empty for
/// an entry from before History kept its clock, and for one an older build
/// made until the next note. An INTEGER of its own, beside the TEXT columns
/// of `history::ADDED_COLUMNS`, so that it compares as a number.
pub(crate) const CLOCK_NOTED_COLUMN: &str = "clock_noted";

/// How many entries a finishing clearing deletes in one transaction.
const STEP: usize = 250;

/// What the names of the databases set aside as unreadable begin with.
const SET_ASIDE_PREFIX: &str = "history.unreadable-";

/// An entry's recording and its spoken instruction's audio, by name.
type RecordingFiles = (String, Option<String>);

/// What the limit by age asks each time it is applied: the setting, the
/// system's uptime for History's own clock, and the computer's clock (Unix
/// seconds; [`AgeLimit::computer_clock`] in the app, one a test sets
/// otherwise).
pub struct AgeLimit {
    pub keep: Arc<dyn Fn() -> HistoryKeepFor + Send + Sync>,
    pub uptime: Arc<dyn Uptime>,
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl AgeLimit {
    /// The computer's clock.
    pub fn computer_clock() -> Arc<dyn Fn() -> i64 + Send + Sync> {
        Arc::new(|| Utc::now().timestamp())
    }
}

/// What finishing a clearing did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finished {
    /// The entries (or recordings) deleted for good.
    pub deleted: usize,
    /// Those that stay hidden, since a file of theirs couldn't be deleted
    /// now; the next start tries again.
    pub left: usize,
}

/// The columns of `table`, in order.
fn columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let names = statement
        .query_map([table], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names)
}

/// See `HistoryManager::prepare_clearing`.
fn complete_mirrors(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    for (mirror, of) in MIRRORS {
        let have = columns(conn, mirror)?;
        if have.is_empty() {
            conn.execute(
                &format!("CREATE TABLE {mirror} AS SELECT 0 AS clear_batch, * FROM {of} WHERE 0"),
                [],
            )?;
            continue;
        }
        let mut statement =
            conn.prepare("SELECT name, type, dflt_value FROM pragma_table_info(?1)")?;
        let wanted = statement
            .query_map([of], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (name, kind, default) in wanted {
            if have.contains(&name) {
                continue;
            }
            let default = default.map(|value| format!(" DEFAULT {value}"));
            let added = conn.execute(
                &format!(
                    "ALTER TABLE {mirror} ADD COLUMN {name} {kind}{}",
                    default.unwrap_or_default()
                ),
                [],
            );
            if let Err(e) = added {
                // Another connection may have added it this moment.
                if !columns(conn, mirror)?.contains(&name) {
                    return Err(e.into());
                }
                continue;
            }
            info!("History's {mirror} got the column {name} its entries have now");
        }
    }
    Ok(())
}

/// The condition on `transcription_history` that selects `request`'s
/// entries, with its value. For the limit by age, `noted_up_to` is given:
/// a scope [`ClearScope::OlderThan`] then takes an entry only where its
/// noted time is before the cutoff too (`history_keep::aged_beyond`), and
/// one without a noted time only where it is from before History noted its
/// clock (an id up to `noted_up_to`); one made since and not noted yet
/// waits for its note.
fn condition(request: &ClearRequest, noted_up_to: Option<i64>) -> (String, rusqlite::types::Value) {
    use rusqlite::types::Value;
    let saved = if request.include_saved {
        ""
    } else {
        " AND saved = 0"
    };
    let recordings = if request.recordings_only {
        " AND recording_removed IS NULL AND file_name <> ''"
    } else {
        ""
    };
    let (scope, value) = match &request.scope {
        ClearScope::All => ("?1 IS NULL".to_string(), Value::Null),
        ClearScope::OlderThan { before } => (
            match noted_up_to {
                None => "timestamp < ?1".to_string(),
                Some(up_to) => format!(
                    "timestamp < ?1 AND ({CLOCK_NOTED_COLUMN} < ?1 \
                     OR ({CLOCK_NOTED_COLUMN} IS NULL AND id <= {up_to}))"
                ),
            },
            Value::Integer(*before),
        ),
        ClearScope::Entries { ids } => (
            "id IN (SELECT value FROM json_each(?1))".to_string(),
            Value::Text(serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())),
        ),
    };
    let counted = match request.counted_up_to {
        Some(newest) => format!(" AND id <= {newest}"),
        None => String::new(),
    };
    (format!("({scope}){saved}{recordings}{counted}"), value)
}

impl HistoryManager {
    /// The limit by age, set once by the app; without it nothing is
    /// deleted by age.
    pub fn set_age_limit(&self, limit: AgeLimit) {
        let _ = self.age_limit.set(limit);
    }

    /// Makes the tables beside the entries where they are missing, and
    /// gives a mirror every column the table it mirrors has now, with that
    /// column's type and default: a clearing an earlier build hid before a
    /// migration added a column is finished, brought back and joined by new
    /// ones all the same. A column only the mirror has (a later build's) is
    /// left alone, since every read and write names its columns.
    fn prepare_clearing(&self, conn: &Connection) -> Result<()> {
        complete_mirrors(conn)
    }

    /// What this start found of an earlier DanyWhere beside History, for
    /// the limit a new installation gets (`history_keep::
    /// for_new_installation`): whether `history.db` was there before the
    /// start opened it (unknown where it couldn't be opened), and whatever
    /// else DanyWhere leaves in its data folder. Asked once History is
    /// open, before this start's first dictation; `settings_file_new` is
    /// what opening the settings file found (no file at all).
    pub fn install_signs(&self, settings_file_new: bool) -> InstallSigns {
        let data_dir = self.db_path().parent();
        let other_traces = data_dir.is_some_and(crate::earlier_run::left_something);
        InstallSigns {
            settings_file_new,
            history_was_there: self.opened.get().map(Option::is_some),
            other_traces,
        }
    }

    /// What `request` would take now, for the question before it.
    pub fn count_to_clear(&self, request: &ClearRequest) -> Result<ClearCount> {
        self.count_to_clear_by(request, None)
    }

    /// [`Self::count_to_clear`] by [`condition`]. For the limit by age
    /// (`noted_up_to`) the entries hidden count as if they were back: the
    /// next dictation applies it without a question to what "Undo" brought
    /// back, as the storage limit (`recordings_limit`).
    fn count_to_clear_by(
        &self,
        request: &ClearRequest,
        noted_up_to: Option<i64>,
    ) -> Result<ClearCount> {
        let conn = self.get_connection()?;
        let everything = ClearRequest {
            include_saved: true,
            ..request.clone()
        };
        let (condition, value) = condition(&everything, noted_up_to);
        let of = |table: &str| format!("SELECT id, saved FROM {table} WHERE {condition}");
        let [history, hidden] = ENTRY_TABLES;
        // One statement, so that an "Undo" meanwhile counts none twice.
        let counted = match noted_up_to {
            None => of(history),
            Some(_) => format!("{} UNION ALL {}", of(history), of(hidden)),
        };
        let (entries, saved, newest): (i64, i64, Option<i64>) = conn.query_row(
            &format!("SELECT COUNT(*), COALESCE(SUM(saved <> 0), 0), MAX(id) FROM ({counted})"),
            [value],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok(ClearCount {
            entries: u32::try_from(entries).unwrap_or(u32::MAX),
            saved: u32::try_from(saved).unwrap_or(u32::MAX),
            newest,
            set_aside: self
                .set_aside_databases()
                .len()
                .try_into()
                .unwrap_or(u32::MAX),
        })
    }

    /// Hides what `request` takes, in one transaction, and tells the
    /// window; "Undo" ([`Self::undo_clearing`]) brings it back until it is
    /// finished ([`Self::finish_clearing`]). `None` where it takes nothing.
    pub fn hide_for_clearing(&self, request: &ClearRequest) -> Result<Option<ClearBatch>> {
        Ok(self.hide_with_ids(request)?.map(|(batch, _)| batch))
    }

    /// [`Self::hide_for_clearing`], with the ids of the entries it took.
    pub fn hide_with_ids(&self, request: &ClearRequest) -> Result<Option<(ClearBatch, Vec<i64>)>> {
        self.hide_with_ids_by(request, None)
    }

    /// [`Self::hide_with_ids`] by [`condition`].
    fn hide_with_ids_by(
        &self,
        request: &ClearRequest,
        noted_up_to: Option<i64>,
    ) -> Result<Option<(ClearBatch, Vec<i64>)>> {
        let mut conn = self.get_connection()?;
        // Until its commit: History's writes wait for it.
        let hidden = self.step_on(&mut conn, |conn| self.hide_on(conn, request, noted_up_to))?;
        let Some((batch, ids)) = hidden else {
            return Ok(None);
        };
        info!(
            "History hid {} {} to clear (clearing {batch})",
            ids.len(),
            if request.recordings_only {
                "recording(s)"
            } else {
                "entry(ies)"
            }
        );
        if request.recordings_only {
            self.announce_read_back(&mut conn, &ids, |entry| HistoryChange::Updated { entry });
        } else {
            for id in &ids {
                self.announce(HistoryChange::Deleted { id: *id });
            }
        }
        Ok(Some((
            ClearBatch {
                batch,
                count: u32::try_from(ids.len()).unwrap_or(u32::MAX),
            },
            ids,
        )))
    }

    /// The step of [`Self::hide_with_ids_by`]: the clearing's number and the
    /// ids it took.
    fn hide_on(
        &self,
        conn: &mut Connection,
        request: &ClearRequest,
        noted_up_to: Option<i64>,
    ) -> Result<Option<(i64, Vec<i64>)>> {
        self.prepare_clearing(conn)?;
        let (condition, value) = condition(request, noted_up_to);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let waiting: i64 = tx.query_row(
            "SELECT COALESCE(MAX(batch), 0) FROM history_clear_batches",
            [],
            |row| row.get(0),
        )?;
        // A number of its own for the whole run, also after the clearings
        // before were taken back or finished: the time of one of them, its
        // "Undo" in a window or its finishing would take this one for it.
        self.last_clearing.fetch_max(waiting, Ordering::SeqCst);
        let batch = self.last_clearing.fetch_add(1, Ordering::SeqCst) + 1;
        let ids: Vec<i64> = {
            let mut statement = tx.prepare(&format!(
                "SELECT id FROM transcription_history WHERE {condition} ORDER BY id"
            ))?;
            let ids = statement
                .query_map([value], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            ids
        };
        if ids.is_empty() {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO history_clear_batches (batch, at, whole, recordings_only) VALUES (?1, ?2, ?3, ?4)",
            params![
                batch,
                Utc::now().timestamp(),
                request.scope == ClearScope::All && request.include_saved,
                request.recordings_only
            ],
        )?;
        let chosen = serde_json::to_string(&ids)?;
        if request.recordings_only {
            tx.execute(
                "INSERT INTO history_clear_recordings (clear_batch, entry_id, recording_removed)
                 SELECT ?1, id, recording_removed FROM transcription_history
                 WHERE id IN (SELECT value FROM json_each(?2))",
                params![batch, chosen],
            )?;
            tx.execute(
                "UPDATE transcription_history SET recording_removed = ?1
                 WHERE id IN (SELECT value FROM json_each(?2))",
                params![Utc::now().timestamp().to_string(), chosen],
            )?;
        } else {
            for (mirror, of) in MIRRORS {
                let key = if of == "transcription_history" {
                    "id"
                } else {
                    "entry_id"
                };
                let names = columns(&tx, of)?.join(", ");
                tx.execute(
                    &format!(
                        "INSERT INTO {mirror} (clear_batch, {names}) SELECT ?1, {names} FROM {of}
                         WHERE {key} IN (SELECT value FROM json_each(?2))"
                    ),
                    params![batch, chosen],
                )?;
            }
            tx.execute(
                "INSERT INTO history_clear_context_pieces (clear_batch, entry_id, position, app, digest, text)
                 SELECT ?1, p.entry_id, p.position, p.app, t.digest, t.text
                 FROM entry_context_pieces p JOIN context_piece_texts t ON t.id = p.text_id
                 WHERE p.entry_id IN (SELECT value FROM json_each(?2))",
                params![batch, chosen],
            )?;
            // The pieces go with their entries (`context_piece_history`,
            // `text_piece_history`).
            tx.execute(
                "DELETE FROM transcription_history WHERE id IN (SELECT value FROM json_each(?1))",
                [&chosen],
            )?;
        }
        tx.commit()?;
        Ok(Some((batch, ids)))
    }

    /// Brings clearing `batch` back as it was, where it isn't finished yet;
    /// the ids that came back.
    pub fn undo_clearing(&self, batch: i64) -> Result<Vec<i64>> {
        let mut conn = self.get_connection()?;
        // One transaction as long as the hiding's.
        let back = self.step_on(&mut conn, |conn| self.bring_back_on(conn, batch))?;
        let Some((recordings_only, ids)) = back else {
            return Ok(Vec::new());
        };
        info!(
            "History brought back clearing {batch}: {} entries",
            ids.len()
        );
        self.announce_read_back(&mut conn, &ids, |entry| match recordings_only {
            true => HistoryChange::Updated { entry },
            false => HistoryChange::Added { entry },
        });
        Ok(ids)
    }

    /// Tells the window of the entries `ids` a step changed, as they are
    /// now; one gone meanwhile is left out. They are read in steps of their
    /// own, a page at a time, and told between them: a write that waited
    /// for the step before begins with its end, and couldn't be committed
    /// while a statement here still reads.
    fn announce_read_back(
        &self,
        conn: &mut Connection,
        ids: &[i64],
        change: impl Fn(Box<HistoryEntry>) -> HistoryChange,
    ) {
        for page in ids.chunks(STEP) {
            let read = self.step_on(conn, |conn| {
                let mut entries = Vec::with_capacity(page.len());
                for id in page {
                    match Self::entry_if_there(conn, *id) {
                        Ok(entry) => entries.extend(entry),
                        Err(e) => {
                            warn!("Failed to read history entry {id} after a clearing's step: {e}")
                        }
                    }
                }
                crate::text_piece_history::show_text_parts(conn, &mut entries);
                Ok(entries)
            });
            match read {
                Ok(entries) => {
                    for entry in entries {
                        self.tell(change(Box::new(entry)));
                    }
                }
                Err(e) => warn!("History couldn't be read after a clearing's step: {e}"),
            }
        }
    }

    /// The step of [`Self::undo_clearing`]: whether the clearing took
    /// recordings only, and the ids that came back.
    fn bring_back_on(&self, conn: &mut Connection, batch: i64) -> Result<Option<(bool, Vec<i64>)>> {
        self.prepare_clearing(conn)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let recordings_only: Option<bool> = tx
            .query_row(
                "SELECT recordings_only FROM history_clear_batches WHERE batch = ?1",
                [batch],
                |row| row.get(0),
            )
            .optional()?;
        let Some(recordings_only) = recordings_only else {
            return Ok(None);
        };
        let ids: Vec<i64> = if recordings_only {
            let ids = ids_in(&tx, "history_clear_recordings", "entry_id", batch)?;
            for table in ENTRY_TABLES {
                tx.execute(
                    &format!(
                        "UPDATE {table} SET recording_removed =
                            (SELECT r.recording_removed FROM history_clear_recordings r
                             WHERE r.clear_batch = ?1 AND r.entry_id = {table}.id)
                         WHERE id IN (SELECT entry_id FROM history_clear_recordings WHERE clear_batch = ?1)"
                    ),
                    [batch],
                )?;
            }
            ids
        } else {
            let ids = ids_in(&tx, "history_clear_entries", "id", batch)?;
            for (mirror, of) in MIRRORS {
                let names = columns(&tx, of)?.join(", ");
                tx.execute(
                    &format!(
                        "INSERT INTO {of} ({names}) SELECT {names} FROM {mirror} WHERE clear_batch = ?1"
                    ),
                    [batch],
                )?;
            }
            restore_context_pieces(&tx, batch)?;
            ids
        };
        delete_batch_rows(&tx, batch, None)?;
        tx.commit()?;
        Ok(Some((recordings_only, ids)))
    }

    /// The clearings not finished yet, oldest first.
    pub fn clearings_waiting(&self) -> Result<Vec<i64>> {
        let conn = self.get_connection()?;
        // Without the table nothing was ever cleared.
        if columns(&conn, "history_clear_batches")?.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement =
            conn.prepare("SELECT batch FROM history_clear_batches ORDER BY batch")?;
        let batches = statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(batches)
    }

    /// Finishes every clearing that waits: at the start (one a crash or a
    /// locked file left) and when the app quits.
    pub fn finish_every_clearing(&self) -> Result<Finished> {
        let mut all = Finished::default();
        for batch in self.clearings_waiting()? {
            let done = self.finish_clearing(batch)?;
            all.deleted += done.deleted;
            all.left += done.left;
        }
        Ok(all)
    }

    /// Deletes clearing `batch` for good: the files of its entries first,
    /// then their rows, and the text of each from the requests newer
    /// entries kept. An entry whose file can't be deleted now stays hidden
    /// for the next try.
    pub fn finish_clearing(&self, batch: i64) -> Result<Finished> {
        // One an earlier run left counts as this run's from here on.
        self.last_clearing.fetch_max(batch, Ordering::SeqCst);
        let mut conn = self.get_connection()?;
        let kind: Option<(bool, bool)> = self.step_on(&mut conn, |conn| {
            self.prepare_clearing(conn)?;
            Ok(conn
                .query_row(
                    "SELECT recordings_only, whole FROM history_clear_batches WHERE batch = ?1",
                    [batch],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?)
        })?;
        let Some((recordings_only, whole)) = kind else {
            return Ok(Finished::default());
        };
        let finished = if recordings_only {
            self.finish_recordings(&mut conn, batch)?
        } else {
            self.finish_entries(&mut conn, batch)?
        };
        if whole && finished.left == 0 {
            self.remove_set_aside_databases();
        }
        info!(
            "History finished clearing {batch}: {} deleted, {} left for the next start",
            finished.deleted, finished.left
        );
        Ok(finished)
    }

    fn finish_entries(&self, conn: &mut Connection, batch: i64) -> Result<Finished> {
        // A page at a time, each read, its files deleted and its rows
        // deleted before the next: a dictation saving its entry meanwhile
        // waits for one page at most, never for the whole clearing. The
        // reading is a step too, since the write that waited for the page
        // before couldn't be committed beside it.
        let mut finished = Finished::default();
        let mut after = i64::MIN;
        loop {
            let page = self.step_on(conn, |conn| {
                let mut statement = conn.prepare(&format!(
                    "SELECT {} FROM history_clear_entries
                     WHERE clear_batch = ?1 AND id > ?2 ORDER BY id LIMIT ?3",
                    Self::entry_columns()
                ))?;
                let page = statement
                    .query_map(params![batch, after, STEP as i64], |row| {
                        Ok((
                            row.get::<_, i64>("id")?,
                            row.get::<_, String>("file_name")?,
                            row.get::<_, Option<String>>("spoken_instruction_file")?,
                            // One that can't be read as an entry still has
                            // its files.
                            Self::map_entry_row(row).ok(),
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(page)
            })?;
            let Some(last) = page.last().map(|(id, ..)| *id) else {
                break;
            };
            after = last;
            let mut done = Vec::new();
            let mut deleted: HashMap<i64, Vec<String>> = HashMap::new();
            for (id, file_name, instruction, entry) in page {
                if self.remove_files_of(&file_name, instruction.as_deref()) {
                    done.push(id);
                    deleted.insert(id, entry.as_ref().map(texts_of).unwrap_or_default());
                } else {
                    finished.left += 1;
                }
            }
            self.step_on(conn, |conn| {
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                scrub_kept_requests(&tx, &deleted)?;
                delete_batch_rows(&tx, batch, Some(&done))?;
                tx.commit()?;
                // Within the step's turn: whoever writes next knows of it.
                self.deleted_lately.add(deleted);
                Ok(())
            })?;
            finished.deleted += done.len();
        }
        Ok(finished)
    }

    /// [`Self::stored_recordings_with_conn`], as it would be with every
    /// clearing that waits taken back: the recordings of the entries hidden
    /// and those of a clearing of recordings only, read in one statement, so
    /// that an "Undo" or an end meanwhile counts none twice or not at all.
    pub(crate) fn stored_and_hidden_recordings_with_conn(
        conn: &Connection,
        recordings_dir: &Path,
    ) -> Result<Vec<StoredRecording>> {
        // Without the tables nothing was ever cleared.
        for table in ["history_clear_entries", "history_clear_recordings"] {
            if columns(conn, table)?.is_empty() {
                return Self::stored_recordings_with_conn(conn, recordings_dir);
            }
        }
        let of = |table: &str| {
            format!(
                "SELECT id, file_name, saved, source_name, timestamp, spoken_instruction_file
                 FROM {table}
                 WHERE recording_removed IS NULL
                    OR id IN (SELECT entry_id FROM history_clear_recordings
                              WHERE recording_removed IS NULL)"
            )
        };
        let [history, hidden] = ENTRY_TABLES;
        let select = format!("{} UNION ALL {}", of(history), of(hidden));
        Self::recordings_in(conn, recordings_dir, &select)
    }

    fn finish_recordings(&self, conn: &mut Connection, batch: i64) -> Result<Finished> {
        let rows: Vec<(i64, Option<RecordingFiles>)> = self.step_on(conn, |conn| {
            let mut statement = conn.prepare(
                "SELECT r.entry_id, COALESCE(h.file_name, c.file_name),
                        COALESCE(h.spoken_instruction_file, c.spoken_instruction_file)
                 FROM history_clear_recordings r
                 LEFT JOIN transcription_history h ON h.id = r.entry_id
                 LEFT JOIN history_clear_entries c ON c.id = r.entry_id
                 WHERE r.clear_batch = ?1",
            )?;
            let rows = statement
                .query_map([batch], |row| {
                    let file: Option<String> = row.get(1)?;
                    Ok((
                        row.get(0)?,
                        file.map(|file| (file, row.get(2).ok().flatten())),
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;
        let mut done = Vec::new();
        let mut left = 0;
        for (id, files) in rows {
            match files {
                // The entry is gone meanwhile: so is its recording.
                None => done.push(id),
                Some((file, instruction)) => {
                    if self.remove_files_of(&file, instruction.as_deref()) {
                        done.push(id);
                    } else {
                        left += 1;
                    }
                }
            }
        }
        let chosen = serde_json::to_string(&done)?;
        self.step_on(conn, |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for table in ENTRY_TABLES {
                tx.execute(
                    &format!(
                        "UPDATE {table} SET spoken_instruction_file = NULL
                         WHERE id IN (SELECT value FROM json_each(?1))"
                    ),
                    [&chosen],
                )?;
            }
            delete_batch_rows(&tx, batch, Some(&done))?;
            Ok(tx.commit()?)
        })?;
        Ok(Finished {
            deleted: done.len(),
            left,
        })
    }

    /// Deletes an entry's recording, its instruction's audio, the note
    /// kept beside it and the player's copies; whether nothing of them is
    /// left.
    fn remove_files_of(&self, file_name: &str, instruction: Option<&str>) -> bool {
        let dir = self.recordings_dir();
        let mut gone = true;
        if !file_name.is_empty() {
            gone &= remove_recording_file(dir, file_name);
            gone &= remove_recording_file(
                dir,
                &crate::recordings_without_entry::note_file_name(file_name),
            );
            gone &= remove_recording_file(
                dir,
                &crate::recordings_without_entry::transcript_file_name(file_name),
            );
            gone &= remove_playback_copies(self.playback_dir(), file_name);
        }
        if let Some(instruction) = instruction {
            gone &= remove_recording_file(dir, instruction);
            gone &= remove_playback_copies(self.playback_dir(), instruction);
        }
        gone
    }

    /// The databases an earlier start set aside as unreadable
    /// (`history_open`) beside the live one, without the files that belong
    /// to one (`-journal`, `-wal`, `-shm`).
    fn set_aside_databases(&self) -> Vec<PathBuf> {
        let Some(dir) = self.db_path().parent() else {
            return Vec::new();
        };
        let Ok(files) = fs::read_dir(dir) else {
            return Vec::new();
        };
        files
            .flatten()
            .filter(|file| {
                let name = file.file_name();
                let name = name.to_string_lossy();
                name.starts_with(SET_ASIDE_PREFIX)
                    && !["-journal", "-wal", "-shm"]
                        .iter()
                        .any(|suffix| name.ends_with(suffix))
            })
            .map(|file| file.path())
            .collect()
    }

    /// Removes every database an earlier start set aside as unreadable
    /// (`history_open`), with the files beside it.
    fn remove_set_aside_databases(&self) {
        let Some(dir) = self.db_path().parent() else {
            return;
        };
        let Ok(files) = fs::read_dir(dir) else {
            return;
        };
        for file in files.flatten() {
            let name = file.file_name();
            if name.to_string_lossy().starts_with(SET_ASIDE_PREFIX) {
                match fs::remove_file(file.path()) {
                    Ok(()) => info!("Removed {} with History's clearing", name.to_string_lossy()),
                    Err(e) => warn!("Couldn't remove {}: {e}", name.to_string_lossy()),
                }
            }
        }
    }

    /// Gives the space deleted rows took back to the disk (`VACUUM`): after
    /// a clearing, outside a dictation's way, since it holds the database
    /// while it runs. How long it took.
    pub fn give_space_back(&self) -> Result<Duration> {
        let started = std::time::Instant::now();
        let mut conn = self.get_connection()?;
        self.step_on(&mut conn, |conn| Ok(conn.execute_batch("VACUUM")?))?;
        let took = started.elapsed();
        debug!("History's VACUUM took {took:?}");
        Ok(took)
    }

    /// Brings History's own clock forward to now and keeps it, and notes
    /// every entry made since the last note at it (also one a clearing
    /// hides now), in one transaction; the computer's clock, the clock, and
    /// the newest id noted, up to which an entry without a note is from
    /// before History noted its clock. The first note notes nothing: what
    /// is there then is judged by its time alone, as it was before.
    fn note_clock(&self, limit: &AgeLimit) -> Result<(i64, TrustedClock, i64)> {
        // After each dictation, whose next writes wait behind this one.
        self.write(|conn| self.note_clock_on(conn, limit))
    }

    /// [`Self::note_clock`] in its turn.
    fn note_clock_on(
        &self,
        conn: &mut Connection,
        limit: &AgeLimit,
    ) -> Result<(i64, TrustedClock, i64)> {
        self.prepare_clearing(conn)?;
        if !columns(conn, "history_clock")?.contains(&"stamped_up_to".to_string()) {
            // A clock an earlier build of this kept, before entries were
            // noted.
            conn.execute(
                "ALTER TABLE history_clock ADD COLUMN stamped_up_to INTEGER",
                [],
            )?;
        }
        let now = (limit.clock)();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let before: Option<(TrustedClock, Option<i64>)> = tx
            .query_row(
                "SELECT trusted, uptime, stamped_up_to FROM history_clock WHERE id = 1",
                [],
                |row| {
                    Ok((
                        TrustedClock {
                            trusted: row.get(0)?,
                            uptime: row.get(1)?,
                        },
                        row.get(2)?,
                    ))
                },
            )
            .optional()?;
        let newest: Option<i64> = tx.query_row(
            "SELECT MAX(timestamp) FROM transcription_history",
            [],
            |row| row.get(0),
        )?;
        let clock = TrustedClock::advance(
            before.map(|(clock, _)| clock),
            now,
            limit.uptime.since_boot(),
            newest,
        );
        // Ids are never used twice (AUTOINCREMENT): the highest one handed
        // out, the hidden entries' too.
        let last_id: i64 = tx
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = 'transcription_history'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if let Some((_, Some(noted_up_to))) = before {
            for table in ENTRY_TABLES {
                tx.execute(
                    &format!(
                        "UPDATE {table} SET {CLOCK_NOTED_COLUMN} = ?1
                         WHERE id > ?2 AND {CLOCK_NOTED_COLUMN} IS NULL"
                    ),
                    params![clock.trusted, noted_up_to],
                )?;
            }
        }
        let noted_up_to = match before {
            Some((_, Some(noted_up_to))) => noted_up_to.max(last_id),
            _ => last_id,
        };
        tx.execute(
            "INSERT INTO history_clock (id, trusted, uptime, stamped_up_to) VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET trusted = ?1, uptime = ?2, stamped_up_to = ?3",
            params![clock.trusted, clock.uptime, noted_up_to],
        )?;
        tx.commit()?;
        Ok((now, clock, noted_up_to))
    }

    /// The scope the limit `keep` takes now, by the clock as [`Self::
    /// note_clock`] noted it, with the newest id noted; `None` for none.
    fn beyond(
        &self,
        limit: &AgeLimit,
        keep: HistoryKeepFor,
    ) -> Result<Option<(ClearRequest, i64)>> {
        let (now, clock, noted_up_to) = self.note_clock(limit)?;
        let Some(before) = clock.cutoff(now, keep) else {
            return Ok(None);
        };
        Ok(Some((
            ClearRequest {
                scope: ClearScope::OlderThan { before },
                include_saved: false,
                recordings_only: false,
                counted_up_to: None,
            },
            noted_up_to,
        )))
    }

    /// What the limit `keep` would delete now, for the question before it
    /// is chosen: the entries older than it, those a clearing hides
    /// included, `saved` of them with ★, which stay. Nothing without the
    /// limit set ([`Self::set_age_limit`]).
    pub fn count_beyond(&self, keep: HistoryKeepFor) -> Result<ClearCount> {
        let Some(limit) = self.age_limit.get() else {
            return Ok(ClearCount::default());
        };
        match self.beyond(limit, keep)? {
            Some((request, noted_up_to)) => self.count_to_clear_by(&request, Some(noted_up_to)),
            None => Ok(ClearCount::default()),
        }
    }

    /// Applies the limit by age: brings History's own clock forward, notes
    /// the entries made since at it, and deletes, for good and without
    /// "Undo", every entry without ★ older than the limit by that clock and
    /// by the computer's (`history_keep::aged_beyond`); how many. The clock
    /// and the notes are kept also where the limit is for ever, so that a
    /// limit chosen later finds every entry noted.
    pub fn apply_age_limit(&self) -> Result<usize> {
        let Some(limit) = self.age_limit.get() else {
            return Ok(0);
        };
        let keep = (limit.keep)();
        let Some((request, noted_up_to)) = self.beyond(limit, keep)? else {
            return Ok(0);
        };
        let Some((batch, _)) = self.hide_with_ids_by(&request, Some(noted_up_to))? else {
            return Ok(0);
        };
        let finished = self.finish_clearing(batch.batch)?;
        info!(
            "History's limit of {keep:?} deleted {} entries older than {:?}",
            finished.deleted, request.scope
        );
        Ok(finished.deleted)
    }
}

/// The files of the entries clearings hid and haven't finished: no
/// recording without an entry, but one whose entry is to go.
pub(crate) fn files_waiting(conn: &Connection) -> Result<Vec<String>> {
    if columns(conn, "history_clear_entries")?.is_empty() {
        return Ok(Vec::new());
    }
    let mut statement =
        conn.prepare("SELECT file_name, spoken_instruction_file FROM history_clear_entries")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut files = Vec::new();
    for row in rows {
        let (recording, instruction) = row?;
        files.push(recording);
        files.extend(instruction);
    }
    Ok(files)
}

/// The ids of `batch` in `table`'s column `key`.
fn ids_in(tx: &Transaction<'_>, table: &str, key: &str, batch: i64) -> Result<Vec<i64>> {
    let mut statement = tx.prepare(&format!(
        "SELECT {key} FROM {table} WHERE clear_batch = ?1 ORDER BY {key}"
    ))?;
    let ids = statement
        .query_map([batch], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(ids)
}

/// The context pieces of `batch` back with their entries, each text found
/// again where another entry still names it, else kept anew.
fn restore_context_pieces(tx: &Transaction<'_>, batch: i64) -> Result<()> {
    let pieces: Vec<(i64, i64, Option<String>, String, String)> = {
        let mut statement = tx.prepare(
            "SELECT entry_id, position, app, digest, text FROM history_clear_context_pieces
             WHERE clear_batch = ?1 ORDER BY entry_id, position",
        )?;
        let pieces = statement
            .query_map([batch], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        pieces
    };
    for (entry_id, position, app, digest, text) in pieces {
        let found: Option<i64> = tx
            .query_row(
                "SELECT id FROM context_piece_texts WHERE digest = ?1 AND text = ?2 LIMIT 1",
                params![digest, text],
                |row| row.get(0),
            )
            .optional()?;
        let text_id = match found {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO context_piece_texts (digest, text) VALUES (?1, ?2)",
                    params![digest, text],
                )?;
                tx.last_insert_rowid()
            }
        };
        tx.execute(
            "INSERT INTO entry_context_pieces (entry_id, position, text_id, app) VALUES (?1, ?2, ?3, ?4)",
            params![entry_id, position, text_id, app],
        )?;
    }
    Ok(())
}

/// Deletes `batch`'s waiting rows: of the entries `only` names, or all;
/// the clearing itself once nothing of it waits.
fn delete_batch_rows(tx: &Transaction<'_>, batch: i64, only: Option<&[i64]>) -> Result<()> {
    let chosen = only.map(|ids| serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()));
    let tables = [
        ("history_clear_entries", "id"),
        ("history_clear_text_pieces", "entry_id"),
        ("history_clear_context_pieces", "entry_id"),
        ("history_clear_recordings", "entry_id"),
    ];
    for (table, key) in tables {
        if columns(tx, table)?.is_empty() {
            continue;
        }
        match &chosen {
            Some(ids) => tx.execute(
                &format!(
                    "DELETE FROM {table} WHERE clear_batch = ?1
                     AND {key} IN (SELECT value FROM json_each(?2))"
                ),
                params![batch, ids],
            )?,
            None => tx.execute(
                &format!("DELETE FROM {table} WHERE clear_batch = ?1"),
                [batch],
            )?,
        };
    }
    let waiting: i64 = tables
        .iter()
        .filter(|(table, _)| columns(tx, table).is_ok_and(|c| !c.is_empty()))
        .map(|(table, _)| {
            tx.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE clear_batch = ?1"),
                [batch],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(1)
        })
        .sum();
    if waiting == 0 {
        tx.execute(
            "DELETE FROM history_clear_batches WHERE batch = ?1",
            [batch],
        )?;
    }
    Ok(())
}

/// The requests entries keep (their versions and their failed step), in
/// History and among the clearings that wait, without the texts of the
/// entries `deleted`.
fn scrub_kept_requests(tx: &Transaction<'_>, deleted: &HashMap<i64, Vec<String>>) -> Result<()> {
    if deleted.is_empty() {
        return Ok(());
    }
    for table in ENTRY_TABLES {
        let rows: Vec<(i64, Option<String>, Option<String>)> = {
            let mut statement = tx.prepare(&format!(
                "SELECT id, versions, failed_step FROM {table}
                 WHERE versions LIKE '%context_entry_ids%'
                    OR failed_step LIKE '%context_entry_ids%'
                    OR failed_step LIKE '%\"earlier\"%'"
            ))?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for (id, versions, failed_step) in rows {
            for (column, stored) in [("versions", versions), ("failed_step", failed_step)] {
                let Some(stored) = stored else { continue };
                if let Some(scrubbed) = scrub_deleted_context(&stored, deleted) {
                    tx.execute(
                        &format!("UPDATE {table} SET {column} = ?1 WHERE id = ?2"),
                        params![scrubbed, id],
                    )?;
                    debug!("History took deleted context out of entry {id}'s {column}");
                }
            }
        }
    }
    Ok(())
}

/// Removes the player's copies of `recording` in `dir` (`recording::
/// write_playback_wav`: `<stem>-<nanoseconds>.wav`); whether none is left.
fn remove_playback_copies(dir: &Path, recording: &str) -> bool {
    let Some(stem) = Path::new(recording).file_stem().and_then(|s| s.to_str()) else {
        return true;
    };
    let Ok(files) = fs::read_dir(dir) else {
        return true;
    };
    let prefix = format!("{stem}-");
    let mut gone = true;
    for file in files.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        let is_copy = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".wav"))
            .is_some_and(|nanos| !nanos.is_empty() && nanos.bytes().all(|b| b.is_ascii_digit()));
        if is_copy {
            gone &= remove_recording_file(dir, &name);
        }
    }
    gone
}

/// The start's part of the limit by age, before anything applies it: a new
/// installation (`history_keep::for_new_installation`, by
/// [`HistoryManager::install_signs`]) has `store` keep the limit it gets;
/// every other start changes nothing. Called once History is open and
/// before this start's first dictation; `settings_file_new` is what opening
/// the settings file found.
pub fn at_start(
    history: &HistoryManager,
    settings_file_new: bool,
    store: impl FnOnce(HistoryKeepFor) -> std::result::Result<(), String>,
) {
    let signs = history.install_signs(settings_file_new);
    match danywhere_core::history_keep::for_new_installation(signs) {
        Some(keep) => match store(keep) {
            Ok(()) => info!("A new installation: History keeps its entries for {keep:?}"),
            Err(e) => warn!("History's limit for a new installation couldn't be stored: {e}"),
        },
        None => debug!("History's limit stays as stored ({signs:?})"),
    }
}

pub mod clearings;
#[cfg(any(test, feature = "test-support"))]
pub mod held;
pub(crate) mod lately;
pub(crate) mod write_turn;

#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;
