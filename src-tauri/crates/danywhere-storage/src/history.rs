use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, Utc};
use log::{debug, error, info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use rusqlite_migration::{MigrationDefinitionError, Migrations, M};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use danywhere_core::app_paths::AppPaths;
use danywhere_core::events::{CoreEvent, EventSink, HistoryChange};
use danywhere_core::history_entry::{HistoryEntry, SpokenInstruction, TranscribedWith};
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
];

/// Every column a [`HistoryEntry`] is read from.
const ENTRY_COLUMNS: &str = "id, file_name, timestamp, saved, title, transcription_text, \
    post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
    language_source, recording_removed, transcription_correction, post_processed_correction, \
    post_processed_from_correction, window_app_id, window_app_name, window_title, \
    context_entry_ids, sent_as_context, word_replacements, versions, transcription_model, \
    spoken_instruction, spoken_instruction_file, selected_text, selected_text_sent, \
    dictation_profile, dictation_end, post_process_failure, delivered, context_outcome, \
    failed_requests";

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
    storage_limit: StorageLimit,
    recordings_dir: PathBuf,
    /// Decoded WAV copies of Opus recordings for the player.
    playback_dir: PathBuf,
    db_path: PathBuf,
    /// DanyWhere: whether the database is open for use, and trying again
    /// while it isn't (`history_open`).
    pub(crate) availability: crate::history_open::Availability,
    /// DanyWhere: whether `history.db` was there before the start opened
    /// it as it was, so its entries name the recordings in
    /// `recordings_dir`, and when that was (Unix seconds): recordings saved
    /// since belong to dictations of this start (`recordings_without_entry`).
    /// Set once by [`Self::open`] or [`Self::open_or_recover`]; never by a
    /// later try after History was unavailable or its file was set aside.
    pub(crate) opened: std::sync::OnceLock<(bool, i64)>,
}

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
        Ok(Self::open_or_recover(
            &app_data_dir,
            events,
            Arc::new(move || danywhere_core::settings::load(&*settings).recording_storage_limit),
            notices,
            Local::now().naive_local(),
        ))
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
        }
    }

    /// DanyWhere: notes once that the start opened History, and whether
    /// `history.db` `existed` before (see [`Self::opened`]).
    pub(crate) fn mark_opened(&self, existed: bool) {
        let _ = self.opened.set((existed, Utc::now().timestamp()));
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

    /// DanyWhere: the database's file.
    pub(crate) fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn init_database(&self) -> Result<()> {
        info!("Initializing database at {:?}", self.db_path);

        let mut conn = Connection::open(&self.db_path)?;
        // DanyWhere: how long to wait for another program's lock.
        conn.busy_timeout(self.availability.busy_timeout())?;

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

        // Not a migration: a higher user_version makes released builds refuse
        // the database, while an extra nullable column is invisible to them.
        for column in ADDED_COLUMNS {
            if !Self::has_column(conn, column)? {
                conn.execute(
                    &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
                    [],
                )?;
                info!("Added the {column} column to transcription history");
            }
        }
        // DanyWhere: the collected context's pieces, in tables of their own
        // beside the entries (`context_piece_history`).
        crate::context_piece_history::create_schema(conn)?;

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
    pub fn get_connection(&self) -> Result<Connection> {
        self.ensure_available()?;
        Ok(Connection::open(&self.db_path)?)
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
        Ok(HistoryEntry {
            id: row.get("id")?,
            file_name: row.get("file_name")?,
            timestamp: row.get("timestamp")?,
            saved: row.get("saved")?,
            title: row.get("title")?,
            transcription_text: row.get("transcription_text")?,
            post_processed_text: row.get("post_processed_text")?,
            post_process_prompt: row.get("post_process_prompt")?,
            post_process_requested: row.get("post_process_requested")?,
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
            versions: super::history_stack::stack_columns(row)?.versions(),
            window_context: crate::history_context::window_context_from_row(row)?,
            spoken_instruction: row.get("spoken_instruction")?,
            spoken_instruction_file: row.get("spoken_instruction_file")?,
            selection: crate::selection_history::selection_from_row(row)?,
            dictation: crate::dictation_record_history::record_from_row(row)?,
        })
    }

    pub fn recordings_dir(&self) -> &std::path::Path {
        &self.recordings_dir
    }

    /// DanyWhere: whether `history.db` was there before it was opened, and
    /// when it was opened (Unix seconds); see `recordings_without_entry`.
    pub(crate) fn opened(&self) -> (bool, i64) {
        self.opened.get().copied().unwrap_or((false, 0))
    }

    /// Save a new history entry to the database.
    /// The recording should already have been written to the recordings directory.
    /// DanyWhere: `post_processed` is what the dictation's own
    /// post-processing came back with, its prompt's name included. The
    /// dictation flow saves with [`Self::save_entry_with_instruction`];
    /// tests save without one.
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
    /// spoken `instruction` (strand Z's dictation flow): its text goes into
    /// the entry, its audio into a file of its own next to the recording,
    /// named after it ([`spoken_instruction_file_name`]).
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
    /// keeps of its dictation's making (`dictation_record`, V6): its
    /// profile, its end and why its post-processing failed, in the same
    /// write, so the entry the frontend is told about has them.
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
        let (spoken_instruction, spoken_instruction_file) = match instruction {
            Some(instruction) => (
                Some(instruction.text.trim().to_string()),
                self.write_spoken_instruction(&file_name, &instruction.samples),
            ),
            None => (None, None),
        };
        let (language, language_source) = split_language(made_with.language);
        let timestamp = Utc::now().timestamp();
        let (post_processed_text, post_process_prompt, prompt_name, details) = match post_processed
        {
            Some(processed) => (
                Some(processed.text),
                processed.prompt,
                processed.prompt_name,
                processed.details,
            ),
            None => (None, None, None, Default::default()),
        };
        // DanyWhere: as reading it back gives it (`history_versions`), with
        // the prompt's name on its ✨ step.
        let mut versions = danywhere_core::history_versions::versions_of_new_entry(
            &transcription_text,
            post_processed_text.as_deref(),
            Some(timestamp.saturating_mul(1000)),
            made_with.model.as_deref(),
        );
        danywhere_core::history_versions::name_the_prompt(&mut versions, prompt_name.as_deref());
        // DanyWhere: what a DanyWhere server had to do with the
        // transcription, where one was set.
        danywhere_core::history_versions::note_the_server(&mut versions, made_with.server.as_ref());
        // DanyWhere: and what else made it (user, 2026-11-29).
        danywhere_core::history_versions::describe_ai_steps(&mut versions, &details);
        // DanyWhere: its ✨ step ran with the instruction; one heard as
        // nothing went to no model.
        if spoken_instruction
            .as_deref()
            .is_some_and(|text| !text.is_empty())
        {
            danywhere_core::history_versions::mark_spoken_instruction(&mut versions);
        }
        let inserted = self.insert_entry(HistoryEntry {
            id: 0,
            file_name,
            timestamp,
            saved: false,
            title: String::new(),
            transcription_text,
            post_processed_text,
            post_process_prompt,
            post_process_requested,
            source_name: None,
            language,
            language_source,
            transcription_model: made_with.model,
            recording_removed: false,
            recording_not_saved: false,
            versions,
            window_context: Default::default(),
            spoken_instruction,
            spoken_instruction_file: spoken_instruction_file.clone(),
            selection: None,
            dictation: record.filter(|record| !record.is_empty()),
        });
        let entry = match inserted {
            Ok(entry) => entry,
            Err(e) => {
                // No entry names it, so nothing would ever delete it.
                if let Some(file) = &spoken_instruction_file {
                    remove_recording_file(&self.recordings_dir, file);
                }
                return Err(e);
            }
        };
        // DanyWhere: the note kept until now goes (review finding 12,
        // `dictation_flow::in_progress`).
        self.drop_kept(&entry.file_name);

        // DanyWhere: the entry is saved; a storage limit that can't be
        // applied now is applied with the next one, as for a file's entry
        // (review of 2026-12-05, finding 24).
        if let Err(e) = self.cleanup_old_entries() {
            warn!("Failed to apply the storage limit: {}", e);
        }

        Ok(entry)
    }

    /// Save the entry for a file whose audio is already at `file_name`.
    /// The storage limit never removes it (only deleting it does); never
    /// post-processed.
    pub fn save_file_entry(&self, file_name: String, source_name: String) -> Result<HistoryEntry> {
        let timestamp = Utc::now().timestamp();
        let entry = self.insert_entry(HistoryEntry {
            id: 0,
            file_name,
            timestamp,
            saved: false,
            title: String::new(),
            transcription_text: String::new(),
            post_processed_text: None,
            post_process_prompt: None,
            post_process_requested: false,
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
    pub(crate) fn insert_entry(&self, mut entry: HistoryEntry) -> Result<HistoryEntry> {
        entry.title = self.format_timestamp_title(entry.timestamp);

        let conn = self.get_connection()?;
        entry.id = Self::insert_with_conn(&conn, &entry)?;

        debug!("Saved history entry with id {}", entry.id);

        // Emit typed event for real-time frontend updates
        self.announce(HistoryChange::Added {
            entry: Box::new(entry.clone()),
        });

        Ok(entry)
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
        let conn = self.get_connection()?;
        let entry = Self::update_transcription_with_conn(
            &conn,
            id,
            transcription_text,
            post_processed_text,
            post_process_prompt,
            made_with,
            post_process_requested,
        )?;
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
        // DanyWhere: a new transcription replaces the user's corrections of the
        // old one and of its post-processing, and every version made of it;
        // the versions are derived anew (`history_versions`).
        let updated = conn.execute(
            "UPDATE transcription_history
             SET transcription_text = ?1,
                 post_processed_text = ?2,
                 post_process_prompt = ?3,
                 language = ?4,
                 language_source = ?5,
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
            return Err(anyhow!("History entry {} not found", id));
        }
        let mut entry = Self::entry_with_conn(conn, id)?;
        // DanyWhere: what a DanyWhere server had to do with the new
        // transcription. The columns the stack is derived from don't hold
        // it, so the stack is stored with it (`history_versions`).
        if made_with.server.is_some() {
            danywhere_core::history_versions::note_the_server(
                &mut entry.versions,
                made_with.server.as_ref(),
            );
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

    // DanyWhere: pub for `history_versions`.
    pub fn entry_with_conn(conn: &Connection, id: i64) -> Result<HistoryEntry> {
        Ok(conn.query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM transcription_history WHERE id = ?1"),
            params![id],
            Self::map_history_entry,
        )?)
    }

    /// Tell the frontend that `entry` changed.
    // DanyWhere: pub for `history_versions`.
    pub fn emit_entry(&self, entry: &HistoryEntry) {
        self.announce(HistoryChange::Updated {
            entry: Box::new(entry.clone()),
        });
    }

    /// Hand `change` to the frontend (the app's sink, or a test's).
    fn announce(&self, change: HistoryChange) {
        self.events.send(CoreEvent::History(change));
    }

    /// Keep the recordings within the storage limit: the oldest that are
    /// neither starred nor transcribed files go first. Their entries and
    /// transcripts stay; the entries say the recording was removed.
    pub fn cleanup_old_entries(&self) -> Result<()> {
        let limit = (self.storage_limit)().bytes();
        let conn = self.get_connection()?;
        let recordings = Self::stored_recordings_with_conn(&conn, &self.recordings_dir)?;
        let remove = recordings_to_remove(&recordings, limit);
        if remove.is_empty() {
            return Ok(());
        }

        Self::remove_recordings_with_conn(
            &conn,
            &self.recordings_dir,
            &remove,
            Utc::now().timestamp(),
        )?;
        info!(
            "Removed {} recording(s) to stay within the storage limit",
            remove.len()
        );
        for id in remove {
            self.emit_updated(&conn, id);
        }
        Ok(())
    }

    /// DanyWhere: the recording of entry `id` couldn't be saved and checked
    /// (`dictation_flow`; review of 2026-12-05, finding 24): the entry stays
    /// without one, marked [`RECORDING_NOT_SAVED`], and whatever of the file
    /// is there is deleted.
    pub fn recording_not_saved(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;
        let now = Utc::now().timestamp();
        // As the storage limit removes one, the spoken instruction's audio
        // with it; marked removed also where the file can't be deleted.
        Self::remove_recordings_with_conn(&conn, &self.recordings_dir, &[id], now)?;
        conn.execute(
            "UPDATE transcription_history SET recording_removed = ?1 WHERE id = ?2",
            params![RECORDING_NOT_SAVED, id],
        )?;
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
    /// limit to what they take now. Runs once per start, in the background.
    pub fn convert_wav_recordings(&self) -> Result<()> {
        let conn = self.get_connection()?;
        let converted = Self::convert_wav_recordings_with_conn(&conn, &self.recordings_dir)?;
        if !converted.is_empty() {
            info!("Converted {} WAV recording(s) to Opus", converted.len());
        }
        for id in converted {
            self.emit_updated(&conn, id);
        }
        self.cleanup_old_entries()
    }

    /// A WAV of the recording `file_name` for the history player.
    pub fn playback_wav_path(&self, file_name: &str) -> Result<PathBuf> {
        crate::recording::write_playback_wav(
            &self.get_audio_file_path(file_name),
            &self.playback_dir,
        )
    }

    /// Tell the frontend that entry `id` changed.
    fn emit_updated(&self, conn: &Connection, id: i64) {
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

    pub async fn toggle_saved_status(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;

        // Get current saved status
        let current_saved: bool = conn.query_row(
            "SELECT saved FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get("saved"),
        )?;

        let new_saved = !current_saved;

        conn.execute(
            "UPDATE transcription_history SET saved = ?1 WHERE id = ?2",
            params![new_saved, id],
        )?;

        debug!("Toggled saved status for entry {}: {}", id, new_saved);

        // Emit history updated event
        self.announce(HistoryChange::Toggled { id });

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

        let entry = stmt.query_row([id], Self::map_history_entry).optional()?;

        Ok(entry)
    }

    pub async fn delete_entry(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;

        // Get the entry to find the file name
        if let Some(entry) = self.get_entry_by_id(id).await? {
            // Delete the audio file first
            let file_path = self.get_audio_file_path(&entry.file_name);
            if file_path.exists() {
                if let Err(e) = fs::remove_file(&file_path) {
                    error!("Failed to delete audio file {}: {}", entry.file_name, e);
                    // Continue with database deletion even if file deletion fails
                }
            }
            // DanyWhere: and the audio of its spoken instruction.
            if let Some(instruction) = &entry.spoken_instruction_file {
                remove_recording_file(&self.recordings_dir, instruction);
            }
        }

        // Delete from database
        conn.execute(
            "DELETE FROM transcription_history WHERE id = ?1",
            params![id],
        )?;

        debug!("Deleted history entry with id: {}", id);

        // Emit history updated event
        self.announce(HistoryChange::Deleted { id });

        Ok(())
    }

    /// Every entry whose recording is still there, with its size. A missing
    /// file counts as nothing. DanyWhere: the audio of its spoken
    /// instruction counts with it.
    fn stored_recordings_with_conn(
        conn: &Connection,
        recordings_dir: &Path,
    ) -> Result<Vec<StoredRecording>> {
        let mut stmt = conn.prepare(
            "SELECT id, file_name, saved, source_name, timestamp, spoken_instruction_file
             FROM transcription_history
             WHERE recording_removed IS NULL",
        )?;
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
    fn remove_recordings_with_conn(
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
    /// entries.
    fn convert_wav_recordings_with_conn(
        conn: &Connection,
        recordings_dir: &Path,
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
            match Self::convert_wav_recording(conn, recordings_dir, id, &file_name) {
                Ok(true) => converted.push(id),
                Ok(false) => {}
                Err(e) => warn!("Kept {} as WAV: {}", file_name, e),
            }
        }
        Ok(converted)
    }

    /// Convert one WAV recording; `false` when its entry went away meanwhile.
    fn convert_wav_recording(
        conn: &Connection,
        recordings_dir: &Path,
        id: i64,
        file_name: &str,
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

        let updated = conn.execute(
            "UPDATE transcription_history SET file_name = ?1 WHERE id = ?2 AND file_name = ?3",
            params![opus_name, id, file_name],
        )?;
        if updated == 0 {
            let _ = fs::remove_file(&opus);
            return Ok(false);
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
mod tests {
    use super::*;
    use rusqlite::{params, Connection};

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(
            "CREATE TABLE transcription_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                saved BOOLEAN NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                transcription_text TEXT NOT NULL,
                post_processed_text TEXT,
                post_process_prompt TEXT,
                post_process_requested BOOLEAN NOT NULL DEFAULT 0,
                source_name TEXT,
                language TEXT,
                language_source TEXT,
                recording_removed TEXT,
                transcription_correction TEXT,
                post_processed_correction TEXT,
                post_processed_from_correction TEXT,
                window_app_id TEXT,
                window_app_name TEXT,
                window_title TEXT,
                context_entry_ids TEXT,
                sent_as_context TEXT,
                word_replacements TEXT,
                versions TEXT,
                transcription_model TEXT,
                spoken_instruction TEXT,
                spoken_instruction_file TEXT,
                selected_text TEXT,
                selected_text_sent TEXT,
                dictation_profile TEXT,
                dictation_end TEXT,
                post_process_failure TEXT,
                delivered TEXT,
                context_outcome TEXT, failed_requests TEXT
            );",
        )
        .expect("create transcription_history table");
        conn
    }

    fn insert_entry(conn: &Connection, timestamp: i64, text: &str, post_processed: Option<&str>) {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                format!("handy-{}.wav", timestamp),
                timestamp,
                false,
                format!("Recording {}", timestamp),
                text,
                post_processed,
                Option::<String>::None,
                false,
            ],
        )
        .expect("insert history entry");
    }

    fn user_version(conn: &Connection) -> i32 {
        conn.pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("read user_version")
    }

    #[test]
    fn migrating_adds_columns_without_raising_the_version() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        for column in ADDED_COLUMNS {
            assert!(HistoryManager::has_column(&conn, column).expect("read table info"));
        }
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);

        // Opening it again changes nothing.
        HistoryManager::apply_migrations(&mut conn).expect("migrate again");
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
    }

    #[test]
    fn a_database_from_a_newer_handy_still_opens() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn.execute(
            "ALTER TABLE transcription_history ADD COLUMN from_the_future TEXT",
            [],
        )
        .expect("add newer column");
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as i32 + 3)
            .expect("set newer version");

        HistoryManager::apply_migrations(&mut conn).expect("open newer database");
        insert_entry(&conn, 100, "still works", None);
        let entry = HistoryManager::get_latest_entry_with_conn(&conn)
            .expect("fetch latest entry")
            .expect("entry exists");
        assert_eq!(entry.transcription_text, "still works");
    }

    #[test]
    fn reads_the_language_and_ignores_an_unknown_source() {
        let conn = setup_conn();
        let latest = |source: &str| {
            conn.execute(
                "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, language, language_source)
                 VALUES ('a.wav', (SELECT COUNT(*) FROM transcription_history), 'a', 'hallo', 'de', ?1)",
                [source],
            )
            .expect("insert entry");
            HistoryManager::get_latest_entry_with_conn(&conn)
                .unwrap()
                .unwrap()
        };
        let entry = latest("detected");
        assert_eq!(entry.language.as_deref(), Some("de"));
        assert_eq!(entry.language_source, Some(LanguageSource::Detected));
        assert_eq!(latest("from_the_future").language_source, None);
    }

    #[test]
    fn get_latest_entry_returns_none_when_empty() {
        let conn = setup_conn();
        let entry = HistoryManager::get_latest_entry_with_conn(&conn).expect("fetch latest entry");
        assert!(entry.is_none());
    }

    #[test]
    fn get_latest_entry_returns_newest_entry() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "first", None);
        insert_entry(&conn, 200, "second", Some("processed"));

        let entry = HistoryManager::get_latest_entry_with_conn(&conn)
            .expect("fetch latest entry")
            .expect("entry exists");

        assert_eq!(entry.timestamp, 200);
        assert_eq!(entry.transcription_text, "second");
        assert_eq!(entry.post_processed_text.as_deref(), Some("processed"));
    }

    #[test]
    fn get_latest_completed_entry_skips_empty_entries() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "completed", None);
        insert_entry(&conn, 200, "", None);

        let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .expect("fetch latest completed entry")
            .expect("completed entry exists");

        assert_eq!(entry.timestamp, 100);
        assert_eq!(entry.transcription_text, "completed");
    }

    #[test]
    fn get_latest_completed_entry_skips_files() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "dictated", None);
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES ('handy-file-1.wav', 200, 1, 'file', 'from a file', 'talk.mp3')",
            [],
        )
        .expect("insert file entry");

        let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
            .expect("fetch latest completed entry")
            .expect("completed entry exists");

        assert_eq!(entry.transcription_text, "dictated");
    }

    // ---- Storage limit -------------------------------------------------

    fn rec(id: i64, bytes: u64, timestamp: i64) -> StoredRecording {
        StoredRecording {
            id,
            bytes,
            saved: false,
            is_file: false,
            timestamp,
        }
    }

    #[test]
    fn unlimited_storage_removes_nothing() {
        let recordings = [rec(1, 900, 1), rec(2, 900, 2)];
        assert!(recordings_to_remove(&recordings, None).is_empty());
    }

    #[test]
    fn recordings_within_the_limit_stay() {
        let recordings = [rec(1, 100, 1), rec(2, 150, 2)];
        assert!(recordings_to_remove(&recordings, Some(250)).is_empty());
        assert!(recordings_to_remove(&recordings, Some(1_000)).is_empty());
    }

    #[test]
    fn the_oldest_recordings_go_first_until_the_rest_fits() {
        let recordings = [
            rec(1, 100, 10),
            rec(2, 100, 30),
            rec(3, 100, 20),
            rec(4, 100, 40),
        ];
        assert_eq!(recordings_to_remove(&recordings, Some(250)), vec![1, 3]);
        assert_eq!(recordings_to_remove(&recordings, Some(300)), vec![1]);
    }

    #[test]
    fn recordings_of_the_same_time_go_in_the_order_they_were_made() {
        let recordings = [rec(7, 100, 5), rec(3, 100, 5), rec(9, 100, 6)];
        assert_eq!(recordings_to_remove(&recordings, Some(150)), vec![3, 7]);
    }

    #[test]
    fn starred_recordings_are_never_removed_but_count() {
        let starred = StoredRecording {
            saved: true,
            ..rec(1, 300, 1)
        };
        let recordings = [starred, rec(2, 100, 2), rec(3, 100, 3)];
        assert_eq!(recordings_to_remove(&recordings, Some(450)), vec![2]);
    }

    #[test]
    fn transcribed_files_are_never_removed_but_count() {
        let file = StoredRecording {
            is_file: true,
            ..rec(1, 300, 1)
        };
        let recordings = [file, rec(2, 100, 2), rec(3, 100, 3)];
        assert_eq!(recordings_to_remove(&recordings, Some(450)), vec![2]);
    }

    #[test]
    fn when_protected_recordings_alone_exceed_the_limit_only_the_newest_stays() {
        let starred = StoredRecording {
            saved: true,
            ..rec(1, 600, 1)
        };
        let file = StoredRecording {
            is_file: true,
            ..rec(2, 100, 2)
        };
        let recordings = [rec(4, 50, 4), starred, file, rec(3, 50, 3), rec(5, 50, 5)];
        assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![3, 4]);
    }

    #[test]
    fn the_newest_recording_stays_even_when_it_alone_exceeds_the_limit() {
        let recordings = [rec(1, 100, 1), rec(2, 900, 2)];
        assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![1]);
        assert!(recordings_to_remove(&[rec(3, 900, 3)], Some(500)).is_empty());
    }

    #[test]
    fn the_newest_recording_stays_when_a_newer_one_is_starred() {
        let starred = StoredRecording {
            saved: true,
            ..rec(3, 600, 3)
        };
        let recordings = [rec(1, 50, 1), rec(2, 50, 2), starred];
        assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![1]);
    }

    #[test]
    fn usage_counts_all_recordings_and_the_protected_ones() {
        let starred = StoredRecording {
            saved: true,
            ..rec(1, 300, 1)
        };
        let file = StoredRecording {
            is_file: true,
            ..rec(2, 200, 2)
        };
        let usage = storage_usage(&[starred, file, rec(3, 50, 3)]);
        assert_eq!(
            usage,
            RecordingStorageUsage {
                total_bytes: 550,
                protected_bytes: 500,
            }
        );
        assert_eq!(storage_usage(&[]), RecordingStorageUsage::default());
    }

    // ---- Recordings on disk ----------------------------------------------

    /// Insert an entry whose recording is `file_name`; returns its id.
    fn insert_recording(
        conn: &Connection,
        timestamp: i64,
        file_name: &str,
        saved: bool,
        source_name: Option<&str>,
    ) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES (?1, ?2, ?3, 'title', ?4, ?5)",
            params![file_name, timestamp, saved, format!("text {timestamp}"), source_name],
        )
        .expect("insert recording entry");
        conn.last_insert_rowid()
    }

    fn entry_by_id(conn: &Connection, id: i64) -> Option<HistoryEntry> {
        conn.query_row(
            &format!("SELECT {ENTRY_COLUMNS} FROM transcription_history WHERE id = ?1"),
            params![id],
            HistoryManager::map_history_entry,
        )
        .optional()
        .expect("read entry")
    }

    fn tone(n: usize) -> Vec<f32> {
        (0..n).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect()
    }

    #[test]
    fn finds_the_recordings_that_are_still_there() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.opus"), vec![0u8; 1_000]).unwrap();
        std::fs::write(dir.path().join("b.opus"), vec![0u8; 2_000]).unwrap();
        std::fs::write(dir.path().join("f.opus"), vec![0u8; 3_000]).unwrap();
        let a = insert_recording(&conn, 1, "a.opus", false, None);
        let b = insert_recording(&conn, 2, "b.opus", true, None);
        let f = insert_recording(&conn, 3, "f.opus", false, Some("talk.mp3"));
        let removed = insert_recording(&conn, 4, "gone.opus", false, None);
        conn.execute(
            "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
            params![removed],
        )
        .unwrap();
        insert_recording(&conn, 5, "missing.opus", false, None);

        let mut found = HistoryManager::stored_recordings_with_conn(&conn, dir.path())
            .expect("list recordings");
        found.sort_by_key(|r| r.id);
        assert_eq!(
            found,
            vec![
                StoredRecording {
                    id: a,
                    bytes: 1_000,
                    saved: false,
                    is_file: false,
                    timestamp: 1
                },
                StoredRecording {
                    id: b,
                    bytes: 2_000,
                    saved: true,
                    is_file: false,
                    timestamp: 2
                },
                StoredRecording {
                    id: f,
                    bytes: 3_000,
                    saved: false,
                    is_file: true,
                    timestamp: 3
                },
            ]
        );
    }

    #[test]
    fn removing_a_recording_keeps_the_entry_and_its_text() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.opus"), b"audio").unwrap();
        std::fs::write(dir.path().join("b.opus"), b"audio").unwrap();
        let a = insert_recording(&conn, 1, "a.opus", false, None);
        let b = insert_recording(&conn, 2, "b.opus", false, None);

        HistoryManager::remove_recordings_with_conn(&conn, dir.path(), &[a], 99)
            .expect("remove recording");

        assert!(!dir.path().join("a.opus").exists(), "file deleted");
        let entry = entry_by_id(&conn, a).expect("entry kept");
        assert_eq!(entry.transcription_text, "text 1");
        assert!(entry.recording_removed);
        let other = entry_by_id(&conn, b).expect("other entry kept");
        assert!(!other.recording_removed);
        assert!(dir.path().join("b.opus").exists());
    }

    #[test]
    fn converts_wav_recordings_to_opus() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        crate::recording::save_wav_file(dir.path().join("handy-1.wav"), &tone(16_000)).unwrap();
        let id = insert_recording(&conn, 1, "handy-1.wav", false, None);

        let converted = HistoryManager::convert_wav_recordings_with_conn(&conn, dir.path())
            .expect("convert recordings");

        assert_eq!(converted, vec![id]);
        let entry = entry_by_id(&conn, id).unwrap();
        assert_eq!(entry.file_name, "handy-1.opus");
        assert!(!dir.path().join("handy-1.wav").exists(), "WAV deleted");
        let samples = crate::recording::read_opus_samples(dir.path().join("handy-1.opus"))
            .expect("read converted recording");
        assert_eq!(samples.len(), 16_000);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["handy-1.opus".to_string()]);
    }

    #[test]
    fn a_wav_that_cannot_be_read_stays_as_it_is() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("broken.wav"), b"not a wav at all").unwrap();
        let id = insert_recording(&conn, 1, "broken.wav", false, None);

        let converted = HistoryManager::convert_wav_recordings_with_conn(&conn, dir.path())
            .expect("conversion runs");

        assert!(converted.is_empty());
        assert_eq!(entry_by_id(&conn, id).unwrap().file_name, "broken.wav");
        let files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, vec!["broken.wav".to_string()]);
    }

    #[test]
    fn conversion_leaves_opus_missing_and_removed_recordings_alone() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        crate::recording::save_opus_file(dir.path().join("new.opus"), &tone(800)).unwrap();
        crate::recording::save_wav_file(dir.path().join("old.wav"), &tone(800)).unwrap();
        insert_recording(&conn, 1, "new.opus", false, None);
        insert_recording(&conn, 2, "missing.wav", false, None);
        let removed = insert_recording(&conn, 3, "old.wav", false, None);
        conn.execute(
            "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
            params![removed],
        )
        .unwrap();

        let converted = HistoryManager::convert_wav_recordings_with_conn(&conn, dir.path())
            .expect("conversion runs");

        assert!(converted.is_empty());
        assert_eq!(entry_by_id(&conn, removed).unwrap().file_name, "old.wav");
    }

    #[test]
    fn reads_the_samples_of_opus_and_wav_recordings() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        crate::recording::save_opus_file(dir.path().join("a.opus"), &tone(5_000)).unwrap();
        crate::recording::save_wav_file(dir.path().join("b.wav"), &tone(3_000)).unwrap();
        let a = insert_recording(&conn, 1, "a.opus", false, None);
        let b = insert_recording(&conn, 2, "b.wav", false, None);

        let samples = |id| {
            HistoryManager::recording_samples_in(&entry_by_id(&conn, id).unwrap(), dir.path())
                .expect("read samples")
                .len()
        };
        assert_eq!(samples(a), 5_000);
        assert_eq!(samples(b), 3_000);
    }

    #[test]
    fn a_removed_recording_has_no_samples() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        crate::recording::save_wav_file(dir.path().join("a.wav"), &tone(3_000)).unwrap();
        let id = insert_recording(&conn, 1, "a.wav", false, None);
        conn.execute(
            "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
            params![id],
        )
        .unwrap();

        let entry = entry_by_id(&conn, id).unwrap();
        assert!(HistoryManager::recording_samples_in(&entry, dir.path()).is_err());
    }

    // Transcribing an entry again from History.

    fn post_process_requested(conn: &Connection, id: i64) -> bool {
        entry_by_id(conn, id)
            .expect("entry exists")
            .post_process_requested
    }

    #[test]
    fn transcribing_again_with_post_processing_marks_the_entry() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "raw words", None);

        HistoryManager::update_transcription_with_conn(
            &conn,
            1,
            "new words".into(),
            Some("New words.".into()),
            None,
            TranscribedWith::default(),
            true,
        )
        .expect("update transcription");

        let entry = entry_by_id(&conn, 1).unwrap();
        assert_eq!(entry.transcription_text, "new words");
        assert_eq!(entry.post_processed_text.as_deref(), Some("New words."));
        assert!(entry.post_process_requested);
    }

    #[test]
    fn transcribing_again_as_dictated_keeps_how_it_was_dictated() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "plain", None);
        insert_entry(&conn, 200, "with post-processing", Some("Processed."));
        conn.execute(
            "UPDATE transcription_history SET post_process_requested = 1 WHERE id = 2",
            [],
        )
        .unwrap();

        HistoryManager::update_transcription_with_conn(
            &conn,
            1,
            "a".into(),
            None,
            None,
            TranscribedWith::default(),
            false,
        )
        .expect("update plain entry");
        HistoryManager::update_transcription_with_conn(
            &conn,
            2,
            "b".into(),
            Some("B.".into()),
            None,
            TranscribedWith::default(),
            true,
        )
        .expect("update post-processed entry");

        assert!(!post_process_requested(&conn, 1));
        assert!(post_process_requested(&conn, 2));
    }

    // DanyWhere: which speech model made an entry's transcription.

    fn entry_made_by(model: Option<&str>) -> HistoryEntry {
        HistoryEntry {
            id: 0,
            file_name: "handy-7.opus".to_string(),
            timestamp: 7,
            saved: false,
            title: "Recording 7".to_string(),
            transcription_text: "seven words".to_string(),
            post_processed_text: None,
            post_process_prompt: None,
            post_process_requested: false,
            source_name: None,
            language: None,
            language_source: None,
            transcription_model: model.map(str::to_string),
            recording_removed: false,
            recording_not_saved: false,
            versions: danywhere_core::history_versions::versions_of_new_entry(
                "seven words",
                None,
                Some(7_000),
                model,
            ),
            window_context: Default::default(),
            spoken_instruction: None,
            spoken_instruction_file: None,
            selection: None,
            dictation: None,
        }
    }

    #[test]
    fn migrating_adds_the_transcription_model_column() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        assert!(HistoryManager::has_column(&conn, "transcription_model").expect("read table info"));
    }

    #[test]
    fn a_new_entry_keeps_the_model_that_transcribed_it() {
        let conn = setup_conn();
        let id = HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
            .expect("insert entry");

        let entry = entry_by_id(&conn, id).unwrap();
        assert_eq!(entry.transcription_model.as_deref(), Some("canary-1b-v2"));
        // Its transcription, the entry's only version, knows it too.
        assert_eq!(
            entry.versions[0].steps[0].model.as_deref(),
            Some("canary-1b-v2")
        );
    }

    /// The column `versions` of entry `id` as stored.
    fn versions_column(conn: &Connection, id: i64) -> Option<String> {
        conn.query_row(
            "SELECT versions FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .expect("read versions")
    }

    #[test]
    fn a_new_entry_stores_its_stack_only_where_its_columns_lack_something() {
        let conn = setup_conn();
        // As before: derived from the other columns when it is read.
        let id = HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
            .expect("insert entry");
        assert_eq!(versions_column(&conn, id), None);

        // Its post-processing's prompt has a name those columns don't hold.
        let mut named = entry_made_by(None);
        named.post_processed_text = Some("Seven words.".to_string());
        named.versions = danywhere_core::history_versions::versions_of_new_entry(
            "seven words",
            Some("Seven words."),
            Some(7_000),
            None,
        );
        danywhere_core::history_versions::name_the_prompt(&mut named.versions, Some("E-Mail"));
        let id = HistoryManager::insert_with_conn(&conn, &named).expect("insert entry");
        assert!(versions_column(&conn, id).is_some());
        let read = entry_by_id(&conn, id).unwrap();
        assert_eq!(read.versions, named.versions);
        assert_eq!(
            read.versions[1].steps[0].prompt_name.as_deref(),
            Some("E-Mail")
        );
    }

    #[test]
    fn an_entry_from_before_has_no_model() {
        let conn = setup_conn();
        insert_entry(&conn, 100, "old words", Some("Old words."));

        let entry = entry_by_id(&conn, 1).unwrap();
        assert_eq!(entry.transcription_model, None);
        assert!(entry.versions.iter().all(|v| v.steps[0].model.is_none()));
    }

    #[test]
    fn transcribing_again_records_the_new_model() {
        let conn = setup_conn();
        HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
            .expect("insert entry");

        HistoryManager::update_transcription_with_conn(
            &conn,
            1,
            "new words".into(),
            Some("New words.".into()),
            None,
            TranscribedWith {
                language: None,
                model: Some("turbo".into()),
                server: None,
            },
            true,
        )
        .expect("update transcription");

        let entry = entry_by_id(&conn, 1).unwrap();
        assert_eq!(entry.transcription_model.as_deref(), Some("turbo"));
        assert_eq!(entry.versions[0].steps[0].model.as_deref(), Some("turbo"));
        // Post-processing is no speech model's.
        assert_eq!(entry.versions[1].steps[0].model, None);
    }

    // ---- History without the app (DanyWhere) -----------------------------

    use danywhere_core::events::testing::RecordingSink;
    use std::sync::Mutex;

    /// History opened in a folder of its own, with what it announced and a
    /// storage limit the test can change.
    struct OpenHistory {
        dir: tempfile::TempDir,
        history: HistoryManager,
        announced: Arc<RecordingSink>,
        limit: Arc<Mutex<RecordingStorageLimit>>,
    }

    fn open_history(limit: RecordingStorageLimit) -> OpenHistory {
        let dir = tempfile::tempdir().expect("temp dir");
        let announced = Arc::new(RecordingSink::default());
        let limit = Arc::new(Mutex::new(limit));
        let history = HistoryManager::open(dir.path(), announced.clone(), {
            let limit = Arc::clone(&limit);
            Arc::new(move || *limit.lock().unwrap())
        })
        .expect("open history");
        OpenHistory {
            dir,
            history,
            announced,
            limit,
        }
    }

    /// What a change is about: its action and the entry's id.
    fn about(change: &HistoryChange) -> (&'static str, i64) {
        match change {
            HistoryChange::Added { entry } => ("added", entry.id),
            HistoryChange::Updated { entry } => ("updated", entry.id),
            HistoryChange::Deleted { id } => ("deleted", *id),
            HistoryChange::Toggled { id } => ("toggled", *id),
        }
    }

    impl OpenHistory {
        /// What it announced since the last call.
        fn take_announced(&self) -> Vec<HistoryChange> {
            self.announced
                .take()
                .into_iter()
                .map(|event| match event {
                    CoreEvent::History(change) => change,
                    other => panic!("History sent {other:?}"),
                })
                .collect()
        }

        fn announced_about(&self) -> Vec<(&'static str, i64)> {
            self.take_announced().iter().map(about).collect()
        }

        /// A recording `file_name` of `bytes` (sparse: only its size counts).
        fn recording(&self, file_name: &str, bytes: u64) -> PathBuf {
            let path = self.history.recordings_dir().join(file_name);
            fs::File::create(&path)
                .and_then(|file| file.set_len(bytes))
                .expect("write recording");
            path
        }

        /// Save a dictation of `text` whose recording is `file_name`.
        fn save(&self, file_name: &str, text: &str) -> HistoryEntry {
            self.history
                .save_entry(
                    file_name.into(),
                    text.into(),
                    false,
                    None,
                    TranscribedWith {
                        language: None,
                        model: Some("test-model".into()),
                        server: None,
                    },
                )
                .expect("save entry")
        }

        fn entry(&self, id: i64) -> Option<HistoryEntry> {
            danywhere_core::runtime::block_on(self.history.get_entry_by_id(id)).expect("read entry")
        }
    }

    const MB: u64 = 1_000_000;

    #[test]
    fn opening_a_folder_creates_the_recordings_folder_and_the_database() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        assert_eq!(
            open.history.recordings_dir(),
            open.dir.path().join("recordings")
        );
        assert!(open.dir.path().join("recordings").is_dir());
        assert!(open.dir.path().join("history.db").is_file());
        assert!(open.take_announced().is_empty());
    }

    #[test]
    fn saving_a_dictation_stores_it_and_announces_it() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-1.opus", 1_000);

        let saved = open.save("handy-1.opus", "hello world");

        let announced = open.take_announced();
        assert_eq!(
            announced.iter().map(about).collect::<Vec<_>>(),
            vec![("added", saved.id)]
        );
        let HistoryChange::Added { entry } = &announced[0] else {
            unreachable!()
        };
        assert_eq!(entry.transcription_text, "hello world");
        let stored = open.entry(saved.id).expect("stored");
        assert_eq!(stored.transcription_text, "hello world");
        assert_eq!(stored.file_name, "handy-1.opus");
        assert_eq!(stored.transcription_model.as_deref(), Some("test-model"));
        assert!(!stored.recording_removed);
    }

    #[test]
    fn the_storage_limit_is_read_each_time_it_is_applied() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        let a_path = open.recording("a.opus", 60 * MB);
        let a = open.save("a.opus", "first");
        let b_path = open.recording("b.opus", 60 * MB);
        let b = open.save("b.opus", "second");
        // Unlimited: both stay.
        assert_eq!(
            open.announced_about(),
            vec![("added", a.id), ("added", b.id)]
        );
        assert!(a_path.exists() && b_path.exists());

        *open.limit.lock().unwrap() = RecordingStorageLimit::Mb100;
        let c_path = open.recording("c.opus", 60 * MB);
        let c = open.save("c.opus", "third");

        // 180 MB in 100 MB: the two older go, the newest stays.
        assert_eq!(
            open.announced_about(),
            vec![("added", c.id), ("updated", a.id), ("updated", b.id)]
        );
        assert!(!a_path.exists() && !b_path.exists() && c_path.exists());
        assert!(open.entry(a.id).unwrap().recording_removed);
        assert!(open.entry(b.id).unwrap().recording_removed);
        assert!(!open.entry(c.id).unwrap().recording_removed);
        // DanyWhere: removed by the limit, not unsaved.
        assert!(!open.entry(a.id).unwrap().recording_not_saved);
        assert_eq!(open.entry(a.id).unwrap().transcription_text, "first");
    }

    /// DanyWhere (review of 2026-12-05, finding 24): a storage limit that
    /// can't be applied after the entry is saved doesn't make the saved
    /// entry look failed; the limit is applied with the next one.
    #[test]
    fn a_storage_limit_that_cant_be_applied_keeps_the_saved_entry() {
        let open = open_history(RecordingStorageLimit::Mb100);
        open.recording("a.opus", 60 * MB);
        open.save("a.opus", "first");
        // Marking a recording removed fails, as on a full disk.
        open.history
            .get_connection()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER no_room BEFORE UPDATE OF recording_removed
                 ON transcription_history
                 BEGIN SELECT RAISE(FAIL, 'database or disk is full'); END;",
            )
            .unwrap();
        open.take_announced();
        open.recording("b.opus", 60 * MB);

        let saved = open.history.save_entry(
            "b.opus".into(),
            "second".into(),
            false,
            None,
            TranscribedWith::default(),
        );

        let saved = saved.expect("the entry is saved, so saving it didn't fail");
        assert_eq!(
            open.entry(saved.id).map(|entry| entry.transcription_text),
            Some("second".to_string())
        );
        assert_eq!(open.announced_about(), vec![("added", saved.id)]);
    }

    /// DanyWhere (finding 24): an entry whose recording couldn't be saved
    /// and checked stays without one, and what of the file is there goes.
    #[test]
    fn an_entry_whose_recording_was_not_saved_is_kept_without_it() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        let path = open.recording("a.opus", 1_000);
        let a = open.save("a.opus", "first");
        open.take_announced();

        open.history
            .recording_not_saved(a.id)
            .expect("marked as without recording");

        let entry = open.entry(a.id).expect("the entry stays");
        assert!(entry.recording_removed);
        assert!(
            entry.recording_not_saved,
            "History says why it has no recording"
        );
        assert_eq!(entry.transcription_text, "first");
        assert!(!path.exists(), "nothing of the recording stays behind");
        assert_eq!(open.announced_about(), vec![("updated", a.id)]);
        // 0.9.0 reads the column as an optional text and takes any value
        // as removed (`map_history_entry`): the mark must be a text.
        let stored: String = open
            .history
            .get_connection()
            .unwrap()
            .query_row(
                "SELECT typeof(recording_removed) FROM transcription_history WHERE id = ?1",
                params![a.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "text");
    }

    /// DanyWhere (layer rework, step 1e-a): History in the app's data folder
    /// is built without the app; its storage limit is the one in the settings
    /// file, read whenever it is applied.
    #[test]
    fn history_in_the_apps_folder_takes_its_limit_from_the_settings_file() {
        use danywhere_core::app_paths::SystemDirs;
        use danywhere_core::settings::testing::MemoryFile;

        let dir = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(dir.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let mut stored = danywhere_core::settings::get_default_settings();
        stored.recording_storage_limit = RecordingStorageLimit::Unlimited;
        let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
        let announced = Arc::new(RecordingSink::default());
        let open = OpenHistory {
            history: {
                let (history, start) = HistoryManager::new(
                    &paths,
                    announced.clone(),
                    file.clone(),
                    Arc::new(danywhere_core::notice_board::testing::RecordingNotices::default()),
                )
                .expect("history in the app's folder");
                assert_eq!(start, crate::history_open::HistoryStart::Opened);
                history
            },
            dir,
            announced,
            limit: Arc::new(Mutex::new(RecordingStorageLimit::Unlimited)),
        };
        assert_eq!(
            open.history.recordings_dir(),
            open.dir.path().join("recordings")
        );

        let a_path = open.recording("a.opus", 60 * MB);
        open.save("a.opus", "first");
        assert!(a_path.exists());

        danywhere_core::settings::update(&*file, |settings| {
            settings.recording_storage_limit = RecordingStorageLimit::Mb100;
            Ok(())
        })
        .unwrap();
        let b_path = open.recording("b.opus", 60 * MB);
        open.save("b.opus", "second");

        // 120 MB in 100 MB: the older recording goes.
        assert!(!a_path.exists() && b_path.exists());
    }

    #[test]
    fn recording_the_context_announces_the_entry_and_its_context() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let earlier = open.save("a.opus", "earlier");
        open.recording("b.opus", 1_000);
        let current = open.save("b.opus", "current");
        open.take_announced();

        let window = danywhere_core::dictation_context::CapturedApp {
            app_id: "com.apple.TextEdit".into(),
            app_name: "TextEdit".into(),
            title: Some("Notes".into()),
        };
        open.history
            .record_entry_context(current.id, Some(&window), &[], Some(&[earlier.id]))
            .expect("record context");

        let announced = open.take_announced();
        assert_eq!(
            announced.iter().map(about).collect::<Vec<_>>(),
            vec![("updated", current.id), ("updated", earlier.id)]
        );
        let HistoryChange::Updated { entry } = &announced[0] else {
            unreachable!()
        };
        let context = &entry.window_context;
        assert_eq!(context.window_app_id.as_deref(), Some("com.apple.TextEdit"));
        assert_eq!(context.window_title.as_deref(), Some("Notes"));
        assert_eq!(context.context_entry_ids, vec![earlier.id]);
        let stored_earlier = open.entry(earlier.id).unwrap();
        assert!(stored_earlier.window_context.sent_as_context_at.is_some());
    }

    // DanyWhere: what became of an entry's context (`history_context`).
    #[test]
    fn recording_what_became_of_the_context_announces_the_entry_when_it_changed() {
        use danywhere_core::dictation_context::EntryContextOutcome;
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let saved = open.save("a.opus", "first");
        open.take_announced();

        let outcome = EntryContextOutcome::NoTitle;
        open.history
            .record_context_outcome(saved.id, Some(&outcome))
            .expect("record the outcome");
        let announced = open.take_announced();
        assert_eq!(
            announced.iter().map(about).collect::<Vec<_>>(),
            vec![("updated", saved.id)]
        );
        let HistoryChange::Updated { entry } = &announced[0] else {
            unreachable!()
        };
        assert_eq!(entry.window_context.context_outcome, Some(outcome.clone()));
        let stored = open.entry(saved.id).unwrap();
        assert_eq!(stored.window_context.context_outcome, Some(outcome.clone()));

        // The same again changes nothing, so there is nothing to tell.
        open.history
            .record_context_outcome(saved.id, Some(&outcome))
            .expect("record it again");
        assert!(open.take_announced().is_empty());
        // Clearing it is a change, once.
        open.history
            .record_context_outcome(saved.id, None)
            .expect("clear it");
        assert_eq!(open.announced_about(), vec![("updated", saved.id)]);
        open.history
            .record_context_outcome(saved.id, None)
            .expect("clear it again");
        assert!(open.take_announced().is_empty());
        let stored = open.entry(saved.id).unwrap();
        assert_eq!(stored.window_context.context_outcome, None);
    }

    #[test]
    fn starring_an_entry_announces_it() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let entry = open.save("a.opus", "keep me");
        open.take_announced();

        danywhere_core::runtime::block_on(open.history.toggle_saved_status(entry.id))
            .expect("toggle");
        assert!(open.entry(entry.id).unwrap().saved);
        danywhere_core::runtime::block_on(open.history.toggle_saved_status(entry.id))
            .expect("toggle back");
        assert!(!open.entry(entry.id).unwrap().saved);

        assert_eq!(
            open.announced_about(),
            vec![("toggled", entry.id), ("toggled", entry.id)]
        );
    }

    #[test]
    fn deleting_an_entry_removes_its_recording_and_announces_it() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        let path = open.recording("a.opus", 1_000);
        let entry = open.save("a.opus", "gone soon");
        open.take_announced();

        danywhere_core::runtime::block_on(open.history.delete_entry(entry.id)).expect("delete");

        assert!(!path.exists());
        assert!(open.entry(entry.id).is_none());
        assert_eq!(open.announced_about(), vec![("deleted", entry.id)]);
    }

    #[test]
    fn transcribing_again_announces_the_new_text() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let entry = open.save("a.opus", "old words");
        open.take_announced();

        open.history
            .update_transcription(
                entry.id,
                "new words".into(),
                None,
                None,
                TranscribedWith {
                    language: None,
                    model: Some("other-model".into()),
                    server: None,
                },
                false,
            )
            .expect("update transcription");

        let announced = open.take_announced();
        assert_eq!(
            announced.iter().map(about).collect::<Vec<_>>(),
            vec![("updated", entry.id)]
        );
        let HistoryChange::Updated { entry: updated } = &announced[0] else {
            unreachable!()
        };
        assert_eq!(updated.transcription_text, "new words");
        assert_eq!(updated.transcription_model.as_deref(), Some("other-model"));
    }

    // ---- A DanyWhere server's part in a transcription (DanyWhere) ----------

    /// What a transcription says that the server of these tests wrote.
    fn the_server_ran() -> danywhere_core::history_versions::StepServer {
        danywhere_core::history_versions::StepServer::ran(Some("trooper-frankfurt".into()))
    }

    /// What ran `model`, with what `server` had to do with it.
    fn made_with(
        model: &str,
        server: Option<danywhere_core::history_versions::StepServer>,
    ) -> TranscribedWith {
        TranscribedWith {
            language: None,
            model: Some(model.into()),
            server,
        }
    }

    #[test]
    fn a_dictation_keeps_what_the_server_had_to_do_with_its_transcription() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let entry = open
            .history
            .save_entry(
                "a.opus".into(),
                "raw words".into(),
                false,
                None,
                made_with("test-model", Some(the_server_ran())),
            )
            .expect("save entry");
        assert_eq!(entry.versions[0].steps[0].server, Some(the_server_ran()));
        // As the database gives it back.
        let read = open.entry(entry.id).expect("the entry");
        assert_eq!(read.versions, entry.versions);

        // One made without a server set says nothing of one.
        open.recording("b.opus", 1_000);
        let plain = open.save("b.opus", "other words");
        assert_eq!(plain.versions[0].steps[0].server, None);
    }

    #[test]
    fn a_transcription_that_replaces_the_entrys_keeps_what_the_server_had_to_do_with_it() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let entry = open.save("a.opus", "old words");

        let updated = open
            .history
            .update_transcription(
                entry.id,
                "new words".into(),
                Some("New words.".into()),
                None,
                made_with("other-model", Some(the_server_ran())),
                true,
            )
            .expect("update transcription");
        assert_eq!(updated.versions.len(), 2);
        assert_eq!(updated.versions[0].text, "new words");
        assert_eq!(updated.versions[0].steps[0].server, Some(the_server_ran()));
        assert_eq!(updated.versions[1].steps[0].server, None);
        let read = open.entry(entry.id).expect("the entry");
        assert_eq!(read.versions, updated.versions);

        // Replaced once more by this computer without a server set: nothing
        // of the older transcription's server is left.
        let again = open
            .history
            .update_transcription(
                entry.id,
                "newer words".into(),
                None,
                None,
                made_with("other-model", None),
                false,
            )
            .expect("update transcription");
        assert_eq!(again.versions.len(), 1);
        assert_eq!(again.versions[0].steps[0].server, None);
    }

    // ---- The spoken instruction (DanyWhere, F6 ii) -------------------------

    /// The columns of [`ADDED_COLUMNS`] a database had before the spoken
    /// instruction.
    const COLUMNS_BEFORE_THE_INSTRUCTION: &[&str] = &[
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
    ];

    #[test]
    fn an_old_database_gets_the_instruction_columns_and_keeps_its_entries() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        Migrations::new(MIGRATIONS.to_vec())
            .to_latest(&mut conn)
            .expect("old migrations");
        for column in COLUMNS_BEFORE_THE_INSTRUCTION {
            conn.execute(
                &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
                [],
            )
            .expect("old column");
        }
        insert_entry(&conn, 100, "old words", Some("Old words."));

        HistoryManager::apply_migrations(&mut conn).expect("migrate");

        for column in ["spoken_instruction", "spoken_instruction_file"] {
            assert!(
                HistoryManager::has_column(&conn, column).expect("read table info"),
                "{column}"
            );
        }
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
        let entry = entry_by_id(&conn, 1).expect("entry kept");
        assert_eq!(entry.transcription_text, "old words");
        assert_eq!(entry.post_processed_text.as_deref(), Some("Old words."));
        assert_eq!(entry.versions.len(), 2);
        assert_eq!(entry.spoken_instruction, None);
        assert_eq!(entry.spoken_instruction_file, None);
    }

    // DanyWhere: the column with what became of an entry's context
    // (`history_context::OUTCOME_COLUMN`) came after every other one.
    #[test]
    fn an_old_database_gets_the_context_outcome_column_and_keeps_its_entries() {
        let outcome = crate::history_context::OUTCOME_COLUMN;
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        Migrations::new(MIGRATIONS.to_vec())
            .to_latest(&mut conn)
            .expect("old migrations");
        for column in ADDED_COLUMNS.iter().filter(|column| **column != outcome) {
            conn.execute(
                &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
                [],
            )
            .expect("old column");
        }
        insert_entry(&conn, 100, "old words", Some("Old words."));
        assert!(!HistoryManager::has_column(&conn, outcome).expect("read table info"));

        HistoryManager::apply_migrations(&mut conn).expect("migrate");

        assert!(HistoryManager::has_column(&conn, outcome).expect("read table info"));
        assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
        let entry = entry_by_id(&conn, 1).expect("entry kept");
        assert_eq!(entry.transcription_text, "old words");
        assert_eq!(entry.post_processed_text.as_deref(), Some("Old words."));
        assert_eq!(entry.window_context.context_outcome, None);
        assert_eq!(entry.window_context, Default::default());
    }

    #[test]
    fn the_instruction_audio_is_named_after_the_recording() {
        assert_eq!(
            spoken_instruction_file_name("handy-1764180000.opus"),
            "handy-1764180000-instruction.opus"
        );
        assert_eq!(
            spoken_instruction_file_name("handy-1.wav"),
            "handy-1-instruction.opus"
        );
    }

    fn instruction(text: &str, samples: usize) -> SpokenInstruction {
        SpokenInstruction {
            text: text.to_string(),
            samples: tone(samples),
        }
    }

    impl OpenHistory {
        /// Save a dictation of `text` (post-processed to `post_processed`)
        /// with `instruction`, whose recording is `file_name`.
        fn save_with(
            &self,
            file_name: &str,
            text: &str,
            post_processed: Option<&str>,
            instruction: Option<SpokenInstruction>,
        ) -> HistoryEntry {
            self.history
                .save_entry_with_instruction(
                    file_name.into(),
                    text.into(),
                    post_processed.is_some(),
                    post_processed.map(|text| danywhere_core::history_versions::PostProcessed {
                        text: text.into(),
                        prompt: Some("Fix it".into()),
                        prompt_name: Some("Dictation".into()),
                        spoken_instruction: false,
                        ..Default::default()
                    }),
                    TranscribedWith::default(),
                    instruction,
                )
                .expect("save entry")
        }

        /// The files in the recordings folder, sorted.
        fn files(&self) -> Vec<String> {
            let mut files: Vec<String> = fs::read_dir(self.history.recordings_dir())
                .expect("read recordings")
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            files.sort();
            files
        }
    }

    #[test]
    fn saving_a_dictation_with_an_instruction_keeps_its_text_and_its_audio() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-5.opus", 1_000);

        let saved = open.save_with(
            "handy-5.opus",
            "Dzień dobry",
            None,
            Some(instruction("translate it into Polish", 8_000)),
        );

        assert_eq!(
            saved.spoken_instruction.as_deref(),
            Some("translate it into Polish")
        );
        assert_eq!(
            saved.spoken_instruction_file.as_deref(),
            Some("handy-5-instruction.opus")
        );
        let audio = open
            .history
            .recordings_dir()
            .join("handy-5-instruction.opus");
        let samples = crate::recording::read_recording_samples(&audio).expect("read audio");
        assert_eq!(samples.len(), 8_000);
        let stored = open.entry(saved.id).expect("stored");
        assert_eq!(stored.spoken_instruction, saved.spoken_instruction);
        assert_eq!(
            stored.spoken_instruction_file,
            saved.spoken_instruction_file
        );
        let announced = open.take_announced();
        let HistoryChange::Added { entry } = &announced[0] else {
            unreachable!()
        };
        assert_eq!(entry.spoken_instruction, saved.spoken_instruction);
        // Nothing written aside is left.
        assert_eq!(
            open.files(),
            vec![
                "handy-5-instruction.opus".to_string(),
                "handy-5.opus".to_string()
            ]
        );
    }

    // DanyWhere (user, 2026-11-29): a dictation's ✨ version keeps what made
    // it, in the column, as one made in History does.
    #[test]
    fn saving_a_post_processed_dictation_keeps_what_made_it() {
        use danywhere_core::history_versions::{
            AiStepDetails, PostProcessed, SentRequest, StepProfile, StepPrompt,
        };
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-8.opus", 1_000);
        let details = AiStepDetails {
            prompts: vec![StepPrompt {
                name: "Diktat".into(),
                text: "Bereinige das Diktat.".into(),
            }],
            profile: Some(StepProfile {
                id: "default".into(),
                name: "Standard".into(),
            }),
            provider: Some("openrouter".into()),
            model: Some("baidu/ernie-5.5-flash:free".into()),
            instruction: Some("auf Englisch".into()),
            selection: None,
            // DanyWhere (user, 2026-12-06): the request as it went out.
            request: Some(SentRequest {
                system: None,
                user: "Bereinige das Diktat.\n\n<transcript>\nrohe Worte\n</transcript>".into(),
                context_entry_ids: vec![5],
            }),
            server: None,
        };

        let saved = open
            .history
            .save_entry_with_instruction(
                "handy-8.opus".into(),
                "rohe Worte".into(),
                true,
                Some(PostProcessed {
                    text: "Raw words.".into(),
                    prompt: Some("Bereinige das Diktat.".into()),
                    prompt_name: Some("Diktat".into()),
                    spoken_instruction: true,
                    details: details.clone(),
                }),
                TranscribedWith {
                    language: None,
                    model: Some("parakeet-tdt-0.6b-v3".into()),
                    server: None,
                },
                Some(instruction("auf Englisch", 4_000)),
            )
            .expect("save entry");

        let step = &saved.versions[1].steps[0];
        assert_eq!(step.prompts, details.prompts);
        assert_eq!(step.profile, details.profile);
        assert_eq!(step.provider, details.provider);
        assert_eq!(step.model, details.model);
        assert_eq!(step.instruction.as_deref(), Some("auf Englisch"));
        assert!(step.spoken_instruction);
        assert_eq!(step.request, details.request);
        // The transcription keeps its own model, and nothing of the AI's.
        let transcribed = &saved.versions[0].steps[0];
        assert_eq!(transcribed.model.as_deref(), Some("parakeet-tdt-0.6b-v3"));
        assert!(transcribed.prompts.is_empty());
        assert_eq!(transcribed.profile, None);
        assert_eq!(transcribed.request, None);
        assert_eq!(
            open.entry(saved.id).expect("stored").versions,
            saved.versions
        );
    }

    #[test]
    fn saving_a_dictation_without_an_instruction_keeps_none() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-6.opus", 1_000);

        let saved = open.save_with("handy-6.opus", "plain words", None, None);

        assert_eq!(saved.spoken_instruction, None);
        assert_eq!(saved.spoken_instruction_file, None);
        let stored = open.entry(saved.id).expect("stored");
        assert_eq!(stored.spoken_instruction, None);
        assert_eq!(open.files(), vec!["handy-6.opus".to_string()]);
    }

    #[test]
    fn an_instruction_heard_as_nothing_keeps_its_audio() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-7.opus", 1_000);

        let saved = open.save_with("handy-7.opus", "words", None, Some(instruction("", 4_000)));

        assert_eq!(saved.spoken_instruction.as_deref(), Some(""));
        assert_eq!(
            saved.spoken_instruction_file.as_deref(),
            Some("handy-7-instruction.opus")
        );
    }

    #[test]
    fn an_instruction_without_audio_keeps_only_its_text() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-8.opus", 1_000);

        let saved = open.save_with(
            "handy-8.opus",
            "words",
            None,
            Some(instruction("make it formal", 0)),
        );

        assert_eq!(saved.spoken_instruction.as_deref(), Some("make it formal"));
        assert_eq!(saved.spoken_instruction_file, None);
        assert_eq!(open.files(), vec!["handy-8.opus".to_string()]);
    }

    #[test]
    fn a_post_processing_with_the_instruction_says_so_on_its_step() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        open.recording("b.opus", 1_000);

        let with = open.save_with(
            "a.opus",
            "dear sir",
            Some("Dear Sir or Madam,"),
            Some(instruction("make it formal", 1_600)),
        );
        let without = open.save_with("b.opus", "dear sir", Some("Dear Sir,"), None);

        assert!(!with.versions[0].steps[0].spoken_instruction);
        assert!(with.versions[1].steps[0].spoken_instruction);
        assert_eq!(
            with.versions[1].steps[0].prompt_name.as_deref(),
            Some("Dictation")
        );
        assert_eq!(open.entry(with.id).unwrap().versions, with.versions);
        assert!(!without.versions[1].steps[0].spoken_instruction);
        assert_eq!(open.entry(without.id).unwrap().versions, without.versions);
    }

    /// DanyWhere (strand Z1): an instruction heard as nothing went to no
    /// model, so its post-processing ran with the profile's prompts alone.
    #[test]
    fn a_post_processing_with_an_instruction_heard_as_nothing_is_not_marked() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("a.opus", 1_000);
        let saved = open.save_with(
            "a.opus",
            "dear sir",
            Some("Dear Sir,"),
            Some(instruction("  ", 1_600)),
        );
        assert_eq!(saved.spoken_instruction.as_deref(), Some(""));
        assert!(!saved.versions[1].steps[0].spoken_instruction);
    }

    #[test]
    fn deleting_an_entry_deletes_its_instruction_audio() {
        let open = open_history(RecordingStorageLimit::Unlimited);
        open.recording("handy-9.opus", 1_000);
        let saved = open.save_with(
            "handy-9.opus",
            "words",
            None,
            Some(instruction("translate it", 1_600)),
        );
        assert_eq!(open.files().len(), 2);

        danywhere_core::runtime::block_on(open.history.delete_entry(saved.id)).expect("delete");

        assert!(open.files().is_empty(), "{:?}", open.files());
        assert!(open.entry(saved.id).is_none());
    }

    #[test]
    fn the_storage_limit_counts_and_removes_the_instruction_audio_with_the_recording() {
        let conn = setup_conn();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.opus"), vec![0u8; 1_000]).unwrap();
        std::fs::write(dir.path().join("a-instruction.opus"), vec![0u8; 300]).unwrap();
        let a = insert_recording(&conn, 1, "a.opus", false, None);
        conn.execute(
            "UPDATE transcription_history
             SET spoken_instruction = 'translate it', spoken_instruction_file = 'a-instruction.opus'
             WHERE id = ?1",
            params![a],
        )
        .unwrap();

        let found = HistoryManager::stored_recordings_with_conn(&conn, dir.path())
            .expect("list recordings");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, 1_300);

        HistoryManager::remove_recordings_with_conn(&conn, dir.path(), &[a], 99)
            .expect("remove recording");

        assert!(!dir.path().join("a.opus").exists());
        assert!(!dir.path().join("a-instruction.opus").exists());
        let entry = entry_by_id(&conn, a).expect("entry kept");
        assert!(entry.recording_removed);
        assert_eq!(entry.spoken_instruction.as_deref(), Some("translate it"));
        assert_eq!(entry.spoken_instruction_file, None);
    }
}
