//! DanyWhere: History's search in the database (layer rework, strand W4b).
//! What matches is the core's (`history_search`); this reads the rows, one
//! by one, and asks it about each.

use std::borrow::Cow;

use anyhow::Result;
use rusqlite::{types::ValueRef, Connection, OptionalExtension, Row};

use super::history::{HistoryManager, PaginatedHistory};
use danywhere_core::history_search::{
    ran_with_instruction, result_post_processed, HistorySearchQuery, KnownProfile, ProfileFilter,
    Search, Searched, MAX_PAGE,
};
use danywhere_core::history_versions::StepProfile;

/// The text of `column`, without copying it; `None` for NULL or a text that
/// isn't UTF-8.
pub fn text_ref<'a>(row: &'a Row<'_>, column: &str) -> rusqlite::Result<Option<&'a str>> {
    Ok(match row.get_ref(column)? {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok(),
        _ => None,
    })
}

/// What `search` looks at in a row read with the entry's columns. The
/// versions' steps are read only when it filters by them.
fn searched_row<'a>(row: &'a Row<'_>, search: &Search) -> rusqlite::Result<Searched<'a>> {
    // The same versions the entry read from this row has, and its spoken
    // instruction.
    let stack = super::history_stack::stack_columns(row)?;
    let mut texts = stack.texts();
    let spoken = text_ref(row, "spoken_instruction")?;
    texts.extend(spoken.map(Cow::Borrowed));
    // DanyWhere (V5): what made the versions, for History's filters ✨ and
    // "with an instruction".
    let (post_processed, instructed) = if search.reads_steps() {
        let versions = stack.versions();
        (
            result_post_processed(&versions),
            spoken.is_some() || ran_with_instruction(&versions),
        )
    } else {
        (false, false)
    };
    Ok(Searched {
        texts,
        app_id: text_ref(row, "window_app_id")?,
        app_name: text_ref(row, "window_app_name")?,
        title: text_ref(row, "window_title")?,
        file: text_ref(row, "source_name")?,
        saved: row.get("saved")?,
        post_processed,
        instructed,
        profile: if search.reads_profile() {
            profile_of_row(row)?
        } else {
            None
        },
    })
}

/// DanyWhere: the profile column (`dictation_record_history`), whose id
/// History's choice "Profile" goes by.
const PROFILE_COLUMN: &str = crate::dictation_record_history::PROFILE_COLUMN;

/// DanyWhere: the id of the profile a row's dictation ended in, in SQL:
/// NULL where the row keeps none, or one an entry can't read
/// ([`profile_of_row`] reads the same).
fn profile_id_sql() -> String {
    format!(
        "CASE WHEN json_valid({PROFILE_COLUMN}) \
         AND json_type({PROFILE_COLUMN}, '$.id') = 'text' \
         AND json_type({PROFILE_COLUMN}, '$.name') = 'text' \
         THEN json_extract({PROFILE_COLUMN}, '$.id') END"
    )
}

/// DanyWhere: the index the choice "Profile" goes by instead of the rows:
/// the profile's id as [`profile_id_sql`] writes it, word for word, and
/// with it each entry's id, in order, so a page of one profile's entries
/// reads its rows newest first and stops once it is full. The column lies
/// behind `versions`, which holds a post-processing's whole request, so
/// reading it from a row walks every page of that request; the index has
/// it at hand. Made where it is missing, like the columns added without a
/// migration: an older build keeps it up to date without knowing it.
/// `IF NOT EXISTS` looks at the name only: whoever changes
/// [`profile_id_sql`] gives the index a new name and drops the old one, or
/// the queries no longer match it and read every row again.
pub fn create_profile_index(conn: &Connection) -> Result<()> {
    conn.execute(
        &format!(
            "CREATE INDEX IF NOT EXISTS transcription_history_by_profile \
             ON transcription_history (({}))",
            profile_id_sql()
        ),
        [],
    )?;
    Ok(())
}

/// DanyWhere: the name of the profile a row's dictation ended in, in SQL,
/// guarded as [`profile_id_sql`] is: NULL where the row keeps none, or one
/// an entry can't read, so no row's JSON is ever read unguarded.
fn profile_name_sql() -> String {
    format!(
        "CASE WHEN json_valid({PROFILE_COLUMN}) \
         AND json_type({PROFILE_COLUMN}, '$.id') = 'text' \
         AND json_type({PROFILE_COLUMN}, '$.name') = 'text' \
         THEN json_extract({PROFILE_COLUMN}, '$.name') END"
    )
}

/// DanyWhere: the id of the profile a row's dictation ended in, as its
/// entry reads it (`dictation_record_history::record_from_row`): `None`
/// where it keeps none or one that can't be read.
fn profile_of_row<'a>(row: &Row<'_>) -> rusqlite::Result<Option<Cow<'a, str>>> {
    let Some(json) = text_ref(row, PROFILE_COLUMN)? else {
        return Ok(None);
    };
    Ok(serde_json::from_str::<StepProfile>(json)
        .ok()
        .map(|profile| Cow::Owned(profile.id)))
}

/// One page of the entries `search` matches, newest first: at most `limit`
/// with an id below `cursor` (`None`: from the newest), and whether more
/// follow. Reads the rows one by one and stops at the first match past the
/// page, so a page costs as many rows as it takes to fill it.
pub fn search_entries(
    conn: &Connection,
    search: &Search,
    cursor: Option<i64>,
    limit: usize,
) -> Result<PaginatedHistory> {
    let (sql, values) = candidates(search, cursor);
    let mut statement = conn.prepare(&sql)?;
    let mut rows = statement.query(rusqlite::params_from_iter(values))?;
    let mut entries = Vec::new();
    let mut has_more = false;
    while let Some(row) = rows.next()? {
        let matched = search.matches(&searched_row(row, search)?);
        if !matched {
            continue;
        }
        if entries.len() >= limit {
            has_more = true;
            break;
        }
        entries.push(HistoryManager::map_entry_row(row)?);
    }
    // DanyWhere: each with the parts of its text, where it had text pieces.
    crate::text_piece_history::show_text_parts(conn, &mut entries);
    Ok(PaginatedHistory { entries, has_more })
}

