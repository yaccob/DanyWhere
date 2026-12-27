use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, Utc};
use log::{debug, error, info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use rusqlite_migration::{MigrationDefinitionError, Migrations, M};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use danywhere_core::app_paths::AppPaths;
use danywhere_core::events::{CoreEvent, EventSink, HistoryChange};
#[cfg(any(test, feature = "test-support"))]
use danywhere_core::history_entry::SpokenInstruction;
use danywhere_core::history_entry::{HistoryEntry, NewEntry, TranscribedWith};
use danywhere_core::language_decision::{LanguageDecision, LanguageSource};
use danywhere_core::settings::RecordingStorageLimit;

/// Database migrations for transcription history.
/// Each migration is applied in order. The library tracks which migrations
/// have been applied using SQLite's user_version pragma.
///
/// Note: For users upgrading from tauri-plugin-sql, migrate_from_tauri_plugin_sql()
/// converts the old _sqlx_migrations table tracking to the user_version pragma,
/// ensuring migrations don't re-run on existing databases.
static MIGRATIONS: &[M] = &[
    M::up(
        "CREATE TABLE IF NOT EXISTS transcription_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_name TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            saved BOOLEAN NOT NULL DEFAULT 0,
            title TEXT NOT NULL,
            transcription_text TEXT NOT NULL
        );",
    ),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_processed_text TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_prompt TEXT;"),
    M::up("ALTER TABLE transcription_history ADD COLUMN post_process_requested BOOLEAN NOT NULL DEFAULT 0;"),
];

/// Nullable columns added outside [`MIGRATIONS`]; see
/// [`HistoryManager::apply_migrations`].
/// `recording_removed` holds when the storage limit deleted the entry's
/// recording (Unix seconds); the transcript stays. DanyWhere: or
/// [`RECORDING_NOT_SAVED`] when its recording couldn't be saved.
/// DanyWhere: `transcription_correction` to `post_processed_from_correction`
/// hold the user's corrections from before versions, which an entry's
/// versions are derived from until `versions` holds them, see
/// `history_versions`; the `window_*` to `word_replacements` columns the
/// window a dictation was made in and its context, see `dictation_context`;
/// `transcription_model` the id of the speech model of the latest
/// transcription; `spoken_instruction` and `spoken_instruction_file` the
/// instruction spoken for a dictation's post-processing and the file of its
/// audio (see [`HistoryEntry::spoken_instruction`]); `selected_text` and
/// `selected_text_sent` the text selected when it was dictated, when it went
/// along, and when it left the computer (`selection_history`);
/// `dictation_profile` to `delivered` what a dictation's entry keeps of its
/// making and delivery (`dictation_record_history`); `context_outcome` what
/// became of its context when it was last post-processed
/// (`history_context::OUTCOME_COLUMN`).
const ADDED_COLUMNS: &[&str] = &[
    "source_name",
    "language",
    "language_source",
    "recording_removed",
    "transcription_correction",
    "post_processed_correction",
    "post_processed_from_correction",
    "window_app_id",
    "window_app_name",
    "window_title",
    "context_entry_ids",
    "sent_as_context",
    "word_replacements",
    "versions",
    "transcription_model",
    "spoken_instruction",
    "spoken_instruction_file",
    "selected_text",
    "selected_text_sent",
    "dictation_profile",
    "dictation_end",
    "post_process_failure",
    "delivered",
    "context_outcome",
    "failed_requests",
    // DanyWhere: when it last may have gone out as context
    // (`history_context::MAYBE_SENT_AS_CONTEXT_COLUMN`).
    "sent_as_context_maybe",
    // DanyWhere: why the server didn't write the text
    // (`dictation_record_history::SERVER_NEEDED_COLUMN`).
    "server_needed",
    // DanyWhere: whether the dictation or the file's transcription itself
    // asked for post-processing, kept once History or the redo changes
    // `post_process_requested` (`history_stack::store_stack`).
    "own_post_process_requested",
    // DanyWhere: the servers that got the entry's recording, apart from its
    // versions (`sent_recording_history`).
    "recording_servers",
    // DanyWhere: the entry's last post-processing that gave no text
    // (`failed_step_history`).
    "failed_step",
    // DanyWhere: whether no transcription of its recording ended yet
    // (`dictation_record_history::NOT_TRANSCRIBED_COLUMN`).
    "not_transcribed",
];

/// Every column a [`HistoryEntry`] is read from.
const ENTRY_COLUMNS: &str = "id, file_name, timestamp, saved, title, transcription_text, \
    post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
    language_source, recording_removed, transcription_correction, post_processed_correction, \
    post_processed_from_correction, window_app_id, window_app_name, window_title, \
    context_entry_ids, sent_as_context, word_replacements, versions, transcription_model, \
    spoken_instruction, spoken_instruction_file, selected_text, selected_text_sent, \
    dictation_profile, dictation_end, post_process_failure, delivered, context_outcome, \
    failed_requests, sent_as_context_maybe, server_needed, own_post_process_requested, \
    recording_servers, failed_step, not_transcribed";

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct PaginatedHistory {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
}

/// One recording as the storage limit sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRecording {
    pub id: i64,
    pub bytes: u64,
    /// Starred entries are never deleted automatically.
    pub saved: bool,
    /// Transcribed files are never deleted automatically.
    pub is_file: bool,
    pub timestamp: i64,
}

/// What History's recordings take, for the storage setting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordingStorageUsage {
    /// All recordings.
    pub total_bytes: u64,
    /// Starred entries and transcribed files, which are never deleted
    /// automatically.
    pub protected_bytes: u64,
}

/// The recordings to delete so the rest fit in `limit` bytes (`None`:
/// unlimited): the oldest first, never a starred entry or a transcribed
/// file. These still count, so when they alone exceed the limit every
/// other recording goes, except the newest: what was just dictated can
/// always be played and transcribed again, even if that goes over the
/// limit by one recording.
pub fn recordings_to_remove(recordings: &[StoredRecording], limit: Option<u64>) -> Vec<i64> {
    let Some(limit) = limit else {
        return Vec::new();
    };
    let mut total: u64 = recordings.iter().map(|r| r.bytes).sum();
    if total <= limit {
        return Vec::new();
    }

    let mut removable: Vec<&StoredRecording> = recordings
        .iter()
        .filter(|r| !r.saved && !r.is_file)
        .collect();
    removable.sort_by_key(|r| (r.timestamp, r.id));
    // The newest recording is never removed.
    removable.pop();

    let mut remove = Vec::new();
    for recording in removable {
        if total <= limit {
            break;
        }
        total = total.saturating_sub(recording.bytes);
        remove.push(recording.id);
    }
    remove
}

/// How much the recordings take, and how much of it is never deleted.
pub fn storage_usage(recordings: &[StoredRecording]) -> RecordingStorageUsage {
    recordings
        .iter()
        .fold(RecordingStorageUsage::default(), |mut usage, r| {
            usage.total_bytes += r.bytes;
            if r.saved || r.is_file {
                usage.protected_bytes += r.bytes;
            }
            usage
        })
}

/// DanyWhere: the recordings' storage limit, read each time it is applied.
pub type StorageLimit = Arc<dyn Fn() -> RecordingStorageLimit + Send + Sync>;

