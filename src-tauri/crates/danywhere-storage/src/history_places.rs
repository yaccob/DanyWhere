//! DanyWhere: the apps and the windows History's entries were dictated in,
//! read from the database for the lists of its search fields. Which app and
//! which window a row belongs to is the core's (`history_places`); this
//! reads how many entries there are of each. Giving an entry another app
//! and window is [`assign`].

use anyhow::Result;
use danywhere_core::history_places::{
    known_apps, known_windows, ChosenApp, KnownApp, KnownWindow, PlaceRow,
};
use rusqlite::Connection;

use crate::history::HistoryManager;
use crate::history_query::text_ref;

pub mod assign;

/// The index the lists are read from instead of the rows, which hold a
/// post-processing's whole request and are many times its size: every
/// column [`PLACES_SQL`] asks for, in the order it groups by. The file's
/// name comes first on purpose: beginning with the app, SQLite would take
/// this index for the queries that ask for one app or one window too, and
/// would then sort all of that app's entries, each with everything it
/// keeps, before the first page of them. Made where it is missing, without
/// raising `user_version`, as the index of profiles is
/// (`history_query::create_profile_index`): an older build keeps it up to
/// date without knowing it.
pub fn create_places_index(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE INDEX IF NOT EXISTS transcription_history_by_place \
         ON transcription_history \
            (source_name, window_app_id, window_app_name, window_title, timestamp)",
        [],
    )?;
    Ok(())
}

/// How many entries there are of each app, title and file, and which is the
/// newest of them.
const PLACES_SQL: &str = "SELECT source_name, window_app_id, window_app_name, window_title, \
        COUNT(*) AS entries, MAX(timestamp) AS last_at, MAX(id) AS last_id \
     FROM transcription_history \
     GROUP BY source_name, window_app_id, window_app_name, window_title";

fn place_rows(conn: &Connection) -> Result<Vec<PlaceRow>> {
    let mut statement = conn.prepare(PLACES_SQL)?;
    let mut rows = statement.query([])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let text = |column: &str| text_ref(row, column).map(|text| text.map(str::to_string));
        found.push(PlaceRow {
            app_id: text("window_app_id")?,
            app_name: text("window_app_name")?,
            title: text("window_title")?,
            file: text("source_name")?,
            count: u32::try_from(row.get::<_, i64>("entries")?).unwrap_or(u32::MAX),
            last_at: row.get("last_at")?,
            last_id: row.get("last_id")?,
        });
    }
    Ok(found)
}

/// The apps History's entries were dictated in, the one used last first.
/// Reads the database: run it off the async threads. Errors: the database's
/// message.
pub fn history_apps(history: &HistoryManager) -> std::result::Result<Vec<KnownApp>, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    let rows = place_rows(&conn).map_err(|e| e.to_string())?;
    Ok(known_apps(&rows))
}

