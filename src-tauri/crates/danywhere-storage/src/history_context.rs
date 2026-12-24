//! DanyWhere: History's side of the context from earlier dictations (layer
//! rework, strand W6): the queries for the entries of one window, the
//! recording of an entry's window, word replacements and context, and the
//! reading of them from its row. The choice of what goes along stays in the
//! core (`dictation_context`), which asks through its port
//! [`EarlierDictations`]. What became of an entry's context when it was last
//! post-processed (`EntryContextOutcome`) is decided there too and kept
//! here, in a column of its own ([`OUTCOME_COLUMN`]).

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::history::HistoryManager;
use danywhere_core::dictation_context::{
    is_excluded_app, CapturedApp, ContextQuery, EarlierDictations, EntryContextOutcome,
    EntryWindowContext, SamePlace, SentAsContext, WordReplacement,
};
use danywhere_core::failed_request::Reached;
use danywhere_core::history_entry::HistoryEntry;

/// Entries made in `place` between `since` and the query's bound, newest
/// first, with what each "is" (`history_versions::entry_text`). Entries of
/// apps on the exclusion list never count, also when they were excluded only
/// later.
pub fn context_candidates(
    conn: &Connection,
    place: &SamePlace,
    query: &ContextQuery,
    since: i64,
    excluded: &[String],
) -> Result<Vec<(i64, String)>> {
    // Not older than `since` and before the query's bound, newest first.
    const BOUNDS: &str = "timestamp >= ?1
                   AND (timestamp < ?2 OR (timestamp = ?2 AND id < ?3))
                 ORDER BY timestamp DESC, id DESC
                 LIMIT 100";
    let columns = HistoryManager::entry_columns();
    let entries = match place {
        SamePlace::Window { app_id, title } => entries_of(
            conn,
            &format!(
                "SELECT {} FROM transcription_history
                 WHERE window_app_id = ?4 AND window_title = ?5
                   AND {}",
                columns, BOUNDS
            ),
            params![
                since,
                query.before_timestamp,
                query.before_id,
                app_id,
                title
            ],
        )?,
        // Every window of the app, also one without a title.
        SamePlace::App { app_id } => entries_of(
            conn,
            &format!(
                "SELECT {} FROM transcription_history
                 WHERE window_app_id = ?4
                   AND {}",
                columns, BOUNDS
            ),
            params![since, query.before_timestamp, query.before_id, app_id],
        )?,
    };
    let mut found = Vec::new();
    for entry in entries {
        let context = &entry.window_context;
        if is_excluded_app(
            context.window_app_id.as_deref().unwrap_or_default(),
            context.window_app_name.as_deref().unwrap_or_default(),
            excluded,
        ) {
            continue;
        }
        found.push((
            entry.id,
            danywhere_core::history_versions::entry_text(&entry).to_string(),
        ));
    }
    Ok(found)
}

/// When the newest entry made in `place` before the query's bound was made
/// (Unix seconds), however long ago: what tells an earlier dictation that
/// was too old from none at all. Entries of apps on the exclusion list
/// never count. `None` without one.
pub fn newest_in_place(
    conn: &Connection,
    place: &SamePlace,
    query: &ContextQuery,
    excluded: &[String],
) -> Result<Option<i64>> {
    // Before the query's bound, newest first, with what tells whose app is
    // excluded.
    const COLUMNS: &str = "timestamp, window_app_id, window_app_name";
    const BOUNDS: &str = "(timestamp < ?1 OR (timestamp = ?1 AND id < ?2))
                 ORDER BY timestamp DESC, id DESC";
    match place {
        SamePlace::Window { app_id, title } => newest_not_excluded(
            conn,
            &format!(
                "SELECT {COLUMNS} FROM transcription_history
                 WHERE window_app_id = ?3 AND window_title = ?4
                   AND {BOUNDS}"
            ),
            params![query.before_timestamp, query.before_id, app_id, title],
            excluded,
        ),
        // Every window of the app, also one without a title.
        SamePlace::App { app_id } => newest_not_excluded(
            conn,
            &format!(
                "SELECT {COLUMNS} FROM transcription_history
                 WHERE window_app_id = ?3
                   AND {BOUNDS}"
            ),
            params![query.before_timestamp, query.before_id, app_id],
            excluded,
        ),
    }
}

/// When the first row `sql` selects with `values` was made whose app is not
/// in `excluded`; a row is its time, its app's id and its app's name.
fn newest_not_excluded(
    conn: &Connection,
    sql: &str,
    values: &[&dyn rusqlite::ToSql],
    excluded: &[String],
) -> Result<Option<i64>> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query(values)?;
    while let Some(row) = rows.next()? {
        let app_id: Option<String> = row.get(1)?;
        let app_name: Option<String> = row.get(2)?;
        if !is_excluded_app(
            app_id.as_deref().unwrap_or_default(),
            app_name.as_deref().unwrap_or_default(),
            excluded,
        ) {
            return Ok(Some(row.get(0)?));
        }
    }
    Ok(None)
}