/// DanyWhere: holds no `AppHandle`, so a test can open it in a folder of its
/// own ([`HistoryManager::open`]); [`HistoryManager::new`] opens it in the
/// app's data folder with the storage limit of the settings file.
pub struct HistoryManager {
    /// Where History tells the frontend that entries changed.
    events: Arc<dyn EventSink>,
    pub(crate) storage_limit: StorageLimit,
    recordings_dir: PathBuf,
    /// Decoded WAV copies of Opus recordings for the player.
    playback_dir: PathBuf,
    db_path: PathBuf,
    /// DanyWhere: whether the database is open for use, and trying again
    /// while it isn't (`history_open`).
    pub(crate) availability: crate::history_open::Availability,
    /// DanyWhere: whether `history.db` was there before the start opened
    /// it as it was, so its entries name the recordings in
    /// `recordings_dir`, and if so, the names of the files there then: a
    /// recording that isn't among them belongs to a dictation of this start
    /// (`recordings_without_entry`).
    /// Set once by [`Self::open`] or [`Self::open_or_recover`]; never by a
    /// later try after History was unavailable or its file was set aside.
    pub(crate) opened: std::sync::OnceLock<Option<HashSet<String>>>,
    /// DanyWhere: how long entries stay, set once by the app
    /// (`history_clear::AgeLimit`); without it none goes by age.
    pub(crate) age_limit: std::sync::OnceLock<crate::history_clear::AgeLimit>,
    /// DanyWhere: whether this start has yet to convert the WAV recordings
    /// ([`Self::convert_wav_recordings`]). Until then the storage limit
    /// waits: a dictation meanwhile would delete recordings for a size they
    /// are about to lose. Only the app's History ([`Self::new`]) has a
    /// start that converts.
    pub(crate) conversion_waits: AtomicBool,
    /// DanyWhere: whether a commit waits until the disk holds it (the
    /// app's History always; [`Self::open_without_flushes`] not).
    flushes: bool,
    /// DanyWhere: the writes and the clearings' steps take turns
    /// (`history_clear::write_turn`).
    pub(crate) write_turn: crate::history_clear::write_turn::WriteTurn,
    /// DanyWhere: the texts of the entries deleted for good in the last
    /// moments, which a version "Undo" brings back must not bring along
    /// (`history_clear::lately`).
    pub(crate) deleted_lately: crate::history_clear::lately::DeletedLately,
    /// DanyWhere: the highest number a clearing had in this run; none gets
    /// one of them again (`history_clear`, `hide_on`).
    pub(crate) last_clearing: std::sync::atomic::AtomicI64,
    /// DanyWhere: what a dictation stores here, on a thread of its own
    /// beside its text's way (`save_queue`).
    save_queue: crate::save_queue::SaveQueue,
    /// DanyWhere: what a test does to each connection as it opens, so that
    /// it can hold one in the middle of its work.
    #[cfg(test)]
    pub(crate) on_connect: std::sync::OnceLock<OnConnect>,
}

/// How long a connection waits for a lock: rusqlite's default.
const SQLITE_BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// See [`HistoryManager::on_connect`].
#[cfg(test)]
pub(crate) type OnConnect = Box<dyn Fn(&mut Connection) + Send + Sync>;

/// A transcription's language as its two columns.
fn split_language(language: Option<LanguageDecision>) -> (Option<String>, Option<LanguageSource>) {
    match language {
        Some(decision) => (decision.language, Some(decision.source)),
        None => (None, None),
    }
}

/// DanyWhere: the file a spoken instruction's audio goes in, named after
/// the recording of its dictation, in the same folder and format:
/// `handy-1764180000.opus` → `handy-1764180000-instruction.opus`.
pub fn spoken_instruction_file_name(recording: &str) -> String {
    let stem = Path::new(recording)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(recording);
    crate::recording::recording_file_name(&format!("{stem}-instruction"))
}

/// DanyWhere: what `recording_removed` holds instead of a time for an entry
/// whose recording couldn't be saved and checked
/// ([`HistoryManager::recording_not_saved`]). A text, as the times are:
/// 0.9.0 reads the column as an optional text and takes any value as
/// removed, so it shows such an entry as one the storage limit emptied.
const RECORDING_NOT_SAVED: &str = "not-saved";

/// DanyWhere: why nothing is read or stored of entry `id`: it was deleted,
/// or a clearing took it, the sentence a job on it ends with too
/// (`danywhere-transcription`'s `transcription_jobs`).
pub(crate) fn entry_gone(id: i64) -> anyhow::Error {
    anyhow!("History entry {id} not found")
}

/// DanyWhere: deletes the recording file `file_name` in `recordings_dir`,
/// if it is there; whether it is gone.
pub(crate) fn remove_recording_file(recordings_dir: &Path, file_name: &str) -> bool {
    let path = recordings_dir.join(file_name);
    match fs::remove_file(&path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            error!("Failed to delete recording {}: {}", file_name, e);
            false
        }
    }
}

/// Stores what History keeps of `new` beside its row, just inserted as
/// `entry`, in the row's transaction. A part that only this part's data or
/// table keeps from being stored is left out with a warning, since the
/// entry is worth more than it; whatever keeps the database from storing
/// anything (a full disk) fails the write.
fn store_what_belongs(conn: &Connection, entry: &HistoryEntry, new: &NewEntry<'_>) -> Result<()> {
    let part = |what: &str, stored: Result<()>| match stored {
        Err(e) if only_this_part_failed(&e) => {
            warn!("Couldn't store {what} of a new entry: {e}");
            Ok(())
        }
        stored => stored,
    };
    let (id, context) = (entry.id, &entry.window_context);
    if *context != Default::default() {
        let earlier = context
            .context_requested
            .then_some(context.context_entry_ids.as_slice());
        let (window, words) = (context.app(), &context.word_replacements);
        part(
            "the window",
            crate::history_context::record_entry_context(conn, id, window.as_ref(), words, earlier),
        )?;
        let outcome = context.context_outcome.as_ref();
        part(
            "what became of the context",
            crate::history_context::record_context_outcome(conn, id, outcome).map(|_| ()),
        )?;
    }
    if !new.pieces.is_empty() {
        part(
            "the collected context",
            crate::context_piece_history::put_entry_pieces(conn, id, new.pieces),
        )?;
    }
    if let Some(pieces) = new.text_pieces.filter(|pieces| !pieces.is_empty()) {
        part(
            "the text pieces",
            crate::text_piece_history::put_entry_text_pieces(conn, id, pieces),
        )?;
    }
    if entry.recording_not_saved {
        conn.execute(
            "UPDATE transcription_history SET recording_removed = ?1 WHERE id = ?2",
            params![RECORDING_NOT_SAVED, id],
        )?;
    }
    Ok(())
}

/// Whether `error` says nothing against the rest of the write: a value that
/// can't be written as JSON, a table or a value the database refuses.
fn only_this_part_failed(error: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode;
    match error.downcast_ref::<rusqlite::Error>() {
        Some(error) => matches!(
            error.sqlite_error_code(),
            None | Some(
                ErrorCode::Unknown | ErrorCode::ConstraintViolation | ErrorCode::TypeMismatch
            )
        ),
        None => true,
    }
}

impl HistoryManager {
    /// History in the app's data folder (`paths`): changes go to `events`
    /// (the frontend's `history-update-payload`), and the storage limit is
    /// the one in `settings`, read whenever it is applied. Needs no app
    /// (layer rework, step 1e-a).
    ///
    /// DanyWhere: opens whatever state the database is in, and tells
    /// `notices` when it couldn't use it as it was (review finding 8,
    /// [`Self::open_or_recover`]); fails only without a data folder.
    pub fn new(
        paths: &AppPaths,
        events: Arc<dyn EventSink>,
        settings: Arc<dyn danywhere_core::settings::SettingsFile + Send + Sync>,
        notices: Arc<dyn danywhere_core::notice_board::NoticeBoard>,
    ) -> Result<(Self, crate::history_open::HistoryStart)> {
        let app_data_dir = paths.data_dir()?;
        let (history, start) = Self::open_or_recover(
            &app_data_dir,
            events,
            Arc::new(move || danywhere_core::settings::load(&*settings).recording_storage_limit),
            notices,
            Local::now().naive_local(),
        );
        history.conversion_waits.store(true, Ordering::Release);
        Ok((history, start))
    }