/// The windows History's entries were dictated in and the files they were
/// transcribed from, the one used last first; `within`: only the windows of
/// these apps. Reads the database: run it off the async threads. Errors: the
/// database's message.
pub fn history_windows(
    history: &HistoryManager,
    within: &[ChosenApp],
) -> std::result::Result<Vec<KnownWindow>, String> {
    let conn = history.get_connection().map_err(|e| e.to_string())?;
    let rows = place_rows(&conn).map_err(|e| e.to_string())?;
    Ok(known_windows(&rows, within))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_query::{count_matches, search_entries};
    use danywhere_core::history_places::ChosenWindow;
    use danywhere_core::history_search::{HistorySearchQuery, Search};
    use rusqlite::params;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn
    }

    /// An entry of `app` (its id and its name) and `title`, or of a file.
    fn insert(
        conn: &Connection,
        at: i64,
        app: Option<(&str, &str)>,
        title: Option<&str>,
        file: Option<&str>,
    ) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                window_app_id, window_app_name, window_title, source_name
            ) VALUES ('a.opus', ?1, 0, 't', 'words', ?2, ?3, ?4, ?5)",
            params![at, app.map(|a| a.0), app.map(|a| a.1), title, file],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    const LETTERS: Option<(&str, &str)> = Some(("com.example.letters", "Letters"));
    const BROWSER: Option<(&str, &str)> = Some(("com.example.browser", "Browser"));

    fn apps(conn: &Connection) -> Vec<(String, u32)> {
        known_apps(&place_rows(conn).expect("rows"))
            .into_iter()
            .map(|known| (known.name, known.count))
            .collect()
    }

    fn windows(conn: &Connection, within: &[ChosenApp]) -> Vec<(String, u32)> {
        known_windows(&place_rows(conn).expect("rows"), within)
            .into_iter()
            .map(|known| {
                let name = match known.window {
                    ChosenWindow::Window { title, .. } => title,
                    ChosenWindow::File { name } => format!("file: {name}"),
                };
                (name, known.count)
            })
            .collect()
    }

    fn named(list: &[(&str, u32)]) -> Vec<(String, u32)> {
        list.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    #[test]
    fn the_lists_hold_what_the_whole_history_was_made_in() {
        let conn = database();
        for at in 0..200 {
            insert(&conn, at, LETTERS, Some("Inbox"), None);
        }
        insert(&conn, 300, BROWSER, Some("Weather"), None);
        insert(&conn, 250, None, None, Some("Interview.m4a"));
        insert(&conn, 400, None, None, None);
        assert_eq!(apps(&conn), named(&[("Browser", 1), ("Letters", 200)]));
        assert_eq!(
            windows(&conn, &[]),
            named(&[("Weather", 1), ("file: Interview.m4a", 1), ("Inbox", 200)])
        );
        let letters = ChosenApp::of(Some("com.example.letters"), None).expect("an app");
        assert_eq!(windows(&conn, &[letters]), named(&[("Inbox", 200)]));
    }

    #[test]
    fn a_new_and_a_deleted_entry_show_at_the_next_look() {
        let conn = database();
        insert(&conn, 1, LETTERS, Some("Inbox"), None);
        let weather = insert(&conn, 2, BROWSER, Some("Weather"), None);
        assert_eq!(apps(&conn).len(), 2);
        conn.execute("DELETE FROM transcription_history WHERE id = ?1", [weather])
            .expect("delete");
        insert(&conn, 3, LETTERS, Some("Drafts"), None);
        assert_eq!(apps(&conn), named(&[("Letters", 2)]));
        assert_eq!(windows(&conn, &[]), named(&[("Drafts", 1), ("Inbox", 1)]));
    }

    /// What a list says of a value is what choosing it finds: the entries
    /// and their number, whichever way the search goes.
    #[test]
    fn choosing_a_value_finds_the_entries_it_was_counted_from() {
        let conn = database();
        for at in 0..40 {
            insert(&conn, at, LETTERS, Some("Inbox"), None);
            insert(&conn, at, LETTERS, Some("Inbox (2)"), None);
            insert(&conn, at, BROWSER, Some("Inbox"), None);
            insert(&conn, at, Some(("", "Letters")), Some("Inbox"), None);
            insert(&conn, at, None, None, Some("Inbox"));
        }
        let rows = place_rows(&conn).expect("rows");
        let check = |query: HistorySearchQuery, expected: u32| {
            let search = Search::new(&query).expect("compiles");
            assert_eq!(count_matches(&conn, &search).expect("count"), expected);
            let mut found = 0;
            let mut cursor = None;
            loop {
                let page = search_entries(&conn, &search, cursor, 30).expect("search");
                found += page.entries.len() as u32;
                cursor = page.entries.last().map(|entry| entry.id);
                if !page.has_more {
                    break;
                }
            }
            assert_eq!(found, expected, "{query:?}");
        };
        let (apps, windows) = (known_apps(&rows), known_windows(&rows, &[]));
        assert_eq!((apps.len(), windows.len()), (3, 5));
        for known in apps {
            check(
                HistorySearchQuery {
                    apps: vec![known.app],
                    ..Default::default()
                },
                known.count,
            );
        }
        for known in windows {
            check(
                HistorySearchQuery {
                    windows: vec![known.window],
                    ..Default::default()
                },
                known.count,
            );
        }
        let letters = ChosenApp::of(Some("com.example.letters"), None).expect("an app");
        let browser = ChosenApp::of(Some("com.example.browser"), None).expect("an app");
        check(
            HistorySearchQuery {
                apps: vec![letters.clone(), browser],
                windows: vec![ChosenWindow::Window {
                    app: Some(letters),
                    title: "Inbox".to_string(),
                }],
                ..Default::default()
            },
            40,
        );
    }

    /// DanyWhere is an app like any other where an entry says it was made in
    /// it; one that keeps no app, as every dictation into DanyWhere's own
    /// window did when this was written, is listed under none.
    #[test]
    fn danywhere_itself_is_an_app_like_any_other_and_no_app_is_made_up() {
        let conn = database();
        let own = Some(("com.yaccob.danywhere", "DanyWhere"));
        insert(&conn, 1, LETTERS, Some("Inbox"), None);
        let made_there = insert(&conn, 2, own, Some("New Recording"), None);
        insert(&conn, 3, None, None, None);
        let rows = place_rows(&conn).expect("rows");
        assert_eq!(apps(&conn), named(&[("DanyWhere", 1), ("Letters", 1)]));
        let danywhere = known_apps(&rows)[0].app.clone();
        assert_eq!(
            windows(&conn, std::slice::from_ref(&danywhere)),
            named(&[("New Recording", 1)])
        );
        let query = HistorySearchQuery {
            apps: vec![danywhere],
            ..Default::default()
        };
        let search = Search::new(&query).expect("compiles");
        let page = search_entries(&conn, &search, None, 30).expect("search");
        let found: Vec<i64> = page.entries.iter().map(|entry| entry.id).collect();
        assert_eq!(found, vec![made_there]);
    }

    /// The plan SQLite makes for `sql`, one line per step.
    fn plan_of(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
        let mut statement = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("plan");
        let rows = statement
            .query_map(params, |row| row.get::<_, String>(3))
            .expect("plan rows");
        rows.map(|row| row.expect("plan row"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_lists_read_the_index_alone_and_no_other_query_sorts_by_it() {
        let conn = database();
        let lists = plan_of(&conn, PLACES_SQL, &[]);
        assert!(
            lists.contains("COVERING INDEX transcription_history_by_place"),
            "{lists}"
        );
        assert!(!lists.contains("TEMP B-TREE"), "{lists}");
        // One app's and one window's entries, newest first, come as before:
        // row by row, the first page without the others.
        for filter in [
            "window_app_id = 'a'",
            "window_app_id IN ('a', 'b')",
            "window_app_id = 'a' AND window_title = 'b'",
        ] {
            let page = plan_of(
                &conn,
                &format!(
                    "SELECT {} FROM transcription_history WHERE {filter} ORDER BY id DESC",
                    HistoryManager::entry_columns()
                ),
                &[],
            );
            assert!(!page.contains("TEMP B-TREE"), "{filter}: {page}");
            assert!(!page.contains("by_place"), "{filter}: {page}");
        }
    }

    /// A History from before the index gets it at its next start, keeps its
    /// entries and its version, and a build that doesn't know the index
    /// writes into it as it always did.
    #[test]
    fn a_history_from_before_gets_the_index_and_stays_as_it_was() {
        let mut conn = database();
        conn.execute("DROP INDEX IF EXISTS transcription_history_by_place", [])
            .expect("as before");
        insert(&conn, 1, LETTERS, Some("Inbox"), None);
        let content = |conn: &Connection| -> (i64, String) {
            let version = conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .expect("version");
            let table = conn
                .query_row(
                    "SELECT sql || (SELECT group_concat(id || window_title) \
                        FROM transcription_history) \
                     FROM sqlite_master WHERE name = 'transcription_history'",
                    [],
                    |row| row.get(0),
                )
                .expect("content");
            (version, table)
        };
        let before = content(&conn);
        HistoryManager::apply_migrations(&mut conn).expect("the next start");
        HistoryManager::apply_migrations(&mut conn).expect("and the one after");
        assert_eq!(content(&conn), before);
        let made: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master \
                 WHERE type = 'index' AND name = 'transcription_history_by_place'",
                [],
                |row| row.get(0),
            )
            .expect("indexes");
        assert_eq!(made, 1);
        // The older build's own statements.
        insert(&conn, 2, BROWSER, Some("Weather"), None);
        conn.execute("DELETE FROM transcription_history WHERE id = 1", [])
            .expect("delete");
        assert_eq!(apps(&conn), named(&[("Browser", 1)]));
        let sound: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .expect("check");
        assert_eq!(sound, "ok");
    }

    /// How long the lists take in a large History: 10,000 entries in 40 apps
    /// and 5,000 windows, each with a post-processing's request (20 to
    /// 40 KB), in a database file on disk, and how long History's first page
    /// takes beside them. Run with `cargo test -p danywhere-storage --lib
    /// timing_of_the_lists -- --ignored --nocapture`, and with
    /// `WITHOUT_PLACES_INDEX=1` for the same without the index.
    #[test]
    #[ignore]
    fn timing_of_the_lists_in_a_large_history() {
        let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target"))
            .expect("folder for the database");
        let path = dir.path().join("history.db");
        let mut conn = Connection::open(&path).expect("open db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn.execute("DROP INDEX IF EXISTS transcription_history_by_place", [])
            .expect("as before");
        let long = "made up words of an earlier dictation ".repeat(10);
        conn.execute_batch("BEGIN").expect("begin");
        for i in 0..10_000usize {
            let window = (i * 7919) % 5_000;
            let app = window % 40;
            let id = insert(
                &conn,
                i as i64,
                Some((
                    &format!("com.example.app{app}"),
                    &format!("Example App {app}"),
                )),
                Some(&format!(
                    "Window {window} of a made up document, page {i:.0}",
                    i = window
                )),
                None,
            );
            let versions = format!(
                r#"{{"stack":[{{"text":"{long}","steps":[]}}],"request":"{}"}}"#,
                long.repeat((20_000 + (i * 7919) % 20_000) / long.len())
            );
            conn.execute(
                "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
                params![versions, id],
            )
            .expect("fill");
        }
        conn.execute_batch("COMMIT").expect("commit");
        // A connection of its own for each question, as the commands open
        // one, so none reads what another left in memory.
        let fresh = || Connection::open(&path).expect("open db");
        let time = |name: &str, run: &dyn Fn(&Connection) -> usize| {
            let conn = fresh();
            let start = std::time::Instant::now();
            let n = run(&conn);
            println!("{name}: {n} in {:?}", start.elapsed());
        };
        let page = |conn: &Connection| {
            let everything = Search::new(&HistorySearchQuery::default()).expect("compiles");
            search_entries(conn, &everything, None, 30)
                .expect("page")
                .entries
                .len()
        };
        time("History's first page, without the index", &page);
        if std::env::var_os("WITHOUT_PLACES_INDEX").is_none() {
            time("making the index once", &|conn| {
                create_places_index(conn).expect("index");
                0
            });
            time("a start with the index there", &|_| {
                HistoryManager::apply_migrations(&mut fresh()).expect("migrate");
                0
            });
        }
        time("History's first page", &page);
        time("the apps", &|conn| {
            known_apps(&place_rows(conn).expect("rows")).len()
        });
        time("the windows", &|conn| {
            known_windows(&place_rows(conn).expect("rows"), &[]).len()
        });
        let app = || ChosenApp::of(Some("com.example.app7"), None).expect("an app");
        time("the windows of one app", &|conn| {
            known_windows(&place_rows(conn).expect("rows"), &[app()]).len()
        });
        let chosen = HistorySearchQuery {
            apps: vec![app()],
            ..Default::default()
        };
        let search = Search::new(&chosen).expect("compiles");
        time("a page of one app", &|conn| {
            search_entries(conn, &search, None, 30)
                .expect("page")
                .entries
                .len()
        });
        time("the count of one app", &|conn| {
            count_matches(conn, &search).expect("count") as usize
        });
    }
}