/// How many entries `search` matches in the whole history: the rows
/// [`search_entries`] pages through, every one of them, each asked the same
/// way, without reading an entry of its own.
pub fn count_matches(conn: &Connection, search: &Search) -> Result<u32> {
    let (sql, values) = candidates(search, None);
    // DanyWhere: where the database applies every filter there is (the
    // count beside the choice "Profile" or the "same app" filter), it
    // counts the rows itself rather than hand each over.
    if search.decided_by_database() {
        let count = conn.query_row(
            &format!("SELECT COUNT(*) FROM ({sql})"),
            rusqlite::params_from_iter(values),
            |row| row.get::<_, i64>(0),
        )?;
        return Ok(u32::try_from(count).unwrap_or(u32::MAX));
    }
    let mut statement = conn.prepare(&sql)?;
    let mut rows = statement.query(rusqlite::params_from_iter(values))?;
    let mut count: u32 = 0;
    while let Some(row) = rows.next()? {
        if search.matches(&searched_row(row, search)?) {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

/// The query for the rows `search` may match, newest first, below `cursor`:
/// the filters SQLite applies itself; the rest is asked row by row.
fn candidates(search: &Search, cursor: Option<i64>) -> (String, Vec<rusqlite::types::Value>) {
    let mut conditions: Vec<&str> = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    let profile_is = format!("({}) = ?", profile_id_sql());
    let profile_none = format!("({}) IS NULL", profile_id_sql());
    let (profile_is, profile_none) = (profile_is.as_str(), profile_none.as_str());
    if let Some(cursor) = cursor {
        conditions.push("id < ?");
        values.push(cursor.into());
    }
    // The "same window" filter is exact, so SQLite applies it.
    if let Some(same) = search.same_window() {
        conditions.push("window_app_id = ? AND window_title = ?");
        values.push(same.app_id.clone().into());
        values.push(same.title.clone().into());
    }
    // DanyWhere: and so is the "same app" one.
    if let Some(app_id) = search.same_app() {
        conditions.push("window_app_id = ?");
        values.push(app_id.to_string().into());
    }
    // DanyWhere: and so are the apps chosen from the list, and those of the
    // windows chosen, whose titles are asked row by row.
    let chosen: Vec<String> = search
        .app_ids()
        .into_iter()
        .map(|ids| {
            let marks = vec!["?"; ids.len()].join(", ");
            values.extend(ids.into_iter().map(|id| id.to_string().into()));
            format!("window_app_id IN ({marks})")
        })
        .collect();
    conditions.extend(chosen.iter().map(String::as_str));
    // DanyWhere: and so is the choice "Profile".
    match search.profile() {
        Some(ProfileFilter::Profile { id }) => {
            conditions.push(profile_is);
            values.push(id.clone().into());
        }
        Some(ProfileFilter::Without) => conditions.push(profile_none),
        None => {}
    }
    // DanyWhere (V5): so is History's filter ★.
    if search.saved_only() {
        conditions.push("saved = 1");
    }
    let filter = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };
    let sql = format!(
        "SELECT {} FROM transcription_history {filter} ORDER BY id DESC",
        HistoryManager::entry_columns()
    );
    (sql, values)
}

/// DanyWhere: the profiles History's entries name, for its choice
/// "Profile": each id once, with the name its newest entry with a name
/// keeps and when its newest entry was made; newest first. The ids and
/// times come from the index and the rows' first columns; only the newest
/// row of each id is read whole, for its name, and the next only where
/// that one has none.
pub fn known_profiles(conn: &Connection) -> Result<Vec<KnownProfile>> {
    let mut ids = conn.prepare(&known_ids_sql())?;
    let mut seen: Vec<(KnownProfile, i64)> = ids
        .query_map([], |row| {
            Ok((
                KnownProfile {
                    id: row.get(0)?,
                    name: String::new(),
                    last_at: row.get(2)?,
                },
                row.get::<_, i64>(1)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut names = conn.prepare(&known_name_sql())?;
    for (known, _) in &mut seen {
        // The name of its newest entry that has one.
        known.name = names
            .query_row([&known.id], |row| row.get::<_, String>(0))
            .optional()?
            .unwrap_or_default();
    }
    seen.sort_by_key(|(known, newest)| std::cmp::Reverse((known.last_at, *newest)));
    Ok(seen.into_iter().map(|(known, _)| known).collect())
}

/// DanyWhere: [`known_profiles`]' query of each profile's id with its
/// newest entry's id and time.
fn known_ids_sql() -> String {
    format!(
        "SELECT pid, MAX(id), MAX(timestamp) FROM ( \
             SELECT {} AS pid, id, timestamp FROM transcription_history \
         ) WHERE pid IS NOT NULL GROUP BY pid",
        profile_id_sql()
    )
}

/// DanyWhere: [`known_profiles`]' query of the name of a profile's newest
/// entry with one (`?1`: the profile's id).
fn known_name_sql() -> String {
    format!(
        "SELECT name FROM ( \
             SELECT {} AS pid, {} AS name, id FROM transcription_history \
         ) WHERE pid = ?1 AND trim(name) <> '' ORDER BY id DESC LIMIT 1",
        profile_id_sql(),
        profile_name_sql()
    )
}

/// Whether the entry `id` matches `search`, for an entry that changed while
/// History shows a search.
pub fn entry_matches(conn: &Connection, id: i64, search: &Search) -> Result<bool> {
    let entry = HistoryManager::entry_with_conn(conn, id)?;
    Ok(search.matches_entry(&entry))
}

/// One page of History's entries that match `query`, newest first, older
/// than the entry `cursor` (`None`: from the newest), at most `limit` (1 to
/// 100). Reads the database: run it off the async threads. Errors:
/// `invalid_text_pattern`, `invalid_app_pattern` or `invalid_title_pattern`
/// when that field's regular expression doesn't compile, or the database's
/// message.
pub fn search_page(
    history: &HistoryManager,
    query: &HistorySearchQuery,
    cursor: Option<i64>,
    limit: usize,
) -> std::result::Result<PaginatedHistory, String> {
    let search = Search::new(query).map_err(|field| field.code().to_string())?;
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    search_entries(&conn, &search, cursor, limit.clamp(1, MAX_PAGE)).map_err(|e| e.to_string())
}

/// How many of History's entries match `query`, all of them, not a page:
/// the number History's search shows. Reads every row the query's filters
/// leave: run it off the async threads, beside the first page rather than
/// before it. Errors as for [`search_page`].
pub fn search_count(
    history: &HistoryManager,
    query: &HistorySearchQuery,
) -> std::result::Result<u32, String> {
    let search = Search::new(query).map_err(|field| field.code().to_string())?;
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    count_matches(&conn, &search).map_err(|e| e.to_string())
}

/// DanyWhere: the profiles History's entries name ([`known_profiles`]),
/// for its choice "Profile". Reads the database: run it off the async
/// threads. Errors: the database's message.
pub fn history_profiles(
    history: &HistoryManager,
) -> std::result::Result<Vec<KnownProfile>, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    known_profiles(&conn).map_err(|e| e.to_string())
}

/// Whether the entry `id` matches `query`. Errors as for [`search_page`].
pub fn entry_matches_query(
    history: &HistoryManager,
    id: i64,
    query: &HistorySearchQuery,
) -> std::result::Result<bool, String> {
    let search = Search::new(query).map_err(|field| field.code().to_string())?;
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    entry_matches(&conn, id, &search).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::history_search::tests::*;
    use danywhere_core::history_search::*;
    use rusqlite::params;

    // ---- The database ---------------------------------------------------

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn
    }

    fn insert(conn: &Connection, text: &str, window: Option<(&str, &str, &str)>) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                window_app_id, window_app_name, window_title
            ) VALUES ('a.opus', 1, 0, 't', ?1, ?2, ?3, ?4)",
            params![
                text,
                window.map(|w| w.0),
                window.map(|w| w.1),
                window.map(|w| w.2)
            ],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    fn compiled(query: &HistorySearchQuery) -> Search {
        Search::new(query).expect("query compiles")
    }

    /// A transcribed file's entry, as `save_file_entry` makes it: no window,
    /// the file's name in `source_name`.
    fn insert_file(conn: &Connection, text: &str, source_name: &str) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text, source_name
            ) VALUES ('handy-file-1.opus', 1, 0, 't', ?1, ?2)",
            params![text, source_name],
        )
        .expect("insert file entry");
        conn.last_insert_rowid()
    }

    #[test]
    fn a_search_finds_transcribed_files_by_their_name() {
        let conn = database();
        let interview = insert_file(&conn, "questions and answers", "Interview.m4a");
        insert_file(&conn, "a lecture", "Lecture.mp3");
        let dictation = insert(
            &conn,
            "dictated about the interview",
            Some(("com.apple.Notes", "Notes", "Interview prep")),
        );
        let by_name = compiled(&title_query("interview"));
        let page = search_entries(&conn, &by_name, None, 30).expect("search");
        let ids: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![dictation, interview]);

        let by_regex = compiled(&HistorySearchQuery {
            regex: true,
            ..title_query(r"\.m4a$")
        });
        let page = search_entries(&conn, &by_regex, None, 30).expect("search");
        let ids: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![interview]);
        assert!(entry_matches(&conn, interview, &by_regex).expect("check"));
        assert!(!entry_matches(&conn, dictation, &by_regex).expect("check"));
    }

    #[test]
    fn a_search_pages_through_the_matches_of_the_whole_history() {
        let conn = database();
        let mut expected = Vec::new();
        for i in 0..250 {
            let id = if i % 7 == 0 {
                insert(&conn, &format!("entry {i} with the Needle"), None)
            } else {
                insert(&conn, &format!("entry {i}"), None)
            };
            if i % 7 == 0 {
                expected.push(id);
            }
        }
        expected.reverse();
        let search = compiled(&query("needle"));

        let mut found = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            let page = search_entries(&conn, &search, cursor, 10).expect("search");
            pages += 1;
            assert!(page.entries.len() <= 10);
            found.extend(page.entries.iter().map(|e| e.id));
            if !page.has_more {
                break;
            }
            assert_eq!(page.entries.len(), 10, "a page with more after it is full");
            cursor = page.entries.last().map(|e| e.id);
        }
        assert_eq!(found, expected);
        assert_eq!(pages, 4);
    }

    /// The count is of the whole history, past every page, and the same as
    /// the entries the pages find: by text, with a filter by app, by the
    /// filters ★ and none at all.
    #[test]
    fn a_search_counts_every_match_of_the_whole_history() {
        let conn = database();
        let mut mail_needles = 0;
        for i in 0..250 {
            let window = if i % 3 == 0 {
                Some(("com.apple.mail", "Mail", "Inbox"))
            } else {
                Some(("com.tinyspeck.slackmacgap", "Slack", "#general"))
            };
            let text = if i % 7 == 0 {
                format!("entry {i} with the Needle")
            } else {
                format!("entry {i}")
            };
            let id = insert(&conn, &text, window);
            if i % 5 == 0 {
                set(&conn, id, "saved", "1");
            }
            if i % 7 == 0 && i % 3 == 0 {
                mail_needles += 1;
            }
        }
        let paged = |search: &Search| {
            let mut count = 0;
            let mut cursor = None;
            loop {
                let page = search_entries(&conn, search, cursor, 30).expect("search");
                count += page.entries.len() as u32;
                if !page.has_more {
                    return count;
                }
                cursor = page.entries.last().map(|e| e.id);
            }
        };
        let needle = compiled(&query("needle"));
        assert_eq!(count_matches(&conn, &needle).expect("count"), 36);
        assert_eq!(paged(&needle), 36);

        let in_mail = compiled(&HistorySearchQuery {
            same_app: Some("com.apple.mail".to_string()),
            ..query("needle")
        });
        assert_eq!(count_matches(&conn, &in_mail).expect("count"), mail_needles);
        assert_eq!(paged(&in_mail), mail_needles);

        let mail_only = compiled(&HistorySearchQuery {
            same_app: Some("com.apple.mail".to_string()),
            ..query("")
        });
        assert_eq!(count_matches(&conn, &mail_only).expect("count"), 84);
        assert_eq!(paged(&mail_only), 84);

        let saved = compiled(&only(true, false, false));
        assert_eq!(count_matches(&conn, &saved).expect("count"), 50);
        assert_eq!(paged(&saved), 50);

        let none = compiled(&query("haystack"));
        assert_eq!(count_matches(&conn, &none).expect("count"), 0);
    }

    #[test]
    fn a_search_without_matches_finds_nothing_more() {
        let conn = database();
        for i in 0..50 {
            insert(&conn, &format!("entry {i}"), None);
        }
        let page = search_entries(&conn, &compiled(&query("missing")), None, 30).expect("search");
        assert!(page.entries.is_empty());
        assert!(!page.has_more);
    }

    #[test]
    fn a_search_stays_in_the_same_window() {
        let conn = database();
        let safari = Some(("com.apple.Safari", "Safari", "CI"));
        let other = Some(("com.apple.Safari", "Safari", "Mail"));
        let a = insert(&conn, "build one", safari);
        insert(&conn, "build two", other);
        insert(&conn, "nothing", safari);
        let b = insert(&conn, "build three", safari);
        let q = HistorySearchQuery {
            same_window: Some(SameWindow {
                app_id: "com.apple.Safari".to_string(),
                title: "CI".to_string(),
            }),
            ..query("build")
        };
        let page = search_entries(&conn, &compiled(&q), None, 30).expect("search");
        let ids: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![b, a]);
    }

    // DanyWhere: the "same app" filter, which the database applies as it
    // applies the "same window" one.
    #[test]
    fn a_search_stays_in_the_same_app() {
        let conn = database();
        let a = insert(
            &conn,
            "build one",
            Some(("com.apple.Safari", "Safari", "CI")),
        );
        let b = insert(
            &conn,
            "build two",
            Some(("com.apple.Safari", "Safari", "Mail")),
        );
        insert(&conn, "build three", Some(("com.apple.mail", "Mail", "CI")));
        insert(&conn, "build four", None);
        // A window without a title of its own.
        let untitled = insert(&conn, "build five", None);
        conn.execute(
            "UPDATE transcription_history SET window_app_id = 'com.apple.Safari',
                 window_app_name = 'Safari' WHERE id = ?1",
            params![untitled],
        )
        .expect("set the app alone");
        insert(&conn, "nothing", Some(("com.apple.Safari", "Safari", "CI")));

        let same = HistorySearchQuery {
            text: "build".to_string(),
            ..same_app_query("com.apple.Safari")
        };
        let search = compiled(&same);
        let page = search_entries(&conn, &search, None, 30).expect("search");
        let ids: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![untitled, b, a]);
        for id in [a, b, untitled] {
            assert!(entry_matches(&conn, id, &search).expect("check"));
        }
    }

    #[test]
    fn a_search_by_app_and_title_reads_the_whole_history() {
        let conn = database();
        let ci = insert(
            &conn,
            "one",
            Some(("com.apple.Safari", "Safari", "CI – runs")),
        );
        insert(&conn, "two", Some(("com.apple.Safari", "Safari", "Mail")));
        insert(
            &conn,
            "three",
            Some(("com.apple.mail", "Mail", "CI – runs")),
        );
        let file = insert_file(&conn, "four", "CI notes.m4a");

        let ids = |query: HistorySearchQuery| -> Vec<i64> {
            let page = search_entries(&conn, &compiled(&query), None, 30).expect("search");
            page.entries.iter().map(|e| e.id).collect()
        };
        let both = HistorySearchQuery {
            title: "ci".to_string(),
            ..app_query("safari")
        };
        assert_eq!(ids(both), vec![ci]);
        // The title alone also finds a transcribed file by its name; the app
        // alone never does.
        assert_eq!(ids(title_query("ci")).first(), Some(&file));
        assert_eq!(ids(title_query("ci")).len(), 3);
        assert_eq!(ids(app_query("safari")).len(), 2);
    }

    fn set(conn: &Connection, id: i64, column: &str, value: &str) {
        conn.execute(
            &format!("UPDATE transcription_history SET {column} = ?1 WHERE id = ?2"),
            params![value, id],
        )
        .expect("set column");
    }

    /// The ids `text` finds, newest first, checked against `entry_matches`.
    fn found(conn: &Connection, text: &str, ids: &[i64]) -> Vec<i64> {
        let search = compiled(&query(text));
        let page = search_entries(conn, &search, None, 30).expect("search");
        let found: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        for id in ids {
            assert_eq!(
                entry_matches(conn, *id, &search).expect("check"),
                found.contains(id),
                "entry {id} for {text:?}"
            );
        }
        found
    }

    // DanyWhere: the spoken instruction is text of the entry too (F6).
    #[test]
    fn a_search_finds_the_text_of_the_spoken_instruction() {
        let conn = database();
        let id = insert(&conn, "Dzień dobry", None);
        let other = insert(&conn, "hay", None);
        set(&conn, id, "spoken_instruction", "translate it into Polish");
        let ids = [id, other];
        assert_eq!(found(&conn, "polish", &ids), vec![id]);
        assert_eq!(found(&conn, "dzień", &ids), vec![id]);
        assert!(found(&conn, "formal", &ids).is_empty());
    }

    #[test]
    fn an_entry_matches_by_its_spoken_instruction() {
        use danywhere_core::history_versions::{test_entry, HistoryVersion};
        let mut entry = test_entry(vec![HistoryVersion::transcription("Dzień dobry")]);
        entry.spoken_instruction = Some("translate it into Polish".into());
        assert!(compiled(&query("polish")).matches_entry(&entry));
        entry.spoken_instruction = None;
        assert!(!compiled(&query("polish")).matches_entry(&entry));
    }

    #[test]
    fn a_search_finds_every_version_of_a_stored_stack() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        let other = insert(&conn, "hay", None);
        set(
            &conn,
            id,
            "versions",
            r#"[{"text":"Clean words.","steps":[{"by":"ai","at":1,"prompt_name":null}]},{"text":"Clean words, mine.","steps":[{"by":"user","at":2,"prompt_name":null}]}]"#,
        );
        let ids = [id, other];
        assert_eq!(found(&conn, "raw", &ids), vec![id]);
        assert_eq!(found(&conn, "clean words.", &ids), vec![id]);
        assert_eq!(found(&conn, "mine", &ids), vec![id]);
        assert_eq!(found(&conn, "hay", &ids), vec![other]);
    }

    #[test]
    fn a_search_finds_the_versions_derived_from_the_columns_of_before() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        set(&conn, id, "post_processed_text", "Clean words.");
        set(&conn, id, "post_processed_correction", "Clean words, mine.");
        assert_eq!(found(&conn, "clean words.", &[id]), vec![id]);
        assert_eq!(found(&conn, "mine", &[id]), vec![id]);
    }

    #[test]
    fn a_correction_left_out_of_the_stack_is_not_found() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        set(&conn, id, "post_processed_text", "Clean words.");
        set(&conn, id, "transcription_correction", "corrected after it");
        assert_eq!(found(&conn, "corrected", &[id]), Vec::<i64>::new());
        assert_eq!(found(&conn, "clean", &[id]), vec![id]);
    }

    #[test]
    fn once_stored_the_corrections_of_before_are_not_found() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        set(&conn, id, "transcription_correction", "old correction");
        set(&conn, id, "versions", "[]");
        assert_eq!(found(&conn, "old correction", &[id]), Vec::<i64>::new());
        assert_eq!(found(&conn, "raw", &[id]), vec![id]);
    }

    #[test]
    fn a_deleted_version_is_not_found_any_more() {
        use crate::history_stack::{delete_version_with_conn, store_post_processing_with_conn};
        use danywhere_core::history_versions::{PostProcessTarget, PostProcessed};
        let conn = database();
        let id = insert(&conn, "raw words", None);
        store_post_processing_with_conn(
            &conn,
            id,
            PostProcessTarget::OnTop,
            PostProcessed {
                text: "Clean words.".into(),
                ..Default::default()
            },
            1,
        )
        .expect("post-process");
        assert_eq!(found(&conn, "raw", &[id]), vec![id]);

        delete_version_with_conn(&conn, id, 0, None).expect("delete the transcription");

        assert_eq!(found(&conn, "raw", &[id]), Vec::<i64>::new());
        assert_eq!(found(&conn, "clean", &[id]), vec![id]);
    }

    #[test]
    fn a_whole_stack_is_searched_without_the_transcription_column() {
        let conn = database();
        let id = insert(&conn, "stale words", None);
        set(
            &conn,
            id,
            "versions",
            r#"{"stack":[{"text":"Clean words.","steps":[{"by":"ai","at":1,"prompt_name":null}]}]}"#,
        );
        assert_eq!(found(&conn, "stale", &[id]), Vec::<i64>::new());
        assert_eq!(found(&conn, "clean", &[id]), vec![id]);
    }

    #[test]
    fn a_changed_entry_is_checked_against_the_search() {
        let conn = database();
        let yes = insert(&conn, "the needle", Some(("m", "Mail", "Inbox")));
        let no = insert(&conn, "hay", Some(("m", "Mail", "Inbox")));
        let search = compiled(&query("needle"));
        assert!(entry_matches(&conn, yes, &search).expect("check"));
        assert!(!entry_matches(&conn, no, &search).expect("check"));
        assert!(entry_matches(&conn, 999, &search).is_err());
    }

    /// How long a search takes that reads every row: 20,000 entries of
    /// about 600 characters each, with a post-processed text. Run with
    /// `cargo test --lib history_search -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_of_a_search_through_a_large_history() {
        let conn = database();
        let words =
            "und dann habe ich gesagt dass wir das morgen machen können wenn der Build durchläuft ";
        let long = words.repeat(7);
        conn.execute_batch("BEGIN").unwrap();
        for i in 0..20_000 {
            conn.execute(
                "INSERT INTO transcription_history (
                    file_name, timestamp, saved, title, transcription_text,
                    post_processed_text, window_app_id, window_app_name, window_title
                ) VALUES ('a.opus', 1, 0, 't', ?1, ?2, 'com.apple.Safari', 'Safari', ?3)",
                params![
                    format!("{i} {long}"),
                    format!("{i} {long}."),
                    format!("Tab {i}")
                ],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
        for (name, q) in [
            ("substring, no match", query("zzzz")),
            (
                "whole word, no match",
                HistorySearchQuery {
                    whole_word: true,
                    ..query("Buil")
                },
            ),
            (
                "regex, no match",
                HistorySearchQuery {
                    regex: true,
                    ..query(r"\bBuild\s+\d{4}")
                },
            ),
            ("app, no match", app_query("chrome")),
            ("substring, page of 30", query("build")),
        ] {
            let search = compiled(&q);
            let start = std::time::Instant::now();
            let page = search_entries(&conn, &search, None, 30).unwrap();
            println!(
                "{name}: {} found in {:?}",
                page.entries.len(),
                start.elapsed()
            );
        }
    }

    // ---- DanyWhere (V5): History's filters ★, ✨ and "with an instruction"

    /// The ids `query` finds, newest first, checked against `entry_matches`.
    fn filtered(conn: &Connection, query: HistorySearchQuery, ids: &[i64]) -> Vec<i64> {
        let search = compiled(&query);
        let page = search_entries(conn, &search, None, 30).expect("search");
        let found: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        for id in ids {
            assert_eq!(
                entry_matches(conn, *id, &search).expect("check"),
                found.contains(id),
                "entry {id} for {query:?}"
            );
        }
        found
    }

    fn only(saved: bool, post_processed: bool, with_instruction: bool) -> HistorySearchQuery {
        HistorySearchQuery {
            saved,
            post_processed,
            with_instruction,
            ..Default::default()
        }
    }

    /// Six entries, oldest first: plain; kept; post-processed in the columns
    /// of before; post-processed, then the transcription moved back on top;
    /// post-processed with a typed instruction; with a spoken instruction.
    fn filter_history(conn: &Connection) -> [i64; 6] {
        let plain = insert(conn, "plain words", None);
        let kept = insert(conn, "kept words", None);
        conn.execute(
            "UPDATE transcription_history SET saved = 1 WHERE id = ?1",
            params![kept],
        )
        .expect("keep");
        let derived = insert(conn, "raw words", None);
        set(conn, derived, "post_processed_text", "Clean words.");
        let moved_back = insert(conn, "stale words", None);
        set(
            conn,
            moved_back,
            "versions",
            r#"{"stack":[{"text":"Clean words.","steps":[{"by":"ai","at":1,"prompt_name":null}]},{"text":"raw words","steps":[{"by":"transcription","at":0,"prompt_name":null}]}]}"#,
        );
        let typed = insert(conn, "raw words", None);
        set(
            conn,
            typed,
            "versions",
            r#"[{"text":"Formal words.","steps":[{"by":"ai","at":1,"prompt_name":null,"instruction":"make it formal"}]}]"#,
        );
        let spoken = insert(conn, "Dzień dobry", None);
        set(
            conn,
            spoken,
            "spoken_instruction",
            "translate it into Polish",
        );
        [plain, kept, derived, moved_back, typed, spoken]
    }

    #[test]
    fn each_filter_searches_the_whole_history() {
        let conn = database();
        let ids = filter_history(&conn);
        let [plain, kept, derived, moved_back, typed, spoken] = ids;
        assert_eq!(filtered(&conn, only(true, false, false), &ids), vec![kept]);
        assert_eq!(
            filtered(&conn, only(false, true, false), &ids),
            vec![typed, derived]
        );
        assert_eq!(
            filtered(&conn, only(false, false, true), &ids),
            vec![spoken, typed]
        );
        assert_eq!(filtered(&conn, only(false, true, true), &ids), vec![typed]);
        assert_eq!(
            filtered(&conn, only(false, false, false), &ids),
            vec![spoken, typed, moved_back, derived, kept, plain]
        );
    }

    #[test]
    fn the_filters_combine_with_the_text_and_page_through_the_matches() {
        let conn = database();
        let ids = filter_history(&conn);
        let [_, _, derived, _, typed, _] = ids;
        let processed_raw = HistorySearchQuery {
            post_processed: true,
            ..query("raw words")
        };
        assert_eq!(filtered(&conn, processed_raw, &ids), vec![typed, derived]);
        let kept_raw = HistorySearchQuery {
            saved: true,
            ..query("raw words")
        };
        assert!(filtered(&conn, kept_raw, &ids).is_empty());

        let search = compiled(&only(false, true, false));
        let first = search_entries(&conn, &search, None, 1).expect("page 1");
        assert_eq!(
            first.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![typed]
        );
        assert!(first.has_more);
        let second = search_entries(&conn, &search, Some(typed), 1).expect("page 2");
        assert_eq!(
            second.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![derived]
        );
        let third = search_entries(&conn, &search, Some(derived), 1).expect("page 3");
        assert!(third.entries.is_empty());
        assert!(!third.has_more);
    }

    // ---- DanyWhere: History's choice "Profile" ---------------------------

    const WORK: &str = "profile_1795300000001";
    const MAIL: &str = "profile_1795300000002";
    const MAIL_AGAIN: &str = "profile_1795300000003";
    const OTHER_WORK: &str = "profile_1795300000004";

    /// Keeps on entry `id` that its dictation ended in profile `id_of` named
    /// `name`, as `record_entry_made` stores it.
    fn ended_in(conn: &Connection, id: i64, profile_id: &str, name: &str) {
        use danywhere_core::dictation_record::DictationRecord;
        use danywhere_core::history_versions::StepProfile;
        crate::dictation_record_history::record_entry_made(
            conn,
            id,
            &DictationRecord {
                profile: Some(StepProfile {
                    id: profile_id.to_string(),
                    name: name.to_string(),
                }),
                ..Default::default()
            },
        )
        .expect("record the profile");
    }

    fn profile(id: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            profile: Some(ProfileFilter::Profile { id: id.to_string() }),
            ..Default::default()
        }
    }

    fn without_profile() -> HistorySearchQuery {
        HistorySearchQuery {
            profile: Some(ProfileFilter::Without),
            ..Default::default()
        }
    }

    /// One entry of each row of the design's table, oldest first: from
    /// before entries kept a profile; a transcribed file; a profile deleted
    /// since ("Mail"); one renamed since ("Work", dictated as "Job"); the
    /// deleted "Mail" read in again from a file, with a new id; one
    /// dictated in "Work" and post-processed again in "Mail (read in)"; the
    /// defaults.
    struct Table {
        old: i64,
        file: i64,
        deleted: i64,
        renamed: i64,
        read_in: i64,
        post_processed: i64,
        defaults: i64,
    }

    fn profile_history(conn: &Connection) -> Table {
        let old = insert(
            conn,
            "from before",
            Some(("com.apple.mail", "Mail", "Inbox")),
        );
        let file = insert_file(conn, "a lecture", "Lecture.mp3");
        let deleted = insert(conn, "dear Anna", Some(("com.apple.mail", "Mail", "Inbox")));
        ended_in(conn, deleted, MAIL, "Mail");
        let renamed = insert(
            conn,
            "the build",
            Some(("com.apple.Safari", "Safari", "CI")),
        );
        ended_in(conn, renamed, WORK, "Job");
        let read_in = insert(conn, "dear Ben", Some(("com.apple.mail", "Mail", "Inbox")));
        ended_in(conn, read_in, MAIL_AGAIN, "Mail");
        let post_processed = insert(
            conn,
            "the release",
            Some(("com.apple.mail", "Mail", "Inbox")),
        );
        ended_in(conn, post_processed, WORK, "Work");
        set(
            conn,
            post_processed,
            "versions",
            &format!(
                r#"[{{"text":"The release.","steps":[{{"by":"ai","at":1,"prompt_name":null,"profile":{{"id":"{MAIL_AGAIN}","name":"Mail"}}}}]}}]"#
            ),
        );
        let defaults = insert(conn, "a note", Some(("com.apple.Notes", "Notes", "Ideas")));
        ended_in(conn, defaults, DEFAULT_PROFILE_ID, "");
        Table {
            old,
            file,
            deleted,
            renamed,
            read_in,
            post_processed,
            defaults,
        }
    }

    fn all_of(table: &Table) -> [i64; 7] {
        [
            table.old,
            table.file,
            table.deleted,
            table.renamed,
            table.read_in,
            table.post_processed,
            table.defaults,
        ]
    }

    use danywhere_core::profiles::DEFAULT_PROFILE_ID;

    #[test]
    fn each_kind_of_entry_stands_under_the_profile_its_dictation_ended_in() {
        let conn = database();
        let table = profile_history(&conn);
        let ids = all_of(&table);
        // Old entries and a file's: only under "No profile".
        assert_eq!(
            filtered(&conn, without_profile(), &ids),
            vec![table.file, table.old]
        );
        // A deleted profile: by its id, as History knows it.
        assert_eq!(filtered(&conn, profile(MAIL), &ids), vec![table.deleted]);
        // Renamed: the id finds the entry it made under its old name, and a
        // post-processing in another profile leaves the entry where its
        // dictation stands.
        assert_eq!(
            filtered(&conn, profile(WORK), &ids),
            vec![table.post_processed, table.renamed]
        );
        // Read in again: a new id, only what was dictated since.
        assert_eq!(
            filtered(&conn, profile(MAIL_AGAIN), &ids),
            vec![table.read_in]
        );
        // The defaults by their id.
        assert_eq!(
            filtered(&conn, profile(DEFAULT_PROFILE_ID), &ids),
            vec![table.defaults]
        );
        // A profile no entry names finds nothing.
        assert!(filtered(&conn, profile("profile_1795300000009"), &ids).is_empty());
        // Without the choice, everything.
        assert_eq!(
            filtered(&conn, HistorySearchQuery::default(), &ids).len(),
            7
        );
    }

    #[test]
    fn the_profile_combines_with_the_app_the_text_and_the_switches() {
        let conn = database();
        let table = profile_history(&conn);
        let ids = all_of(&table);
        let in_mail = HistorySearchQuery {
            same_app: Some("com.apple.mail".to_string()),
            ..profile(WORK)
        };
        assert_eq!(filtered(&conn, in_mail, &ids), vec![table.post_processed]);
        let app_field = HistorySearchQuery {
            app: "safari".to_string(),
            ..profile(WORK)
        };
        assert_eq!(filtered(&conn, app_field, &ids), vec![table.renamed]);
        let by_text = HistorySearchQuery {
            text: "build".to_string(),
            ..profile(WORK)
        };
        assert_eq!(filtered(&conn, by_text, &ids), vec![table.renamed]);
        let text_elsewhere = HistorySearchQuery {
            text: "dear".to_string(),
            ..profile(WORK)
        };
        assert!(filtered(&conn, text_elsewhere, &ids).is_empty());
        let processed = HistorySearchQuery {
            post_processed: true,
            ..profile(WORK)
        };
        assert_eq!(filtered(&conn, processed, &ids), vec![table.post_processed]);
        set(&conn, table.renamed, "saved", "1");
        set(&conn, table.deleted, "saved", "1");
        let kept = HistorySearchQuery {
            saved: true,
            ..profile(WORK)
        };
        assert_eq!(filtered(&conn, kept, &ids), vec![table.renamed]);
        set(&conn, table.old, "spoken_instruction", "make it short");
        let instructed = HistorySearchQuery {
            with_instruction: true,
            ..without_profile()
        };
        assert_eq!(filtered(&conn, instructed, &ids), vec![table.old]);
        let file_by_title = HistorySearchQuery {
            title: "lecture".to_string(),
            ..without_profile()
        };
        assert_eq!(filtered(&conn, file_by_title, &ids), vec![table.file]);
    }

    #[test]
    fn two_profiles_of_the_same_name_keep_their_own_entries() {
        let conn = database();
        let first = insert(&conn, "one", None);
        ended_in(&conn, first, WORK, "Work");
        let second = insert(&conn, "two", None);
        ended_in(&conn, second, OTHER_WORK, "Work");
        let ids = [first, second];
        assert_eq!(filtered(&conn, profile(WORK), &ids), vec![first]);
        assert_eq!(filtered(&conn, profile(OTHER_WORK), &ids), vec![second]);
        let known = known_profiles(&conn).expect("known");
        let named: Vec<(&str, &str)> = known
            .iter()
            .map(|p| (p.id.as_str(), p.name.as_str()))
            .collect();
        assert_eq!(named, vec![(OTHER_WORK, "Work"), (WORK, "Work")]);
    }

    #[test]
    fn a_new_dictation_joins_the_profile_shown() {
        let conn = database();
        let table = profile_history(&conn);
        let search = compiled(&profile(WORK));
        let new = insert(&conn, "the next build", None);
        ended_in(&conn, new, WORK, "Work");
        let other = insert(&conn, "dear Clara", None);
        ended_in(&conn, other, MAIL_AGAIN, "Mail");
        assert!(entry_matches(&conn, new, &search).expect("check"));
        assert!(!entry_matches(&conn, other, &search).expect("check"));
        assert!(!entry_matches(&conn, table.old, &search).expect("check"));
        assert!(entry_matches(&conn, table.old, &compiled(&without_profile())).expect("check"));
        let page = search_entries(&conn, &search, None, 30).expect("search");
        let ids: Vec<i64> = page.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![new, table.post_processed, table.renamed]);
    }

    #[test]
    fn a_profile_deleted_while_it_is_shown_keeps_its_entries() {
        // Deleting a profile changes the settings only; History keeps the
        // entries, and the filter by its id still finds them.
        let conn = database();
        let table = profile_history(&conn);
        let before = filtered(&conn, profile(WORK), &all_of(&table));
        assert_eq!(before.len(), 2);
        let known = known_profiles(&conn).expect("known");
        assert!(known.iter().any(|p| p.id == WORK && p.name == "Work"));
        assert_eq!(filtered(&conn, profile(WORK), &all_of(&table)), before);
    }

    #[test]
    fn history_knows_each_profile_once_by_its_newest_name() {
        let conn = database();
        let table = profile_history(&conn);
        conn.execute("UPDATE transcription_history SET timestamp = id * 10", [])
            .expect("times");
        let known = known_profiles(&conn).expect("known");
        let listed: Vec<(&str, &str, i64)> = known
            .iter()
            .map(|p| (p.id.as_str(), p.name.as_str(), p.last_at))
            .collect();
        assert_eq!(
            listed,
            vec![
                (DEFAULT_PROFILE_ID, "", table.defaults * 10),
                (WORK, "Work", table.post_processed * 10),
                (MAIL_AGAIN, "Mail", table.read_in * 10),
                (MAIL, "Mail", table.deleted * 10),
            ]
        );
        // A newer entry without a name (its profile was gone when it
        // ended) keeps the name an older one knew.
        let nameless = insert(&conn, "late", None);
        set(&conn, nameless, "timestamp", "100000");
        ended_in(&conn, nameless, MAIL, "");
        let known = known_profiles(&conn).expect("known");
        let mail = known.iter().find(|p| p.id == MAIL).expect("mail");
        assert_eq!(mail.name, "Mail");
        assert_eq!(known.first().map(|p| p.id.as_str()), Some(MAIL));
    }

    #[test]
    fn an_unreadable_profile_counts_as_none() {
        let conn = database();
        let broken = insert(&conn, "broken", None);
        set(&conn, broken, "dictation_profile", "{not json");
        let no_id = insert(&conn, "no id", None);
        set(&conn, no_id, "dictation_profile", r#"{"name":"Work"}"#);
        let fine = insert(&conn, "fine", None);
        ended_in(&conn, fine, WORK, "Work");
        let ids = [broken, no_id, fine];
        assert_eq!(
            filtered(&conn, without_profile(), &ids),
            vec![no_id, broken]
        );
        assert_eq!(filtered(&conn, profile(WORK), &ids), vec![fine]);
        let known = known_profiles(&conn).expect("known");
        assert_eq!(known.len(), 1);
    }

    #[test]
    fn the_profile_counts_every_match_of_the_whole_history() {
        let conn = database();
        let mut work = 0;
        let mut work_mail = 0;
        for i in 0..250 {
            let window = if i % 3 == 0 {
                Some(("com.apple.mail", "Mail", "Inbox"))
            } else {
                Some(("com.apple.Safari", "Safari", "CI"))
            };
            let id = insert(&conn, &format!("entry {i}"), window);
            if i % 4 == 0 {
                ended_in(&conn, id, WORK, "Work");
                work += 1;
                if i % 3 == 0 {
                    work_mail += 1;
                }
            } else if i % 4 == 1 {
                ended_in(&conn, id, MAIL, "Mail");
            }
        }
        assert_eq!(
            count_matches(&conn, &compiled(&profile(WORK))).expect("count"),
            work
        );
        assert_eq!(
            count_matches(&conn, &compiled(&without_profile())).expect("count"),
            124
        );
        let in_mail = HistorySearchQuery {
            same_app: Some("com.apple.mail".to_string()),
            ..profile(WORK)
        };
        assert_eq!(
            count_matches(&conn, &compiled(&in_mail)).expect("count"),
            work_mail
        );
        let mut paged = 0;
        let mut cursor = None;
        loop {
            let page = search_entries(&conn, &compiled(&profile(WORK)), cursor, 30).expect("page");
            paged += page.entries.len() as u32;
            if !page.has_more {
                break;
            }
            cursor = page.entries.last().map(|e| e.id);
        }
        assert_eq!(paged, work);
    }

    /// The plan SQLite makes for `sql`, one line per step.
    fn plan_of(conn: &Connection, sql: &str, values: Vec<rusqlite::types::Value>) -> String {
        let mut statement = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("plan");
        let rows = statement
            .query_map(rusqlite::params_from_iter(values), |row| {
                row.get::<_, String>(3)
            })
            .expect("plan rows");
        rows.map(|row| row.expect("plan row"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_choice_reads_the_profile_index_not_the_rows() {
        // An entry's profile lies behind `versions`, which can hold tens of
        // kilobytes of request: the list of profiles and the count beside
        // the choice read the index alone, and a page goes by it.
        let conn = database();
        let table = profile_history(&conn);
        assert!(!all_of(&table).is_empty());
        let known = plan_of(&conn, &known_ids_sql(), Vec::new());
        assert!(
            known.contains("USING INDEX transcription_history_by_profile"),
            "{known}"
        );
        // The name of one profile is looked up by the index, newest first,
        // never by a scan of every row.
        let name = plan_of(&conn, &known_name_sql(), vec![WORK.to_string().into()]);
        assert!(name.contains("transcription_history_by_profile"), "{name}");
        assert!(!name.contains("SCAN transcription_history"), "{name}");
        assert!(!name.contains("TEMP B-TREE"), "{name}");
        let search = compiled(&profile(WORK));
        let (sql, values) = candidates(&search, None);
        let count = plan_of(
            &conn,
            &format!("SELECT COUNT(*) FROM ({sql})"),
            values.clone(),
        );
        assert!(
            count.contains("COVERING INDEX transcription_history_by_profile"),
            "{count}"
        );
        // A page reads the index in the entries' order, with no sort.
        let page = plan_of(&conn, &sql, values);
        assert!(page.contains("transcription_history_by_profile"), "{page}");
        assert!(!page.contains("TEMP B-TREE"), "{page}");
        let (sql, values) = candidates(&compiled(&without_profile()), None);
        let none = plan_of(&conn, &format!("SELECT COUNT(*) FROM ({sql})"), values);
        assert!(
            none.contains("COVERING INDEX transcription_history_by_profile"),
            "{none}"
        );
    }

    /// How long the choice "Profile" takes in a large History: 20,000
    /// entries as post-processing leaves them, each with its ✨ step's whole
    /// request in `versions` (20 to 40 KB a row, as a request with
    /// earlier dictations and prompts is), a fifth in each of four profiles
    /// and a fifth without one, in a database file on disk. Run with
    /// `cargo test -p danywhere-storage --lib timing_of_the_profile --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_of_the_profile_choice_in_a_large_history() {
        use danywhere_core::history_versions::{
            describe_ai_steps, stored_json, versions_of_new_entry, AiStepDetails, SentRequest,
        };
        let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target"))
            .expect("folder for the database");
        let mut conn = Connection::open(dir.path().join("history.db")).expect("open db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        // Filled first and indexed after, as a History from before the
        // index is at its first start with it.
        conn.execute("DROP INDEX transcription_history_by_profile", [])
            .expect("drop the index");
        let long = "und dann habe ich gesagt dass wir das morgen machen können ".repeat(10);
        let profiles = [WORK, MAIL, MAIL_AGAIN, OTHER_WORK];
        let mut bytes = 0usize;
        conn.execute_batch("BEGIN").unwrap();
        for i in 0..20_000usize {
            let text = format!("{i} {long}");
            let processed = format!("{i} {long}.");
            let id = insert(&conn, &text, Some(("com.apple.mail", "Mail", "Inbox")));
            set(&conn, id, "post_processed_text", &processed);
            let mut versions = versions_of_new_entry(&text, Some(&processed), Some(1_000), None);
            // 20 to 40 KB of request: the earlier dictations, the prompts.
            let size = 20_000 + (i * 7919) % 20_000;
            describe_ai_steps(
                &mut versions,
                &AiStepDetails {
                    request: Some(SentRequest {
                        system: Some(long.repeat(size / long.len() / 2 + 1)),
                        user: long.repeat(size / long.len() / 2 + 1),
                        context_entry_ids: vec![1, 2, 3],
                    }),
                    ..Default::default()
                },
            );
            let json = stored_json(&versions).expect("json");
            bytes += json.len();
            set(&conn, id, "versions", &json);
            if i % 5 != 4 {
                ended_in(&conn, id, profiles[i % 5], "Profile");
            }
        }
        conn.execute_batch("COMMIT").unwrap();
        println!("versions: {} MB in all", bytes / 1_000_000);
        let time = |name: &str, run: &dyn Fn() -> usize| {
            let start = std::time::Instant::now();
            let n = run();
            println!("{name}: {n} in {:?}", start.elapsed());
        };
        if std::env::var_os("WITHOUT_PROFILE_INDEX").is_none() {
            time("making the index once", &|| {
                create_profile_index(&conn).expect("index");
                0
            });
        }
        time("known profiles", &|| known_profiles(&conn).unwrap().len());
        time("page of 30 in one profile", &|| {
            search_entries(&conn, &compiled(&profile(MAIL)), None, 30)
                .unwrap()
                .entries
                .len()
        });
        time("page of 30 without a profile", &|| {
            search_entries(&conn, &compiled(&without_profile()), None, 30)
                .unwrap()
                .entries
                .len()
        });
        time("count of one profile", &|| {
            count_matches(&conn, &compiled(&profile(MAIL))).unwrap() as usize
        });
        time("count of a profile no entry names", &|| {
            count_matches(&conn, &compiled(&profile("profile_1795300000009"))).unwrap() as usize
        });
        time("text in one profile, no match", &|| {
            let q = HistorySearchQuery {
                text: "zzzz".to_string(),
                ..profile(MAIL)
            };
            search_entries(&conn, &compiled(&q), None, 30)
                .unwrap()
                .entries
                .len()
        });
        time("text alone, no match", &|| {
            search_entries(&conn, &compiled(&query("zzzz")), None, 30)
                .unwrap()
                .entries
                .len()
        });
        time("count of everything", &|| {
            count_matches(&conn, &compiled(&HistorySearchQuery::default())).unwrap() as usize
        });
    }
}