    /// DanyWhere: History in `app_data_dir`, without the app: changes go to
    /// `events`, and `storage_limit` is asked whenever the limit is applied.
    /// Fails when the database can't be opened as it is; the app opens with
    /// [`Self::open_or_recover`].
    pub fn open(
        app_data_dir: &Path,
        events: Arc<dyn EventSink>,
        storage_limit: StorageLimit,
    ) -> Result<Self> {
        let manager = Self::unopened(
            app_data_dir,
            events,
            storage_limit,
            crate::history_open::Availability::open(),
        );
        let existed = manager.db_path().is_file();
        manager.prepare()?;
        manager.mark_opened(existed);
        Ok(manager)
    }

    /// DanyWhere: [`Self::open`] for tests that run a dictation against a
    /// real History: its commits never wait for the disk to flush, and its
    /// rollback journal stays in memory. A commit that flushes takes as long
    /// as the machine's disk does, which on a busy CI machine is seconds
    /// (each test's History lives in a folder of its own and goes with it,
    /// so nothing needs to outlast a crash).
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_without_flushes(
        app_data_dir: &Path,
        events: Arc<dyn EventSink>,
        storage_limit: StorageLimit,
    ) -> Result<Self> {
        let mut manager = Self::unopened(
            app_data_dir,
            events,
            storage_limit,
            crate::history_open::Availability::open(),
        );
        manager.flushes = false;
        let existed = manager.db_path().is_file();
        manager.prepare()?;
        manager.mark_opened(existed);
        Ok(manager)
    }

    /// DanyWhere: History in `app_data_dir` before its folder and database
    /// are prepared ([`Self::prepare`]).
    pub(crate) fn unopened(
        app_data_dir: &Path,
        events: Arc<dyn EventSink>,
        storage_limit: StorageLimit,
        availability: crate::history_open::Availability,
    ) -> Self {
        Self {
            events,
            storage_limit,
            recordings_dir: app_data_dir.join("recordings"),
            playback_dir: app_data_dir.join("recording-playback"),
            db_path: app_data_dir.join("history.db"),
            availability,
            opened: std::sync::OnceLock::new(),
            age_limit: std::sync::OnceLock::new(),
            conversion_waits: AtomicBool::new(false),
            flushes: true,
            write_turn: Default::default(),
            deleted_lately: Default::default(),
            last_clearing: Default::default(),
            save_queue: Default::default(),
            #[cfg(test)]
            on_connect: std::sync::OnceLock::new(),
        }
    }

    /// DanyWhere: notes once that the start opened History, and, where
    /// `history.db` `existed` before, which files the recordings' folder
    /// holds now (see [`Self::there_before`]).
    pub(crate) fn mark_opened(&self, existed: bool) {
        self.opened.get_or_init(|| {
            existed.then(|| crate::recordings_without_entry::names_in(&self.recordings_dir))
        });
    }

    /// DanyWhere: makes the recordings' folder and brings the database up
    /// to date, synchronously.
    pub(crate) fn prepare(&self) -> Result<()> {
        if !self.recordings_dir.exists() {
            fs::create_dir_all(&self.recordings_dir)?;
            debug!("Created recordings directory: {:?}", self.recordings_dir);
        }
        self.init_database()
    }

    /// DanyWhere: the queue of what dictations store here (`save_queue`).
    pub fn save_queue(&self) -> &crate::save_queue::SaveQueue {
        &self.save_queue
    }

    /// DanyWhere: the database's file.
    pub(crate) fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn init_database(&self) -> Result<()> {
        info!("Initializing database at {:?}", self.db_path);

        let mut conn = self.connect()?;
        // DanyWhere: how long to wait for another program's lock.
        conn.busy_timeout(self.availability.busy_timeout())?;
        conn.pragma_update(None, "secure_delete", true)?;

        // Handle migration from tauri-plugin-sql to rusqlite_migration
        // tauri-plugin-sql used _sqlx_migrations table, rusqlite_migration uses user_version pragma
        self.migrate_from_tauri_plugin_sql(&conn)?;

        // Validate migrations in debug builds
        #[cfg(debug_assertions)]
        Migrations::new(MIGRATIONS.to_vec())
            .validate()
            .expect("Invalid migrations");

        // Get current version before migration
        let version_before: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        debug!("Database version before migration: {}", version_before);

        Self::apply_migrations(&mut conn)?;

        // Get version after migration
        let version_after: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if version_after > version_before {
            info!(
                "Database migrated from version {} to {}",
                version_before, version_after
            );
        } else {
            debug!("Database already at latest version {}", version_after);
        }

        Ok(())
    }

    /// Bring the schema up to date. A newer Handy's database opens as is:
    /// migrations only add columns, and every query names its columns.
    // DanyWhere: pub so `history_versions` can test on a real schema.
    pub fn apply_migrations(conn: &mut Connection) -> Result<()> {
        match Migrations::new(MIGRATIONS.to_vec()).to_latest(conn) {
            Err(rusqlite_migration::Error::MigrationDefinition(
                MigrationDefinitionError::DatabaseTooFarAhead,
            )) => {
                warn!("history.db is from a newer version of Handy; opening it without migrating")
            }
            other => other?,
        }

        // DanyWhere: what lies beside the migrations goes in one transaction.
        // Each statement on its own was a transaction of its own, with its
        // journal written, flushed and deleted: about 40 for a new database,
        // which on Windows wait many milliseconds each for the disk.
        let tx = conn.transaction()?;
        // Not a migration: a higher user_version makes released builds refuse
        // the database, while an extra nullable column is invisible to them.
        let mut added = Vec::new();
        for column in ADDED_COLUMNS {
            if !Self::has_column(&tx, column)? {
                tx.execute(
                    &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
                    [],
                )?;
                added.push(*column);
            }
        }
        // DanyWhere: when History's own clock noted the entry, a number
        // (`history_clear::CLOCK_NOTED_COLUMN`).
        let noted = crate::history_clear::CLOCK_NOTED_COLUMN;
        if !Self::has_column(&tx, noted)? {
            tx.execute(
                &format!("ALTER TABLE transcription_history ADD COLUMN {noted} INTEGER"),
                [],
            )?;
            added.push(noted);
        }
        // DanyWhere: the collected context's pieces, in tables of their own
        // beside the entries (`context_piece_history`).
        crate::context_piece_history::create_schema(&tx)?;
        // DanyWhere: and the text pieces a dictation put in, beside them
        // (`text_piece_history`).
        crate::text_piece_history::create_schema(&tx)?;
        tx.commit()?;
        for column in added {
            info!("Added the {column} column to transcription history");
        }
        // DanyWhere: and the indexes History's choice "Profile"
        // (`history_query`) and its lists of apps and windows
        // (`history_places`) read, outside that transaction: every query is
        // right without them, only slower, so a failure never keeps History
        // from opening: making one reads every row, and one damaged entry, a
        // full disk or a file that can't be written would otherwise set the
        // whole History aside or leave it unavailable. The next start tries
        // again. One transaction for both, for its one wait for the disk; one
        // that can't be made leaves the other.
        if let Err(e) = Self::create_indexes(conn) {
            warn!("History's indexes couldn't be stored ({e}); its lists read the rows");
        }

        Ok(())
    }

    fn create_indexes(conn: &mut Connection) -> Result<()> {
        let tx = conn.transaction()?;
        if let Err(e) = crate::history_query::create_profile_index(&tx) {
            warn!("History's index of profiles couldn't be made ({e}); the choice \"Profile\" reads the rows");
        }
        if let Err(e) = crate::history_places::create_places_index(&tx) {
            warn!("History's index of apps and windows couldn't be made ({e}); their lists read the rows");
        }
        tx.commit()?;
        Ok(())
    }