/// When entry `id` was made (Unix seconds); `None` when it is gone.
pub fn made_at(conn: &Connection, id: i64) -> Result<Option<i64>> {
    let made_at = conn
        .query_row(
            "SELECT timestamp FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(made_at)
}

/// The rows `sql` selects with `values`, as entries.
fn entries_of(
    conn: &Connection,
    sql: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<Vec<HistoryEntry>> {
    let mut statement = conn.prepare(sql)?;
    let entries = statement
        .query_map(values, HistoryManager::map_entry_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(entries)
}

/// Stores the entry's window, word replacements and context. DanyWhere:
/// the context entries are marked as sent by the post-processing whose
/// request took them (`SentAsContext`), surely or maybe, as it went out;
/// marking them here again would make a request that may have gone out
/// one that surely did.
pub fn record_entry_context(
    conn: &Connection,
    id: i64,
    window: Option<&CapturedApp>,
    replacements: &[WordReplacement],
    context_ids: Option<&[i64]>,
) -> Result<()> {
    let replacements_json = serde_json::to_string(replacements)?;
    conn.execute(
        "UPDATE transcription_history SET word_replacements = ?1 WHERE id = ?2",
        params![replacements_json, id],
    )?;
    if let Some(window) = window {
        conn.execute(
            "UPDATE transcription_history
             SET window_app_id = ?1, window_app_name = ?2, window_title = ?3
             WHERE id = ?4",
            params![window.app_id, window.app_name, window.title, id],
        )?;
    }
    // `None`: not asked for this time, so whatever it had stays (a NULL
    // column means it never asked).
    let Some(context_ids) = context_ids else {
        return Ok(());
    };
    conn.execute(
        "UPDATE transcription_history SET context_entry_ids = ?1 WHERE id = ?2",
        params![serde_json::to_string(context_ids)?, id],
    )?;
    Ok(())
}

/// DanyWhere: marks the entries `ids` as sent as context at `now`
/// (`SentAsContext`). Returns the ids of those History shows.
pub fn mark_sent_as_context(conn: &Connection, ids: &[i64], now: i64) -> Result<Vec<i64>> {
    mark_in(conn, "sent_as_context", ids, now)
}

/// DanyWhere: the column that says when an entry last went out as context
/// of a request that may have reached its server or provider and got no
/// answer (Unix seconds as text, as `sent_as_context`): a time-out, a
/// connection lost on the way. Nullable, added beside the others; an older
/// build doesn't read it, and its `sent_as_context` keeps what it meant.
pub const MAYBE_SENT_AS_CONTEXT_COLUMN: &str = "sent_as_context_maybe";

/// DanyWhere: marks the entries `ids` as maybe sent as context at `now`
/// (`SentAsContext` with `Reached::Maybe`). Returns the ids of those there
/// are.
pub fn mark_maybe_sent_as_context(conn: &Connection, ids: &[i64], now: i64) -> Result<Vec<i64>> {
    mark_in(conn, MAYBE_SENT_AS_CONTEXT_COLUMN, ids, now)
}

fn mark_in(conn: &Connection, column: &str, ids: &[i64], now: i64) -> Result<Vec<i64>> {
    let mut changed = Vec::new();
    for id in ids {
        // One a clearing hides now says it once "Undo" brings it back.
        let table = crate::history_clear::table_of(conn, *id)?;
        let updated = conn.execute(
            &format!("UPDATE {table} SET {column} = ?1 WHERE id = ?2"),
            params![now.to_string(), id],
        )?;
        if updated > 0 && table == "transcription_history" && !changed.contains(id) {
            changed.push(*id);
        }
    }
    Ok(changed)
}

/// The column with what became of an entry's context when it was last
/// post-processed (JSON, `EntryContextOutcome`).
pub const OUTCOME_COLUMN: &str = "context_outcome";

/// Stores what became of the context of entry `id` when it was last
/// post-processed, in place of what it had; `None` clears it. Whether that
/// changed the entry.
pub fn record_context_outcome(
    conn: &Connection,
    id: i64,
    outcome: Option<&EntryContextOutcome>,
) -> Result<bool> {
    let json = outcome.map(serde_json::to_string).transpose()?;
    // `IS NOT` also tells a value from none: only a change counts.
    let updated = conn.execute(
        &format!(
            "UPDATE transcription_history SET {OUTCOME_COLUMN} = ?1
             WHERE id = ?2 AND {OUTCOME_COLUMN} IS NOT ?1"
        ),
        params![json, id],
    )?;
    Ok(updated > 0)
}

/// Reads an entry's window and context from its row (see
/// `HistoryManager::map_history_entry`).
pub fn window_context_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntryWindowContext> {
    let json_list = |column: &str| -> rusqlite::Result<Option<String>> { row.get(column) };
    Ok(EntryWindowContext {
        window_app_id: row.get("window_app_id")?,
        window_app_name: row.get("window_app_name")?,
        window_title: row.get("window_title")?,
        context_requested: json_list("context_entry_ids")?.is_some(),
        context_entry_ids: json_list("context_entry_ids")?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        sent_as_context_at: row
            .get::<_, Option<String>>("sent_as_context")?
            .and_then(|at| at.parse().ok()),
        maybe_sent_as_context_at: row
            .get::<_, Option<String>>(MAYBE_SENT_AS_CONTEXT_COLUMN)?
            .and_then(|at| at.parse().ok()),
        word_replacements: json_list("word_replacements")?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        // One this build can't read (a newer build's) is none.
        context_outcome: json_list(OUTCOME_COLUMN)?
            .and_then(|json| serde_json::from_str(&json).ok()),
    })
}

/// DanyWhere: a post-processing's request goes out with the entries as
/// context: they are marked now, and the frontend hears of each.
impl SentAsContext for HistoryManager {
    fn sent_as_context(&self, ids: &[i64], reached: Reached) {
        let mark = match reached {
            Reached::Yes => mark_sent_as_context,
            Reached::Maybe => mark_maybe_sent_as_context,
            Reached::No => return,
        };
        let marked = self.write(|conn| {
            let changed = mark(conn, ids, chrono::Utc::now().timestamp())?;
            Ok(entries_changed(conn, &changed))
        });
        match marked {
            Ok(entries) => entries.iter().for_each(|entry| self.emit_entry(entry)),
            Err(e) => log::warn!("Failed to mark the entries sent as context: {e}"),
        }
    }
}

impl EarlierDictations for HistoryManager {
    fn earlier_in_place(
        &self,
        place: &SamePlace,
        query: &ContextQuery,
        since: i64,
        excluded: &[String],
    ) -> Result<Vec<(i64, String)>> {
        let conn = self.get_connection()?;
        context_candidates(&conn, place, query, since, excluded)
    }

    fn newest_in_place(
        &self,
        place: &SamePlace,
        query: &ContextQuery,
        excluded: &[String],
    ) -> Result<Option<i64>> {
        let conn = self.get_connection()?;
        newest_in_place(&conn, place, query, excluded)
    }

    fn made_at(&self, id: i64) -> Result<Option<i64>> {
        let conn = self.get_connection()?;
        made_at(&conn, id)
    }
}

impl HistoryManager {
    /// See [`record_context_outcome`]; tells the frontend about the entry
    /// when it changed.
    pub fn record_context_outcome(
        &self,
        id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> Result<()> {
        let changed = self.write(|conn| {
            let changed = record_context_outcome(conn, id, outcome)?.then_some(id);
            Ok(entries_changed(conn, changed.as_slice()))
        })?;
        changed.iter().for_each(|entry| self.emit_entry(entry));
        Ok(())
    }

    /// [`record_context_outcome`] without telling the frontend, for the
    /// dictation tests' fakes, whose events follow the flow's.
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_context_outcome_quietly(
        &self,
        id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> Result<()> {
        self.write(|conn| record_context_outcome(conn, id, outcome).map(|_| ()))
    }

    /// See [`record_entry_context`]; tells the frontend about every entry it
    /// changed.
    pub fn record_entry_context(
        &self,
        id: i64,
        window: Option<&CapturedApp>,
        replacements: &[WordReplacement],
        context_ids: Option<&[i64]>,
    ) -> Result<()> {
        let changed = self.write(|conn| {
            record_entry_context(conn, id, window, replacements, context_ids)?;
            Ok(entries_changed(conn, &[id]))
        })?;
        changed.iter().for_each(|entry| self.emit_entry(entry));
        Ok(())
    }
}

/// The entries `ids` as a change just left them, for the window; one that
/// can't be read is only logged.
fn entries_changed(conn: &Connection, ids: &[i64]) -> Vec<HistoryEntry> {
    let entry = |id: &i64| match HistoryManager::entry_with_conn(conn, *id) {
        Ok(entry) => Some(entry),
        Err(e) => {
            log::warn!("Could not reload history entry {id}: {e}");
            None
        }
    };
    ids.iter().filter_map(entry).collect()
}

/// The entries dictated in the window `app_id` + `title`, newest first, at
/// most `limit`: what the History shows when filtered to one window.
pub fn entries_in_window(
    conn: &Connection,
    app_id: &str,
    title: &str,
    limit: usize,
) -> Result<Vec<HistoryEntry>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {} FROM transcription_history
         WHERE window_app_id = ?1 AND window_title = ?2
         ORDER BY timestamp DESC, id DESC
         LIMIT ?3",
        HistoryManager::entry_columns()
    ))?;
    let entries = statement
        .query_map(
            params![app_id, title, limit as i64],
            HistoryManager::map_entry_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(entries)
}

/// How many entries were dictated in the app `app_id`, whatever their
/// window, also one without a title of its own: what History's "same app"
/// filter finds in all (`history_search`, `same_app`).
pub fn count_in_app(conn: &Connection, app_id: &str) -> Result<u32> {
    let count = conn.query_row(
        "SELECT COUNT(*) FROM transcription_history WHERE window_app_id = ?1",
        params![app_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// The entries with these ids, oldest first; ids that no longer exist are
/// left out.
pub fn entries_by_ids(conn: &Connection, ids: &[i64]) -> Result<Vec<HistoryEntry>> {
    let mut entries = Vec::new();
    for id in ids {
        match HistoryManager::entry_with_conn(conn, *id) {
            Ok(entry) => entries.push(entry),
            Err(e) => log::debug!("History entry {id} is gone: {e}"),
        }
    }
    entries.sort_by_key(|entry| (entry.timestamp, entry.id));
    Ok(entries)
}

/// How many entries the History shows at most for one window.
const WINDOW_FILTER_LIMIT: usize = 500;

/// The History filtered to one window (the criterion context is chosen by),
/// at most [`WINDOW_FILTER_LIMIT`] entries.
pub fn history_in_window(
    history: &HistoryManager,
    app_id: &str,
    title: &str,
) -> std::result::Result<Vec<HistoryEntry>, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    entries_in_window(&conn, app_id, title, WINDOW_FILTER_LIMIT).map_err(|e| e.to_string())
}

/// How many entries History has of one app, whatever their window.
pub fn history_count_in_app(
    history: &HistoryManager,
    app_id: &str,
) -> std::result::Result<u32, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    count_in_app(&conn, app_id).map_err(|e| e.to_string())
}

/// The entries `ids` (those still there), oldest first.
pub fn history_by_ids(
    history: &HistoryManager,
    ids: &[i64],
) -> std::result::Result<Vec<HistoryEntry>, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    entries_by_ids(&conn, ids).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::dictation_context::{
        build_context_block, default_excluded_apps, select_context, since_timestamp,
        CapturedWindow, ContextScope, NoApp,
    };

    /// The candidates of `query` in the place `scope` gives it; none when it
    /// has no such place.
    fn candidates_in(
        conn: &Connection,
        scope: ContextScope,
        query: &ContextQuery,
        since: i64,
        excluded: &[String],
    ) -> Result<Vec<(i64, String)>> {
        match query.place(scope) {
            Some(place) => context_candidates(conn, &place, query, since, excluded),
            None => Ok(Vec::new()),
        }
    }

    /// [`candidates_in`] the same window, the factory scope.
    fn in_window(
        conn: &Connection,
        query: &ContextQuery,
        since: i64,
        excluded: &[String],
    ) -> Result<Vec<(i64, String)>> {
        candidates_in(conn, ContextScope::Window, query, since, excluded)
    }

    fn candidates(texts: &[(i64, &str)]) -> Vec<(i64, String)> {
        texts.iter().map(|(id, t)| (*id, t.to_string())).collect()
    }

    fn replacement(original: &str, replacement: &str) -> WordReplacement {
        WordReplacement {
            original: original.to_string(),
            replacement: replacement.to_string(),
        }
    }

    fn window(app_id: &str, title: &str) -> CapturedWindow {
        CapturedWindow {
            app_id: app_id.to_string(),
            app_name: app_id.to_string(),
            title: title.to_string(),
        }
    }

    fn signal(title: Option<&str>) -> CapturedApp {
        CapturedApp {
            app_id: "org.whispersystems.signal-desktop".to_string(),
            app_name: "Signal".to_string(),
            title: title.map(str::to_string),
        }
    }

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn
    }

    fn insert(conn: &Connection, timestamp: i64, text: &str, win: Option<&CapturedWindow>) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                window_app_id, window_app_name, window_title
            ) VALUES ('a.opus', ?1, 0, 't', ?2, ?3, ?4, ?5)",
            params![
                timestamp,
                text,
                win.map(|w| w.app_id.clone()),
                win.map(|w| w.app_name.clone()),
                win.map(|w| w.title.clone()),
            ],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    fn query(win: Option<CapturedWindow>, before: i64, before_id: i64) -> ContextQuery {
        ContextQuery {
            text_parts: Vec::new(),
            waits_for: None,
            app: win.clone().map(CapturedApp::from),
            window: win,
            no_app: NoApp::NotCaptured,
            before_timestamp: before,
            before_id,
            word_replacements: Vec::new(),
            kept_selection: None,
            dictation_language: None,
            pieces: Vec::new(),
        }
    }

    // DanyWhere: the number beside History's "same app" filter.
    #[test]
    fn an_apps_entries_are_counted_whatever_their_window() {
        let conn = database();
        let release = window("com.googlecode.iterm2", "Release");
        let notes = window("com.googlecode.iterm2", "notes — vim");
        insert(&conn, 100, "eins", Some(&release));
        insert(&conn, 110, "zwei", Some(&notes));
        insert(&conn, 120, "drei", Some(&release));
        insert(
            &conn,
            130,
            "andere App",
            Some(&window("com.apple.mail", "Inbox")),
        );
        insert(&conn, 140, "ohne Fenster", None);
        // A window without a title of its own counts too.
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                window_app_id, window_app_name
            ) VALUES ('a.opus', 150, 0, 't', 'vier', 'com.googlecode.iterm2', 'iTerm2')",
            [],
        )
        .expect("insert entry");

        assert_eq!(
            count_in_app(&conn, "com.googlecode.iterm2").expect("count"),
            4
        );
        assert_eq!(count_in_app(&conn, "com.apple.mail").expect("count"), 1);
        // By the id, exactly: no part of it, and no app History doesn't know.
        assert_eq!(count_in_app(&conn, "com.googlecode").expect("count"), 0);
        assert_eq!(count_in_app(&conn, "org.example.none").expect("count"), 0);
    }

    #[test]
    fn candidates_come_from_the_same_window_newest_first() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let other = window("com.googlecode.iterm2", "Wortliste");
        let a = insert(&conn, 100, "eins", Some(&iterm));
        let _ = insert(&conn, 110, "anderes Fenster", Some(&other));
        let b = insert(&conn, 120, "zwei", Some(&iterm));
        let _ = insert(&conn, 130, "ohne Fenster", None);

        let found = in_window(&conn, &query(Some(iterm), 200, i64::MAX), 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(b, "zwei"), (a, "eins")]));
    }

    #[test]
    fn candidates_respect_the_age_limit_and_come_only_from_before() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let _old = insert(&conn, 100, "alt", Some(&iterm));
        let fresh = insert(&conn, 500, "frisch", Some(&iterm));
        let current = insert(&conn, 600, "jetzt", Some(&iterm));
        let _later = insert(&conn, 700, "später", Some(&iterm));
        let same_second = insert(&conn, 600, "gleiche Sekunde, danach", Some(&iterm));

        let found = in_window(&conn, &query(Some(iterm), 600, current), 400, &[]).expect("query");
        assert_eq!(found, candidates(&[(fresh, "frisch")]));
        assert!(!found.iter().any(|(id, _)| *id == same_second));
    }

    #[test]
    fn candidates_use_what_the_entry_is_now() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "das Bild ist fertig", Some(&iterm));
        conn.execute(
            "UPDATE transcription_history SET transcription_correction = 'der Build ist fertig' WHERE id = ?1",
            params![id],
        )
        .expect("correct");
        let found = in_window(&conn, &query(Some(iterm), 200, i64::MAX), 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(id, "der Build ist fertig")]));
    }

    #[test]
    fn candidates_use_the_top_version() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "das Bild ist fertig", Some(&iterm));
        conn.execute(
            "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
            params![
                r#"[{"text":"Der Build ist fertig.","steps":[{"by":"ai","at":null,"prompt_name":null}]},{"text":"Der Build ist durch.","steps":[{"by":"user","at":5,"prompt_name":null}]}]"#,
                id
            ],
        )
        .expect("store versions");
        let found = in_window(&conn, &query(Some(iterm), 200, i64::MAX), 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(id, "Der Build ist durch.")]));
    }

    // DanyWhere: an instruction spoken for an earlier dictation ("translate
    // it into Polish") must never act on a later one (sidecar
    // qa/2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.md).
    #[test]
    fn the_spoken_instruction_never_goes_along_as_context() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "Dzień dobry", Some(&iterm));
        conn.execute(
            "UPDATE transcription_history
             SET spoken_instruction = 'translate it into Polish',
                 spoken_instruction_file = 'a-instruction.opus'
             WHERE id = ?1",
            params![id],
        )
        .expect("set the instruction");

        let found = in_window(&conn, &query(Some(iterm), 200, i64::MAX), 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(id, "Dzień dobry")]));
        let sent: Vec<String> = found.into_iter().map(|(_, text)| text).collect();
        let block = build_context_block(&sent, &[], false);
        assert!(block.contains("Dzień dobry"), "{block}");
        assert!(!block.contains("Polish"), "{block}");
    }

    #[test]
    fn candidates_of_an_app_excluded_later_never_count() {
        let conn = database();
        let vault = window("com.1password.1password", "Vault");
        let _ = insert(&conn, 100, "geheim", Some(&vault));
        let found = in_window(
            &conn,
            &query(Some(vault), 200, i64::MAX),
            0,
            &default_excluded_apps(),
        )
        .expect("query");
        assert!(found.is_empty());
    }

    #[test]
    fn without_a_window_there_are_no_candidates() {
        let conn = database();
        let _ = insert(&conn, 100, "ohne Fenster", None);
        let found = in_window(&conn, &query(None, 200, i64::MAX), 0, &[]).expect("query");
        assert!(found.is_empty());
    }

    #[test]
    fn recording_the_context_stores_it_and_leaves_the_marks_to_the_request() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let a = insert(&conn, 100, "eins", Some(&iterm));
        let b = insert(&conn, 110, "zwei", Some(&iterm));
        let current = insert(&conn, 120, "drei", None);

        record_entry_context(
            &conn,
            current,
            Some(&iterm.clone().into()),
            &[replacement("Bild", "Build")],
            Some(&[a, b]),
        )
        .expect("record");

        let entry = HistoryManager::entry_with_conn(&conn, current).expect("entry");
        assert_eq!(entry.window_context.window(), Some(iterm.clone()));
        assert!(entry.window_context.context_requested);
        assert_eq!(entry.window_context.context_entry_ids, vec![a, b]);
        assert_eq!(
            entry.window_context.word_replacements,
            vec![replacement("Bild", "Build")]
        );
        assert_eq!(entry.window_context.sent_as_context_at, None);
        // The request that took them marked them as it went out, surely or
        // maybe; the entry's save doesn't make a maybe a surely.
        mark_maybe_sent_as_context(&conn, &[a], 900).expect("mark");
        record_entry_context(&conn, current, None, &[], Some(&[a, b])).expect("again");
        let sent = HistoryManager::entry_with_conn(&conn, a).expect("entry");
        assert_eq!(sent.window_context.sent_as_context_at, None);
        assert_eq!(sent.window_context.maybe_sent_as_context_at, Some(900));
    }

    #[test]
    fn entries_maybe_sent_as_context_are_marked_apart() {
        let conn = database();
        let a = insert(&conn, 100, "eins", None);
        let changed = mark_maybe_sent_as_context(&conn, &[a, 4_711], 2_000).expect("mark");
        assert_eq!(changed, vec![a]);
        mark_sent_as_context(&conn, &[a], 1_500).expect("mark");
        let entry = HistoryManager::entry_with_conn(&conn, a).expect("entry");
        assert_eq!(entry.window_context.sent_as_context_at, Some(1_500));
        assert_eq!(entry.window_context.maybe_sent_as_context_at, Some(2_000));
    }

    #[test]
    fn entries_sent_as_context_are_marked_alone() {
        let conn = database();
        let a = insert(&conn, 100, "eins", None);
        let b = insert(&conn, 110, "zwei", None);
        let changed = mark_sent_as_context(&conn, &[a, a, 4_711], 2_000).expect("mark");
        assert_eq!(changed, vec![a], "an entry once, and none that is gone");
        let sent = HistoryManager::entry_with_conn(&conn, a).expect("entry");
        assert_eq!(sent.window_context.sent_as_context_at, Some(2_000));
        let other = HistoryManager::entry_with_conn(&conn, b).expect("entry");
        assert_eq!(other.window_context.sent_as_context_at, None);
    }

    #[test]
    fn recording_without_a_window_keeps_the_stored_one() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "eins", Some(&iterm));
        record_entry_context(&conn, id, None, &[], Some(&[])).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.window_context.window(), Some(iterm));
        assert!(entry.window_context.context_entry_ids.is_empty());
        assert!(entry.window_context.context_requested);
    }

    #[test]
    fn a_dictation_without_the_context_shortcut_didnt_ask_for_context() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "eins", None);
        record_entry_context(&conn, id, Some(&iterm.clone().into()), &[], None).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.window_context.window(), Some(iterm));
        assert!(!entry.window_context.context_requested);
        assert!(entry.window_context.context_entry_ids.is_empty());
    }

    /// By hand, against a copy of a real `history.db` (never the original):
    /// `DANYWHERE_CONTEXT_DB=<copy> cargo test --lib -- --ignored real_history`
    /// (sidecar `qa/skripte/2026-11-12_2215_context-trial_check.sh`). Migrates
    /// the copy, adds three entries in a test window and checks that exactly
    /// they come back as context. Prints counts and ids only, never texts.
    #[test]
    #[ignore]
    fn real_history_migrates_and_selects_context() {
        let path = std::env::var("DANYWHERE_CONTEXT_DB").expect("DANYWHERE_CONTEXT_DB");
        let mut conn = Connection::open(&path).expect("open the copy");
        HistoryManager::apply_migrations(&mut conn).expect("migrate the copy");
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
                r.get(0)
            })
            .expect("count");
        let with_window: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transcription_history WHERE window_title IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .expect("count windows");
        let windows: i64 = conn
            .query_row(
                "SELECT COUNT(DISTINCT window_app_id || '|' || window_title) FROM transcription_history WHERE window_title IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .expect("count distinct windows");
        println!("entries: {total}, with a window: {with_window}, distinct windows: {windows}");

        let now = chrono::Utc::now().timestamp();
        let test_window = window("com.example.context-check", "Context check");
        let ids: Vec<i64> = (0..3)
            .map(|i| {
                insert(
                    &conn,
                    now - 300 + i * 60,
                    "synthetic check text",
                    Some(&test_window),
                )
            })
            .collect();
        let found = in_window(
            &conn,
            &query(Some(test_window), now, i64::MAX),
            since_timestamp(now, 60),
            &default_excluded_apps(),
        )
        .expect("query");
        let chosen = select_context(found, 5, 4000);
        let chosen_ids: Vec<i64> = chosen.iter().map(|(id, _)| *id).collect();
        println!("synthetic entries {ids:?} chosen as {chosen_ids:?}");
        assert_eq!(chosen_ids, ids);
    }

    #[test]
    fn the_history_filtered_to_a_window_shows_its_entries_newest_first() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let other = window("com.googlecode.iterm2", "Wortliste");
        let a = insert(&conn, 100, "eins", Some(&iterm));
        let _ = insert(&conn, 110, "anders", Some(&other));
        let b = insert(&conn, 120, "zwei", Some(&iterm));
        let _ = insert(&conn, 130, "ohne", None);
        let ids: Vec<i64> = entries_in_window(&conn, &iterm.app_id, &iterm.title, 10)
            .expect("query")
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, vec![b, a]);
        let limited = entries_in_window(&conn, &iterm.app_id, &iterm.title, 1).expect("query");
        assert_eq!(limited.len(), 1);
    }

    #[test]
    fn context_entries_are_fetched_oldest_first_without_missing_ones() {
        let conn = database();
        let a = insert(&conn, 100, "eins", None);
        let b = insert(&conn, 120, "zwei", None);
        let ids: Vec<i64> = entries_by_ids(&conn, &[b, 9999, a])
            .expect("query")
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, vec![a, b]);
        assert!(entries_by_ids(&conn, &[]).expect("query").is_empty());
    }

    #[test]
    fn an_app_without_a_title_is_stored_with_the_entry() {
        let conn = database();
        let id = insert(&conn, 100, "eins", None);
        record_entry_context(&conn, id, Some(&signal(None)), &[], None).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        let window = &entry.window_context;
        assert_eq!(
            window.window_app_id.as_deref(),
            Some("org.whispersystems.signal-desktop")
        );
        assert_eq!(window.window_app_name.as_deref(), Some("Signal"));
        assert_eq!(window.window_title, None);
        assert_eq!(window.window(), None, "no window for context");
    }

    #[test]
    fn entries_of_an_app_without_a_title_are_no_context() {
        let conn = database();
        let earlier = insert(&conn, 100, "eins", None);
        record_entry_context(&conn, earlier, Some(&signal(None)), &[], None).expect("record");
        // A later dictation in Signal: no window for context, so nothing.
        let later = signal(None).window();
        let found = in_window(&conn, &query(later, 200, i64::MAX), 0, &[]).expect("query");
        assert!(found.is_empty());
    }

    // DanyWhere: the same app as the place (`ContextScope::App`).

    /// The query of a dictation that ended in `app` before `before`.
    fn app_query(app: CapturedApp, before: i64, before_id: i64) -> ContextQuery {
        ContextQuery {
            before_timestamp: before,
            before_id,
            ..ContextQuery::for_new_dictation(Some(app), Vec::new())
        }
    }

    #[test]
    fn with_the_app_scope_candidates_come_from_every_window_of_the_app() {
        let conn = database();
        let release = window("com.googlecode.iterm2", "Release");
        let words = window("com.googlecode.iterm2", "Wortliste");
        let mail = window("com.apple.mail", "Release");
        let a = insert(&conn, 100, "eins", Some(&release));
        let b = insert(&conn, 110, "anderes Fenster", Some(&words));
        let _ = insert(&conn, 120, "andere App, gleicher Titel", Some(&mail));
        let _ = insert(&conn, 130, "ohne App", None);
        let c = insert(&conn, 140, "drei", Some(&release));

        let query = query(Some(release), 200, i64::MAX);
        let found = candidates_in(&conn, ContextScope::App, &query, 0, &[]).expect("query");
        assert_eq!(
            found,
            candidates(&[(c, "drei"), (b, "anderes Fenster"), (a, "eins")])
        );
        // The same query with the factory scope: its own window only.
        let found = in_window(&conn, &query, 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(c, "drei"), (a, "eins")]));
    }

    #[test]
    fn with_the_app_scope_an_app_without_a_title_gives_candidates() {
        let conn = database();
        let earlier = insert(&conn, 100, "eins", None);
        record_entry_context(&conn, earlier, Some(&signal(None)), &[], None).expect("record");
        let titled = insert(&conn, 110, "zwei", None);
        record_entry_context(
            &conn,
            titled,
            Some(&signal(Some("Notiz an mich"))),
            &[],
            None,
        )
        .expect("record");

        let later = app_query(signal(None), 200, i64::MAX);
        let found = candidates_in(&conn, ContextScope::App, &later, 0, &[]).expect("query");
        assert_eq!(found, candidates(&[(titled, "zwei"), (earlier, "eins")]));
    }

    #[test]
    fn the_app_scope_keeps_the_age_limit_and_takes_only_what_came_before() {
        let conn = database();
        let release = window("com.googlecode.iterm2", "Release");
        let words = window("com.googlecode.iterm2", "Wortliste");
        let _old = insert(&conn, 100, "alt", Some(&words));
        let fresh = insert(&conn, 500, "frisch", Some(&words));
        let current = insert(&conn, 600, "jetzt", Some(&release));
        let _later = insert(&conn, 700, "später", Some(&words));
        let _same_second = insert(&conn, 600, "gleiche Sekunde, danach", Some(&words));

        let query = query(Some(release), 600, current);
        let found = candidates_in(&conn, ContextScope::App, &query, 400, &[]).expect("query");
        assert_eq!(found, candidates(&[(fresh, "frisch")]));
    }

    #[test]
    fn the_app_scope_never_takes_an_excluded_app() {
        let conn = database();
        let vault = window("com.1password.1password", "Vault");
        let _ = insert(&conn, 100, "geheim", Some(&vault));
        let found = candidates_in(
            &conn,
            ContextScope::App,
            &query(Some(vault), 200, i64::MAX),
            0,
            &default_excluded_apps(),
        )
        .expect("query");
        assert!(found.is_empty());
    }

    #[test]
    fn an_old_database_gets_the_context_columns() {
        let conn = database();
        let id = insert(&conn, 100, "eins", None);
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.window_context, EntryWindowContext::default());
    }

    // DanyWhere: what became of an entry's context (`EntryContextOutcome`):
    // what the core asks History to say why none went along, and where the
    // entry keeps it.

    /// [`newest_in_place`] of `query` in the place `scope` gives it.
    fn newest_in(
        conn: &Connection,
        scope: ContextScope,
        query: &ContextQuery,
        excluded: &[String],
    ) -> Option<i64> {
        let place = query.place(scope).expect("a place");
        newest_in_place(conn, &place, query, excluded).expect("query")
    }

    #[test]
    fn the_newest_entry_of_a_place_is_found_however_old_it_is() {
        let conn = database();
        let release = window("com.googlecode.iterm2", "Release");
        let words = window("com.googlecode.iterm2", "Wortliste");
        let mail = window("com.apple.mail", "Release");
        let _oldest = insert(&conn, 100, "eins", Some(&release));
        let _newest_in_the_window = insert(&conn, 300, "zwei", Some(&release));
        let _another_window = insert(&conn, 400, "anderes Fenster", Some(&words));
        let _another_app = insert(&conn, 500, "andere App, gleicher Titel", Some(&mail));
        let _without_a_window = insert(&conn, 600, "ohne Fenster", None);
        // Made days later: no age limit applies here.
        let current = insert(&conn, 1_000_000, "jetzt", Some(&release));
        let query = query(Some(release), 1_000_000, current);
        assert_eq!(
            newest_in(&conn, ContextScope::Window, &query, &[]),
            Some(300)
        );
        // With the app as the place, its other window's entry is newer.
        assert_eq!(newest_in(&conn, ContextScope::App, &query, &[]), Some(400));
    }

    #[test]
    fn the_newest_entry_of_a_place_was_made_before_the_querys_bound() {
        let conn = database();
        let release = window("com.googlecode.iterm2", "Release");
        let first = insert(&conn, 500, "davor", Some(&release));
        let current = insert(&conn, 600, "jetzt", Some(&release));
        let same_second = insert(&conn, 600, "gleiche Sekunde, danach", Some(&release));
        let _later = insert(&conn, 700, "später", Some(&release));

        // Neither the entry itself, nor one of the same second after it,
        // nor a later one.
        let of_current = query(Some(release.clone()), 600, current);
        for scope in [ContextScope::Window, ContextScope::App] {
            assert_eq!(newest_in(&conn, scope, &of_current, &[]), Some(500));
        }
        // One of the same second with a smaller id came before.
        let of_the_next = query(Some(release.clone()), 600, same_second);
        assert_eq!(
            newest_in(&conn, ContextScope::Window, &of_the_next, &[]),
            Some(600)
        );
        // Nothing before the first one.
        let of_the_first = query(Some(release), 500, first);
        for scope in [ContextScope::Window, ContextScope::App] {
            assert_eq!(newest_in(&conn, scope, &of_the_first, &[]), None);
        }
    }

    #[test]
    fn the_newest_entry_of_a_place_is_none_of_an_excluded_app() {
        let conn = database();
        let vault = window("com.1password.1password", "Vault");
        let _ = insert(&conn, 100, "geheim", Some(&vault));
        let query = query(Some(vault), 200, i64::MAX);
        for scope in [ContextScope::Window, ContextScope::App] {
            assert_eq!(
                newest_in(&conn, scope, &query, &default_excluded_apps()),
                None
            );
            // Without the exclusion it is there.
            assert_eq!(newest_in(&conn, scope, &query, &[]), Some(100));
        }
    }

    #[test]
    fn an_entry_says_when_it_was_made() {
        let conn = database();
        let id = insert(&conn, 1_795_300_000, "eins", None);
        assert_eq!(made_at(&conn, id).expect("query"), Some(1_795_300_000));
        // One that is gone says nothing.
        assert_eq!(made_at(&conn, 9_999).expect("query"), None);
    }

    /// What entry `id` says became of its context.
    fn outcome_of(conn: &Connection, id: i64) -> Option<EntryContextOutcome> {
        HistoryManager::entry_with_conn(conn, id)
            .expect("entry")
            .window_context
            .context_outcome
    }

    /// The outcome column of entry `id` as stored.
    fn stored_outcome(conn: &Connection, id: i64) -> Option<String> {
        conn.query_row(
            "SELECT context_outcome FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .expect("the column")
    }

    #[test]
    fn what_became_of_the_context_is_stored_overwritten_and_cleared() {
        let conn = database();
        let iterm = window("com.googlecode.iterm2", "Release");
        let id = insert(&conn, 100, "eins", Some(&iterm));
        let other = insert(&conn, 110, "zwei", Some(&iterm));
        assert_eq!(outcome_of(&conn, id), None);

        let too_old = EntryContextOutcome::TooOld {
            scope: ContextScope::Window,
            age_minutes: 125,
            limit_minutes: 60,
        };
        assert!(record_context_outcome(&conn, id, Some(&too_old)).expect("record"));
        assert_eq!(outcome_of(&conn, id), Some(too_old.clone()));
        assert_eq!(
            stored_outcome(&conn, id).as_deref(),
            Some(r#"{"kind":"too_old","scope":"window","age_minutes":125,"limit_minutes":60}"#)
        );
        // The same again changes nothing.
        assert!(!record_context_outcome(&conn, id, Some(&too_old)).expect("record"));

        // A later post-processing overwrites it.
        let sent = EntryContextOutcome::Sent {
            scope: ContextScope::App,
            count: 2,
            oldest_at: Some(90),
        };
        assert!(record_context_outcome(&conn, id, Some(&sent)).expect("record"));
        assert_eq!(outcome_of(&conn, id), Some(sent));

        // One that looked for no context clears it.
        assert!(record_context_outcome(&conn, id, None).expect("record"));
        assert_eq!(outcome_of(&conn, id), None);
        assert_eq!(stored_outcome(&conn, id), None);
        assert!(!record_context_outcome(&conn, id, None).expect("record"));

        // Nothing else of the entry changed, and no other entry.
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.window_context.window(), Some(iterm));
        assert!(!entry.window_context.context_requested);
        assert_eq!(outcome_of(&conn, other), None);
    }

    #[test]
    fn an_outcome_this_build_cannot_read_is_none() {
        let conn = database();
        let id = insert(&conn, 100, "eins", None);
        for stored in [r#"{"kind":"from_a_newer_build"}"#, "not json", ""] {
            conn.execute(
                "UPDATE transcription_history SET context_outcome = ?1 WHERE id = ?2",
                params![stored, id],
            )
            .expect("store");
            assert_eq!(outcome_of(&conn, id), None, "{stored:?}");
        }
        // One it can read, to be sure the column is the one read.
        conn.execute(
            "UPDATE transcription_history SET context_outcome = ?1 WHERE id = ?2",
            params![r#"{"kind":"no_title"}"#, id],
        )
        .expect("store");
        assert_eq!(outcome_of(&conn, id), Some(EntryContextOutcome::NoTitle));
    }
}
