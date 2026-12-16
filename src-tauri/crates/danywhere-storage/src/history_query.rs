//! DanyWhere: History's search in the database (layer rework, strand W4b).
//! What matches is the core's (`history_search`); this reads the rows, one
//! by one, and asks it about each.

use std::borrow::Cow;

use anyhow::Result;
use rusqlite::{types::ValueRef, Connection, Row};

use super::history::{HistoryManager, PaginatedHistory};
use danywhere_core::history_search::{
    ran_with_instruction, result_post_processed, HistorySearchQuery, Search, Searched, MAX_PAGE,
};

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
    })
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

        delete_version_with_conn(&conn, id, 0).expect("delete the transcription");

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
}