    fn has_column(conn: &Connection, name: &str) -> Result<bool> {
        Ok(conn.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('transcription_history') WHERE name = ?1",
            [name],
            |row| row.get(0),
        )?)
    }

    /// Migrate from tauri-plugin-sql's migration tracking to rusqlite_migration's.
    /// tauri-plugin-sql used a _sqlx_migrations table, while rusqlite_migration uses
    /// SQLite's user_version pragma. This function checks if the old system was in use
    /// and sets the user_version accordingly so migrations don't re-run.
    fn migrate_from_tauri_plugin_sql(&self, conn: &Connection) -> Result<()> {
        // Check if the old _sqlx_migrations table exists. DanyWhere: a
        // failure goes up; taken as "no table", a file another program holds
        // cost the start its lock wait twice, here and at the next query.
        let has_sqlx_migrations: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
            [],
            |row| row.get(0),
        )?;

        if !has_sqlx_migrations {
            return Ok(());
        }

        // Check current user_version
        let current_version: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if current_version > 0 {
            // Already migrated to rusqlite_migration system
            return Ok(());
        }

        // Get the highest version from the old migrations table
        let old_version: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        if old_version > 0 {
            info!(
                "Migrating from tauri-plugin-sql (version {}) to rusqlite_migration",
                old_version
            );

            // Set user_version to match the old migration state
            conn.pragma_update(None, "user_version", old_version)?;

            // Optionally drop the old migrations table (keeping it doesn't hurt)
            // conn.execute("DROP TABLE IF EXISTS _sqlx_migrations", [])?;

            info!(
                "Migration tracking converted: user_version set to {}",
                old_version
            );
        }

        Ok(())
    }

    // DanyWhere: pub for `history_versions`. Fails at once while History
    // is unavailable, and tries to open it again now and then
    // (`history_open`).
    /// A connection for reading, which refuses to write: whatever writes
    /// takes its turn with [`Self::write`]
    /// (`history_clear::write_turn`).
    pub fn get_connection(&self) -> Result<Connection> {
        self.ensure_available()?;
        self.connect_to_read()
    }

    /// DanyWhere: a connection that writes without a turn, for a test that
    /// sets something up in the database.
    #[cfg(any(test, feature = "test-support"))]
    pub fn connection_for_a_test(&self) -> Result<Connection> {
        self.ensure_available()?;
        self.connect()
    }

    fn connect_to_read(&self) -> Result<Connection> {
        let conn = self.connect()?;
        crate::history_clear::write_turn::only_reads(&conn, true)?;
        Ok(conn)
    }

    /// DanyWhere: a connection for reading what a dictation takes along
    /// from History, whose text waits for the answer: `limit` at most until
    /// what earlier dictations stored is there (the first `jobs` jobs of
    /// `save_queue`; `None`: all handed over so far) and the database can
    /// be read, which a clearing's step may keep from it for seconds. Past
    /// it this or the reading fails, and the text goes without. While
    /// History isn't open nobody tries to open it here.
    pub(crate) fn connection_within(
        &self,
        limit: std::time::Duration,
        jobs: Option<u64>,
    ) -> Result<Connection> {
        let started = std::time::Instant::now();
        if !self.is_available() {
            return Err(anyhow!("History is unavailable"));
        }
        let jobs = jobs.unwrap_or_else(|| self.save_queue.handed_over());
        if !self.save_queue.wait_for(jobs, limit) {
            return Err(anyhow!(
                "an earlier dictation wasn't in History within {limit:?}"
            ));
        }
        let conn = self.connect_to_read()?;
        conn.busy_timeout(limit.saturating_sub(started.elapsed()))?;
        Ok(conn)
    }

    /// DanyWhere: where the player's copies of recordings lie.
    pub(crate) fn playback_dir(&self) -> &Path {
        &self.playback_dir
    }

    /// DanyWhere: a connection to the database, committing as
    /// [`Self::flushes`] says. What is deleted is overwritten, so no
    /// deleted text stays readable in the file (`history_clear`).
    fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.pragma_update(None, "secure_delete", true)?;
        if !self.flushes {
            // Both read the database, unlike what the app's connections set:
            // a test that holds it (`history_clear::held`) gets a connection
            // all the same, which commits as the app's do.
            conn.busy_timeout(std::time::Duration::ZERO)?;
            let set = conn
                .pragma_update(None, "synchronous", "OFF")
                .and_then(|()| {
                    conn.pragma_update_and_check(None, "journal_mode", "MEMORY", |row| {
                        row.get::<_, String>(0)
                    })
                });
            match set {
                Err(e) if e.sqlite_error_code() != Some(rusqlite::ErrorCode::DatabaseBusy) => {
                    return Err(e.into())
                }
                _ => conn.busy_timeout(SQLITE_BUSY_TIMEOUT)?,
            }
        }
        #[cfg(test)]
        let conn = {
            let mut conn = conn;
            if let Some(on_connect) = self.on_connect.get() {
                on_connect(&mut conn);
            }
            conn
        };
        Ok(conn)
    }

    /// DanyWhere: how a connection of this History commits, as SQLite
    /// names it: whether it waits for the disk to flush
    /// (`PRAGMA synchronous`, 0 for never) and where it keeps its rollback
    /// journal (`PRAGMA journal_mode`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn commit_mode(&self) -> Result<(i64, String)> {
        let conn = self.get_connection()?;
        let synchronous = conn.pragma_query_value(None, "synchronous", |row| row.get(0))?;
        let journal = conn.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        Ok((synchronous, journal))
    }

    /// DanyWhere: the columns an entry is read from, and reading one, for
    /// `dictation_context`'s own queries.
    pub fn entry_columns() -> &'static str {
        ENTRY_COLUMNS
    }

    pub fn map_entry_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
        Self::map_history_entry(row)
    }

    fn map_history_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
        // DanyWhere: kept as SQLite's 0 or 1 in a TEXT column.
        fn own_post_process_requested(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<bool>> {
            Ok(row
                .get::<_, Option<String>>("own_post_process_requested")?
                .map(|asked| asked.trim() != "0"))
        }
        let versions = super::history_stack::stack_columns(row)?.versions();
        // DanyWhere: a step names a server where one was set when the entry
        // was made, which is how a failure kept before reads
        // (`dictation_record_history::record_from_row`).
        let server_was_set = versions
            .iter()
            .flat_map(|version| version.steps.iter())
            .any(|step| step.server.is_some());
        let (recording_servers, recording_servers_unreadable) =
            crate::sent_recording_history::servers_from_row(row)?;
        Ok(HistoryEntry {
            text_parts: Vec::new(),
            id: row.get("id")?,
            file_name: row.get("file_name")?,
            timestamp: row.get("timestamp")?,
            saved: row.get("saved")?,
            title: row.get("title")?,
            transcription_text: row.get("transcription_text")?,
            post_processed_text: row.get("post_processed_text")?,
            post_process_prompt: row.get("post_process_prompt")?,
            post_process_requested: row.get("post_process_requested")?,
            own_post_process_requested: own_post_process_requested(row)?,
            source_name: row.get("source_name")?,
            language: row.get("language")?,
            language_source: row
                .get::<_, Option<String>>("language_source")?
                .as_deref()
                .and_then(LanguageSource::parse),
            transcription_model: row.get("transcription_model")?,
            recording_removed: row.get::<_, Option<String>>("recording_removed")?.is_some(),
            recording_not_saved: row
                .get::<_, Option<String>>("recording_removed")?
                .as_deref()
                == Some(RECORDING_NOT_SAVED),
            versions,
            window_context: crate::history_context::window_context_from_row(row)?,
            spoken_instruction: row.get("spoken_instruction")?,
            spoken_instruction_file: row.get("spoken_instruction_file")?,
            selection: crate::selection_history::selection_from_row(row)?,
            dictation: crate::dictation_record_history::record_from_row(row, server_was_set)?,
            recording_servers,
            recording_servers_unreadable,
        })
    }

    pub fn recordings_dir(&self) -> &std::path::Path {
        &self.recordings_dir
    }

    /// DanyWhere: the names of the files in the recordings' folder when the
    /// start opened History; `None` where `history.db` wasn't there before
    /// or wasn't opened as it was; see `recordings_without_entry`.
    pub(crate) fn there_before(&self) -> Option<&HashSet<String>> {
        self.opened.get()?.as_ref()
    }

    /// Save a new history entry to the database.
    /// The recording should already have been written to the recordings directory.
    /// DanyWhere: `post_processed` is what the dictation's own
    /// post-processing came back with, its prompt's name included. For
    /// tests; the dictation flow saves with [`Self::save_new_entry`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn save_entry(
        &self,
        file_name: String,
        transcription_text: String,
        post_process_requested: bool,
        post_processed: Option<danywhere_core::history_versions::PostProcessed>,
        made_with: TranscribedWith,
    ) -> Result<HistoryEntry> {
        self.save_entry_with_instruction(
            file_name,
            transcription_text,
            post_process_requested,
            post_processed,
            made_with,
            None,
        )
    }

    /// DanyWhere: [`Self::save_entry`] for a dictation post-processed with a
    /// spoken `instruction` ([`Self::save_new_entry`]).
    #[cfg(any(test, feature = "test-support"))]
    pub fn save_entry_with_instruction(
        &self,
        file_name: String,
        transcription_text: String,
        post_process_requested: bool,
        post_processed: Option<danywhere_core::history_versions::PostProcessed>,
        made_with: TranscribedWith,
        instruction: Option<SpokenInstruction>,
    ) -> Result<HistoryEntry> {
        self.save_entry_with_record(
            file_name,
            transcription_text,
            post_process_requested,
            post_processed,
            made_with,
            instruction,
            None,
        )
    }

    /// DanyWhere: [`Self::save_entry_with_instruction`] with what the entry
    /// keeps of its dictation's making (`dictation_record`, V6).
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments)]
    pub fn save_entry_with_record(
        &self,
        file_name: String,
        transcription_text: String,
        post_process_requested: bool,
        post_processed: Option<danywhere_core::history_versions::PostProcessed>,
        made_with: TranscribedWith,
        instruction: Option<SpokenInstruction>,
        record: Option<danywhere_core::dictation_record::DictationRecord>,
    ) -> Result<HistoryEntry> {
        let (spoken_instruction, audio) = match instruction {
            Some(instruction) => (Some(instruction.text), instruction.samples),
            None => (None, Vec::new()),
        };
        let entry = danywhere_core::history_entry::of_dictation(
            danywhere_core::history_entry::NewDictation {
                file_name,
                transcription_text,
                post_process_requested,
                post_processed,
                made_with,
                spoken_instruction,
                record,
            },
            Utc::now().timestamp(),
        );
        let saved = self.save_new_entry(NewEntry {
            instruction_audio: &audio,
            ..NewEntry::alone(&entry)
        })?;
        self.apply_limits();
        saved.ok_or_else(|| anyhow!("the entry wasn't to be saved"))
    }

    /// DanyWhere: saves `new`, a finished dictation's entry
    /// (`danywhere_core::history_entry::of_dictation`), and gives it back
    /// with its number: with all History keeps beside it in the same write
    /// ([`Self::insert_new`]), so an app that ends at any moment leaves the
    /// whole entry or none; `None` where it was no longer to be saved
    /// ([`NewEntry::ready`]). The audio of its spoken instruction goes into
    /// a file of its own next to the recording, named after it
    /// ([`spoken_instruction_file_name`]), unless the recording is missing
    /// too. The recording should already be in the recordings directory. The
    /// limits of what History keeps are applied afterwards, by the caller
    /// ([`Self::apply_limits`]).
    pub fn save_new_entry(&self, new: NewEntry<'_>) -> Result<Option<HistoryEntry>> {
        let mut entry = new.entry.clone();
        if !entry.recording_not_saved {
            entry.spoken_instruction_file =
                self.write_spoken_instruction(&entry.file_name, new.instruction_audio);
        }
        let new = NewEntry {
            entry: &entry,
            ..new
        };
        let inserted = self.insert_new(&new);
        match &inserted {
            // DanyWhere: the note kept until now goes (review finding 12,
            // `dictation_flow::in_progress`).
            Ok(Some(entry)) => self.drop_kept(&entry.file_name),
            Ok(None) | Err(_) => {
                if inserted.is_err() {
                    // The next start saves it, from the note beside its
                    // recording.
                    self.keep_unsaved(&new);
                }
                // No entry names it, so nothing would ever delete it.
                if let Some(file) = &entry.spoken_instruction_file {
                    remove_recording_file(&self.recordings_dir, file);
                }
            }
        }
        inserted
    }

    /// DanyWhere: applies the limits of what History keeps after a new
    /// entry; what can't be applied now is applied after the next one, as
    /// for a file's entry (review of 2026-12-05, finding 24).
    pub fn apply_limits(&self) {
        if let Err(e) = self.cleanup_old_entries() {
            warn!("Failed to apply the storage limit: {}", e);
        }
    }

    /// Save the entry for a file whose audio is already at `file_name`.
    /// The storage limit never removes it (only deleting it does); never
    /// post-processed.
    pub fn save_file_entry(&self, file_name: String, source_name: String) -> Result<HistoryEntry> {
        let timestamp = Utc::now().timestamp();
        let entry = self.insert_entry(HistoryEntry {
            text_parts: Vec::new(),
            id: 0,
            file_name,
            timestamp,
            saved: false,
            title: String::new(),
            transcription_text: String::new(),
            post_processed_text: None,
            post_process_prompt: None,
            post_process_requested: false,
            own_post_process_requested: None,
            source_name: Some(source_name),
            language: None,
            language_source: None,
            transcription_model: None,
            recording_removed: false,
            recording_not_saved: false,
            versions: danywhere_core::history_versions::versions_of_new_entry(
                "",
                None,
                Some(timestamp.saturating_mul(1000)),
                None,
            ),
            window_context: Default::default(),
            spoken_instruction: None,
            spoken_instruction_file: None,
            selection: None,
            dictation: None,
            recording_servers: Vec::new(),
            recording_servers_unreadable: false,
        })?;

        // The file counts toward the storage limit, so older dictations may
        // have to make room; the file itself is never removed.
        if let Err(e) = self.cleanup_old_entries() {
            warn!("Failed to apply the storage limit: {}", e);
        }

        Ok(entry)
    }

    /// DanyWhere: writes a spoken instruction's audio next to the recording
    /// `recording` ([`spoken_instruction_file_name`]): aside first, checked
    /// by decoding, then renamed, as a converted recording is. `None` when
    /// there is no audio to keep or it can't be written; the instruction's
    /// text is kept either way.
    fn write_spoken_instruction(&self, recording: &str, samples: &[f32]) -> Option<String> {
        if samples.is_empty() {
            return None;
        }
        let file_name = spoken_instruction_file_name(recording);
        let path = self.recordings_dir.join(&file_name);
        let partial = self.recordings_dir.join(format!("{file_name}.partial"));
        let written = crate::recording::save_recording(&partial, samples).and_then(|()| {
            let decoded = crate::recording::read_opus_samples(&partial)?.len();
            if decoded != samples.len() {
                return Err(anyhow!(
                    "decoded {} samples instead of {}",
                    decoded,
                    samples.len()
                ));
            }
            Ok(fs::rename(&partial, &path)?)
        });
        match written {
            Ok(()) => Some(file_name),
            Err(e) => {
                let _ = fs::remove_file(&partial);
                warn!("Kept the spoken instruction without its audio: {}", e);
                None
            }
        }
    }

    /// Insert `entry`, filling in its id and title, and announce it.
    fn insert_entry(&self, entry: HistoryEntry) -> Result<HistoryEntry> {
        self.insert_new(&NewEntry::alone(&entry))?
            .ok_or_else(|| anyhow!("the entry wasn't to be saved"))
    }

    /// DanyWhere: inserts `new` in one write, filling in its id and title,
    /// and announces it: its row with what it keeps of its dictation, its
    /// window and context, its pieces and that its recording was lost, or
    /// nothing of it. `None`: it was no longer to be saved
    /// ([`NewEntry::ready`]).
    pub(crate) fn insert_new(&self, new: &NewEntry<'_>) -> Result<Option<HistoryEntry>> {
        let mut entry = new.entry.clone();
        entry.title = self.format_timestamp_title(entry.timestamp);

        let inserted = self.write(|conn| {
            crate::history_stack::in_write(conn, |conn| {
                if !(new.ready)(&mut entry) {
                    return Ok(false);
                }
                entry.id = Self::insert_with_conn(conn, &entry)?;
                store_what_belongs(conn, &entry, new)?;
                Ok(true)
            })
        })?;
        if !inserted {
            return Ok(None);
        }

        debug!("Saved history entry with id {}", entry.id);

        // Emit typed event for real-time frontend updates
        self.announce(HistoryChange::Added {
            entry: Box::new(entry.clone()),
        });
        if entry.recording_not_saved {
            // What of its files is there.
            if let Err(e) = self.recording_not_saved(entry.id) {
                warn!("Failed to delete the recording that wasn't saved: {e}");
            }
        }

        Ok(Some(entry))
    }

    /// Insert the row of `entry` (its id aside) and return its id.
    pub fn insert_with_conn(conn: &Connection, entry: &HistoryEntry) -> Result<i64> {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested,
                source_name,
                language,
                language_source,
                transcription_model,
                versions,
                spoken_instruction,
                spoken_instruction_file
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                &entry.file_name,
                entry.timestamp,
                entry.saved,
                &entry.title,
                &entry.transcription_text,
                &entry.post_processed_text,
                &entry.post_process_prompt,
                entry.post_process_requested,
                &entry.source_name,
                &entry.language,
                entry.language_source.map(LanguageSource::as_str),
                &entry.transcription_model,
                // DanyWhere: only what the other columns don't hold.
                danywhere_core::history_versions::column_of_new_entry(entry)?,
                &entry.spoken_instruction,
                &entry.spoken_instruction_file,
            ],
        )?;
        let id = conn.last_insert_rowid();
        // DanyWhere: what it keeps of its dictation, in the same write as
        // far as the frontend can tell (`dictation_record_history`).
        if let Some(record) = &entry.dictation {
            crate::dictation_record_history::record_entry_made(conn, id, record)?;
        }
        Ok(id)
    }

    /// Update an existing history entry with new transcription results (used
    /// by retry). `post_process_requested` is whether the entry counts as
    /// post-processed from now on, so the next retry post-processes too.
    pub fn update_transcription(
        &self,
        id: i64,
        transcription_text: String,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
    ) -> Result<HistoryEntry> {
        let entry = self.write(|conn| {
            Self::update_transcription_with_conn(
                conn,
                id,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                made_with,
                post_process_requested,
            )
        })?;
        debug!("Updated transcription for history entry {}", id);
        self.emit_entry(&entry);
        Ok(entry)
    }

    pub fn update_transcription_with_conn(
        conn: &Connection,
        id: i64,
        transcription_text: String,
        post_processed_text: Option<String>,
        post_process_prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
    ) -> Result<HistoryEntry> {
        let (language, language_source) = split_language(made_with.language);
        // DanyWhere: where the dictation's own request went, which the stack
        // started anew keeps without its texts (`history_versions::replaced`).
        let before = Self::entry_with_conn(conn, id).ok();
        let kept = before.as_ref().and_then(|before| {
            danywhere_core::history_versions::replaced::of_the_stack(&before.versions)
        });
        // DanyWhere: the servers the stack before says got the recording,
        // and the one that got it now, stay said once the stack starts anew
        // (`sent_recording_history`).
        if let Some(before) = &before {
            crate::sent_recording_history::keep_servers(
                conn,
                id,
                danywhere_core::sent_recording::servers_of(&before.versions)
                    .into_iter()
                    .chain(danywhere_core::sent_recording::server_of(
                        made_with.server.as_ref(),
                        Some(Utc::now().timestamp_millis()),
                    )),
            )?;
        }
        // DanyWhere: a new transcription replaces the user's corrections of the
        // old one and of its post-processing, and every version made of it;
        // the versions are derived anew (`history_versions`). The entry keeps
        // whether the dictation itself asked for post-processing, as
        // `history_stack::store_stack` does (`own_post_process_requested`).
        let updated = conn.execute(
            "UPDATE transcription_history
             SET transcription_text = ?1,
                 post_processed_text = ?2,
                 post_process_prompt = ?3,
                 language = ?4,
                 language_source = ?5,
                 own_post_process_requested =
                     COALESCE(own_post_process_requested, post_process_requested),
                 post_process_requested = ?6,
                 transcription_model = ?7,
                 transcription_correction = NULL,
                 post_processed_correction = NULL,
                 post_processed_from_correction = NULL,
                 versions = NULL
             WHERE id = ?8",
            params![
                transcription_text,
                post_processed_text,
                post_process_prompt,
                language,
                language_source.map(LanguageSource::as_str),
                post_process_requested,
                made_with.model,
                id
            ],
        )?;

        if updated == 0 {
            return Err(entry_gone(id));
        }
        // DanyWhere: with a text, why it had none is over.
        if !transcription_text.trim().is_empty() {
            crate::dictation_record_history::forget_why_without_text(conn, id)?;
        }
        let mut entry = Self::entry_with_conn(conn, id)?;
        // DanyWhere: what a DanyWhere server had to do with the new
        // transcription. The columns the stack is derived from don't hold
        // it, so the stack is stored with it (`history_versions`).
        if made_with.server.is_some() || kept.is_some() {
            danywhere_core::history_versions::note_the_server(
                &mut entry.versions,
                made_with.server.as_ref(),
            );
            if let Some(kept) = kept {
                danywhere_core::history_versions::replaced::keep_in(&mut entry.versions, kept);
            }
            conn.execute(
                "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
                params![
                    danywhere_core::history_versions::stored_json(&entry.versions)?,
                    id
                ],
            )?;
        }
        Ok(entry)
    }

    // DanyWhere: pub for `history_versions`. Fails with [`entry_gone`]'s
    // sentence where it isn't there.
    pub fn entry_with_conn(conn: &Connection, id: i64) -> Result<HistoryEntry> {
        Self::entry_if_there(conn, id)?.ok_or_else(|| entry_gone(id))
    }

    /// DanyWhere: entry `id`, `None` where History has none.
    pub(crate) fn entry_if_there(
        conn: &Connection,
        id: i64,
    ) -> rusqlite::Result<Option<HistoryEntry>> {
        Self::entry_in(conn, "transcription_history", id)
    }

    /// DanyWhere: entry `id` as `table` holds it (`history_clear::table_of`).
    pub(crate) fn entry_in(
        conn: &Connection,
        table: &str,
        id: i64,
    ) -> rusqlite::Result<Option<HistoryEntry>> {
        conn.query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM {table} WHERE id = ?1"),
            params![id],
            Self::map_history_entry,
        )
        .optional()
    }

    /// Tell the frontend that `entry` changed.
    // DanyWhere: pub for `history_versions`.
    pub fn emit_entry(&self, entry: &HistoryEntry) {
        self.announce(HistoryChange::Updated {
            entry: Box::new(entry.clone()),
        });
    }

    /// Hand `change` to the frontend (the app's sink, or a test's); an
    /// entry it carries with the parts of its text, as a page shows them
    /// (`text_piece_history::show_text_parts`).
    pub(crate) fn announce(&self, mut change: HistoryChange) {
        if let HistoryChange::Added { entry } | HistoryChange::Updated { entry } = &mut change {
            match self.get_connection() {
                Ok(conn) => crate::text_piece_history::show_text_parts(
                    &conn,
                    std::slice::from_mut(entry.as_mut()),
                ),
                Err(e) => warn!(
                    "Can't read the text parts of history entry {}: {e}",
                    entry.id
                ),
            }
        }
        self.tell(change);
    }

    /// DanyWhere: [`Self::announce`] for a change whose entry has the parts
    /// of its text already; asks nothing of the database.
    pub(crate) fn tell(&self, change: HistoryChange) {
        self.events.send(CoreEvent::History(change));
    }

    /// Keep the entries within the limit by age, which is independent of the
    /// other one (`history_clear::apply_age_limit`), and the recordings within
    /// the storage limit (`recordings_limit`).
    pub fn cleanup_old_entries(&self) -> Result<()> {
        if let Err(e) = self.apply_age_limit() {
            warn!("History's limit by age couldn't be applied now: {e}");
        }
        self.apply_storage_limit()
    }

    /// DanyWhere: the recording of entry `id` couldn't be saved and checked
    /// (`dictation_flow`; review of 2026-12-05, finding 24): the entry stays
    /// without one, marked [`RECORDING_NOT_SAVED`], and whatever of the file
    /// is there is deleted.
    pub fn recording_not_saved(&self, id: i64) -> Result<()> {
        let mut conn = self.get_connection()?;
        self.write_on(&mut conn, |conn| {
            let now = Utc::now().timestamp();
            // As the storage limit removes one, the spoken instruction's
            // audio with it; marked removed also where the file can't be
            // deleted.
            Self::remove_recordings_with_conn(conn, &self.recordings_dir, &[id], now)?;
            conn.execute(
                "UPDATE transcription_history SET recording_removed = ?1 WHERE id = ?2",
                params![RECORDING_NOT_SAVED, id],
            )?;
            Ok(())
        })?;
        self.emit_updated(&conn, id);
        Ok(())
    }

    /// What the recordings take now.
    pub fn storage_usage(&self) -> Result<RecordingStorageUsage> {
        let conn = self.get_connection()?;
        Ok(storage_usage(&Self::stored_recordings_with_conn(
            &conn,
            &self.recordings_dir,
        )?))
    }

    /// Convert the WAV recordings from before Opus, then apply the storage
    /// limit to what they take now. Runs once per start, in the background;
    /// the storage limit waits for its end, however it ends.
    pub fn convert_wav_recordings(&self) -> Result<()> {
        let converted = self.convert_every_wav_recording();
        self.conversion_waits.store(false, Ordering::Release);
        converted?;
        self.cleanup_old_entries()
    }

    fn convert_every_wav_recording(&self) -> Result<()> {
        let conn = self.get_connection()?;
        // DanyWhere: only the entry's change takes its turn, not the
        // decoding before it, which may take long.
        let converted =
            Self::convert_wav_recordings_with(&conn, &self.recordings_dir, |id, wav, opus| {
                self.write(|conn| Self::point_at_converted(conn, id, wav, opus))
            })?;
        if !converted.is_empty() {
            info!("Converted {} WAV recording(s) to Opus", converted.len());
        }
        for id in converted {
            self.emit_updated(&conn, id);
        }
        Ok(())
    }

    /// A WAV of the recording `file_name` for the history player.
    pub fn playback_wav_path(&self, file_name: &str) -> Result<PathBuf> {
        crate::recording::write_playback_wav(
            &self.get_audio_file_path(file_name),
            &self.playback_dir,
        )
    }

    /// Tell the frontend that entry `id` changed.
    pub(crate) fn emit_updated(&self, conn: &Connection, id: i64) {
        let entry = conn.query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM transcription_history WHERE id = ?1"),
            params![id],
            Self::map_history_entry,
        );
        match entry {
            Ok(entry) => self.announce(HistoryChange::Updated {
                entry: Box::new(entry),
            }),
            Err(e) => warn!("Failed to read history entry {} after a change: {}", id, e),
        }
    }

    pub async fn get_history_entries(
        &self,
        cursor: Option<i64>,
        limit: Option<usize>,
    ) -> Result<PaginatedHistory> {
        let conn = self.get_connection()?;
        let limit = limit.map(|l| l.min(100));

        let mut entries: Vec<HistoryEntry> = match (cursor, limit) {
            (Some(cursor_id), Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     WHERE id < ?1
                     ORDER BY id DESC
                     LIMIT ?2"
                ))?;
                let result = stmt
                    .query_map(params![cursor_id, fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (None, Some(lim)) => {
                let fetch_count = (lim + 1) as i64;
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     ORDER BY id DESC
                     LIMIT ?1"
                ))?;
                let result = stmt
                    .query_map(params![fetch_count], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
            (_, None) => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {ENTRY_COLUMNS}
                     FROM transcription_history
                     ORDER BY id DESC"
                ))?;
                let result = stmt
                    .query_map([], Self::map_history_entry)?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                result
            }
        };

        let has_more = limit.is_some_and(|lim| entries.len() > lim);
        if has_more {
            entries.pop();
        }

        // DanyWhere: each with the parts of its text, where it had text
        // pieces.
        crate::text_piece_history::show_text_parts(&conn, &mut entries);
        Ok(PaginatedHistory { entries, has_more })
    }

    #[cfg(test)]
    fn get_latest_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             ORDER BY timestamp DESC
             LIMIT 1"
        ))?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    /// Get the latest dictation with non-empty transcription text. Files are
    /// left out: a long file's transcript is never the "last transcript".
    pub fn get_latest_completed_entry(&self) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        Self::get_latest_completed_entry_with_conn(&conn)
    }

    fn get_latest_completed_entry_with_conn(conn: &Connection) -> Result<Option<HistoryEntry>> {
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             WHERE transcription_text != '' AND source_name IS NULL
             ORDER BY timestamp DESC
             LIMIT 1"
        ))?;

        let entry = stmt.query_row([], Self::map_history_entry).optional()?;
        Ok(entry)
    }

    /// DanyWhere: the newest `limit` dictations, the newest first, whatever
    /// their text; files left out. "Paste Last Transcript" looks among them
    /// for the newest whose text, with its text pieces, isn't empty
    /// (`latest_dictation`).
    pub fn latest_dictations(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let conn = self.get_connection()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             WHERE source_name IS NULL
             ORDER BY timestamp DESC, id DESC
             LIMIT ?1"
        ))?;
        let entries = stmt
            .query_map(
                [i64::try_from(limit).unwrap_or(i64::MAX)],
                Self::map_history_entry,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entries)
    }

    pub async fn toggle_saved_status(&self, id: i64) -> Result<()> {
        let new_saved = self.write(|conn| {
            // Get current saved status
            let current_saved: Option<bool> = conn
                .query_row(
                    "SELECT saved FROM transcription_history WHERE id = ?1",
                    params![id],
                    |row| row.get("saved"),
                )
                .optional()?;

            let new_saved = !current_saved.ok_or_else(|| entry_gone(id))?;

            conn.execute(
                "UPDATE transcription_history SET saved = ?1 WHERE id = ?2",
                params![new_saved, id],
            )?;
            Ok(new_saved)
        })?;

        debug!("Toggled saved status for entry {}: {}", id, new_saved);

        // Emit history updated event
        self.announce(HistoryChange::Toggled {
            id,
            saved: new_saved,
        });

        Ok(())
    }

    pub fn get_audio_file_path(&self, file_name: &str) -> PathBuf {
        self.recordings_dir.join(file_name)
    }

    pub async fn get_entry_by_id(&self, id: i64) -> Result<Option<HistoryEntry>> {
        let conn = self.get_connection()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS}
             FROM transcription_history
             WHERE id = ?1"
        ))?;

        let mut entry = stmt.query_row([id], Self::map_history_entry).optional()?;
        // DanyWhere: with the parts of its text, where it had text pieces.
        if let Some(entry) = entry.as_mut() {
            crate::text_piece_history::show_text_parts(&conn, std::slice::from_mut(entry));
        }

        Ok(entry)
    }

    /// DanyWhere: deletes entry `id` for good, as a clearing of it alone
    /// that is finished at once (`history_clear`), without the time for
    /// "Undo" the app gives it (`Clearings::delete_entry`): its row, pieces,
    /// recording, instruction's audio, note and player's copies, and its
    /// text from the requests newer entries kept; nothing of it stays
    /// readable in the file. A file that can't be deleted now keeps it
    /// hidden until the next start finishes it.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn delete_entry(&self, id: i64) -> Result<()> {
        let request = danywhere_core::history_clear::ClearRequest {
            scope: danywhere_core::history_clear::ClearScope::Entries { ids: vec![id] },
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        };
        if let Some(batch) = self.hide_for_clearing(&request)? {
            self.finish_clearing(batch.batch)?;
        }
        debug!("Deleted history entry with id: {}", id);
        Ok(())
    }

    /// Every entry whose recording is still there, with its size. A missing
    /// file counts as nothing. DanyWhere: the audio of its spoken
    /// instruction counts with it.
    pub(crate) fn stored_recordings_with_conn(
        conn: &Connection,
        recordings_dir: &Path,
    ) -> Result<Vec<StoredRecording>> {
        Self::recordings_in(
            conn,
            recordings_dir,
            "SELECT id, file_name, saved, source_name, timestamp, spoken_instruction_file
             FROM transcription_history
             WHERE recording_removed IS NULL",
        )
    }

    /// The recordings `select` names whose file is there, with their sizes.
    pub(crate) fn recordings_in(
        conn: &Connection,
        recordings_dir: &Path,
        select: &str,
    ) -> Result<Vec<StoredRecording>> {
        let mut stmt = conn.prepare(select)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>("id")?,
                    row.get::<_, String>("file_name")?,
                    row.get::<_, bool>("saved")?,
                    row.get::<_, Option<String>>("source_name")?,
                    row.get::<_, i64>("timestamp")?,
                    row.get::<_, Option<String>>("spoken_instruction_file")?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let size = |file_name: &str| {
            fs::metadata(recordings_dir.join(file_name))
                .ok()
                .filter(|metadata| metadata.is_file())
                .map(|metadata| metadata.len())
        };
        Ok(rows
            .into_iter()
            .filter_map(
                |(id, file_name, saved, source_name, timestamp, instruction)| {
                    let bytes = size(&file_name)?;
                    let instruction_bytes = instruction.as_deref().and_then(size).unwrap_or(0);
                    Some(StoredRecording {
                        id,
                        bytes: bytes + instruction_bytes,
                        saved,
                        is_file: source_name.is_some(),
                        timestamp,
                    })
                },
            )
            .collect())
    }

    /// Delete the recordings of `ids` and mark them removed at `now`; the
    /// entries and their transcripts stay. A recording that can't be deleted
    /// stays marked as present. DanyWhere: the audio of a spoken instruction
    /// goes with its recording; the instruction's text stays.
    pub(crate) fn remove_recordings_with_conn(
        conn: &Connection,
        recordings_dir: &Path,
        ids: &[i64],
        now: i64,
    ) -> Result<()> {
        for id in ids {
            let files: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT file_name, spoken_instruction_file FROM transcription_history WHERE id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((file_name, instruction)) = files else {
                continue;
            };
            let path = recordings_dir.join(&file_name);
            if path.exists() {
                if let Err(e) = fs::remove_file(&path) {
                    error!("Failed to delete recording {}: {}", file_name, e);
                    continue;
                }
            }
            if let Some(instruction) = instruction {
                if remove_recording_file(recordings_dir, &instruction) {
                    conn.execute(
                        "UPDATE transcription_history SET spoken_instruction_file = NULL WHERE id = ?1",
                        params![id],
                    )?;
                }
            }
            conn.execute(
                "UPDATE transcription_history SET recording_removed = ?1 WHERE id = ?2",
                params![now.to_string(), id],
            )?;
            debug!("Removed recording {} of entry {}", file_name, id);
        }
        Ok(())
    }

    /// Convert every WAV recording to Opus: written aside, checked by
    /// decoding, renamed, the entry pointed at it, and only then the WAV
    /// deleted. A recording that fails stays a WAV. Returns the converted
    /// entries. DanyWhere: `point_at` points an entry (its id) from its WAV
    /// at the converted file ([`Self::point_at_converted`]); whether it did.
    fn convert_wav_recordings_with(
        conn: &Connection,
        recordings_dir: &Path,
        point_at: impl Fn(i64, &str, &str) -> Result<bool>,
    ) -> Result<Vec<i64>> {
        let mut stmt = conn.prepare(
            "SELECT id, file_name FROM transcription_history WHERE recording_removed IS NULL",
        )?;
        let wavs = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>("id")?, row.get::<_, String>("file_name")?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|(_, file_name)| {
                Path::new(file_name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                    && recordings_dir.join(file_name).is_file()
            });

        let mut converted = Vec::new();
        for (id, file_name) in wavs {
            let point_at = |opus: &str| point_at(id, &file_name, opus);
            match Self::convert_wav_recording(recordings_dir, &file_name, point_at) {
                Ok(true) => converted.push(id),
                Ok(false) => {}
                Err(e) => warn!("Kept {} as WAV: {}", file_name, e),
            }
        }
        Ok(converted)
    }

    /// Points entry `id` from its recording `wav` at `opus`; `false` when it
    /// or its recording went away meanwhile: `opus` would stay on disk, named
    /// by an entry whose recording counts as removed.
    fn point_at_converted(conn: &Connection, id: i64, wav: &str, opus: &str) -> Result<bool> {
        let updated = conn.execute(
            "UPDATE transcription_history SET file_name = ?1
             WHERE id = ?2 AND file_name = ?3 AND recording_removed IS NULL",
            params![opus, id, wav],
        )?;
        Ok(updated > 0)
    }

    /// Convert one WAV recording; `false` when its entry went away meanwhile.
    fn convert_wav_recording(
        recordings_dir: &Path,
        file_name: &str,
        point_at: impl FnOnce(&str) -> Result<bool>,
    ) -> Result<bool> {
        let wav = recordings_dir.join(file_name);
        let stem = Path::new(file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| anyhow!("no file name"))?;
        let opus_name = crate::recording::recording_file_name(stem);
        let opus = recordings_dir.join(&opus_name);
        if opus.exists() {
            return Err(anyhow!("{} already exists", opus_name));
        }

        let samples = crate::recording::read_wav_samples(&wav)?;
        let partial = recordings_dir.join(format!("{opus_name}.partial"));
        let written = crate::recording::save_recording(&partial, &samples).and_then(|()| {
            let decoded = crate::recording::read_opus_samples(&partial)?.len();
            if decoded != samples.len() {
                return Err(anyhow!(
                    "decoded {} samples instead of {}",
                    decoded,
                    samples.len()
                ));
            }
            Ok(fs::rename(&partial, &opus)?)
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&partial);
            return Err(e);
        }

        let pointed = point_at(&opus_name);
        if !matches!(pointed, Ok(true)) {
            // DanyWhere: after an error too, or no later start could
            // convert it: its name would be taken.
            let _ = fs::remove_file(&opus);
            return pointed;
        }
        if let Err(e) = fs::remove_file(&wav) {
            warn!("Converted {} but couldn't delete the WAV: {}", file_name, e);
        }
        Ok(true)
    }

    /// The samples of `entry`'s recording, in either format.
    pub fn recording_samples_in(entry: &HistoryEntry, recordings_dir: &Path) -> Result<Vec<f32>> {
        if entry.recording_removed {
            return Err(anyhow!(
                "The recording was removed to stay within the storage limit"
            ));
        }
        crate::recording::read_recording_samples(recordings_dir.join(&entry.file_name))
    }

    fn format_timestamp_title(&self, timestamp: i64) -> String {
        if let Some(utc_datetime) = DateTime::from_timestamp(timestamp, 0) {
            // Convert UTC to local timezone
            let local_datetime = utc_datetime.with_timezone(&Local);
            local_datetime.format("%B %e, %Y - %l:%M%p").to_string()
        } else {
            format!("Recording {}", timestamp)
        }
    }
}

#[cfg(test)]
mod tests;
