//! DanyWhere: giving an entry another app and another window afterwards, and
//! taking that back. What the entry gets is the core's
//! (`history_places::assign`); this reads what it and History have and
//! writes the entry's three columns, in one transaction and in its turn
//! beside a dictation's writes and a clearing's steps
//! (`history_clear::write_turn`).

use anyhow::Result;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_places::assign::{change, ChosenPlace, EntryPlace, PlaceChange};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use super::place_rows;
use crate::history::HistoryManager;

/// Where entry `id` was made, as its row keeps it; `None`: it is gone.
fn place_of(conn: &Connection, id: i64) -> Result<Option<EntryPlace>> {
    let place = conn
        .query_row(
            "SELECT window_app_id, window_app_name, window_title
             FROM transcription_history WHERE id = ?1",
            params![id],
            |row| {
                Ok(EntryPlace {
                    app_id: row.get(0)?,
                    app_name: row.get(1)?,
                    title: row.get(2)?,
                })
            },
        )
        .optional()?;
    Ok(place)
}

/// Writes where entry `id` was made; the entry as it is then, `None` where
/// it is gone.
fn put_place(conn: &Connection, id: i64, place: &EntryPlace) -> Result<Option<HistoryEntry>> {
    let updated = conn.execute(
        "UPDATE transcription_history
         SET window_app_id = ?1, window_app_name = ?2, window_title = ?3
         WHERE id = ?4",
        params![place.app_id, place.app_name, place.title, id],
    )?;
    if updated == 0 {
        return Ok(None);
    }
    HistoryManager::entry_with_conn(conn, id).map(Some)
}

impl HistoryManager {
    /// Gives entry `id` the app and the window `chosen`, of those History
    /// has, and tells the window of the entry when that changed it. Reads
    /// and writes the database: run it off the async threads.
    pub fn change_place(&self, id: i64, chosen: &ChosenPlace) -> Result<PlaceChange> {
        let (changed, entry) = self.write(|conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(now) = place_of(&tx, id)? else {
                return Ok((PlaceChange::EntryGone, None));
            };
            let changed = change(&now, chosen, &place_rows(&tx)?);
            let entry = match &changed {
                PlaceChange::Changed { after, .. } => put_place(&tx, id, after)?,
                _ => None,
            };
            tx.commit()?;
            Ok((changed, entry))
        })?;
        entry.iter().for_each(|entry| self.emit_entry(entry));
        Ok(changed)
    }

    /// Gives entry `id` the place it had before a change
    /// ([`PlaceChange::Changed`]) again, exactly, also one no other entry
    /// has any more, and tells the window. Whether the entry is still there.
    pub fn restore_place(&self, id: i64, before: &EntryPlace) -> Result<bool> {
        let entry = self.write(|conn| put_place(conn, id, before))?;
        entry.iter().for_each(|entry| self.emit_entry(entry));
        Ok(entry.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{history_apps, history_windows};
    use super::*;
    use crate::history_clear::held::Held;
    use crate::history_query::{search_count, search_page};
    use danywhere_core::dictation_context::{
        CapturedApp, ContextQuery, EarlierDictations, SamePlace,
    };
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::events::{CoreEvent, HistoryChange};
    use danywhere_core::history_clear::{ClearRequest, ClearScope};
    use danywhere_core::history_entry::TranscribedWith;
    use danywhere_core::history_places::{ChosenApp, ChosenWindow};
    use danywhere_core::history_search::HistorySearchQuery;
    use danywhere_core::history_versions::SaveVersionMode;
    use rusqlite::types::Value;
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::sync::Arc;
    use std::time::Duration;

    struct Made {
        history: Arc<HistoryManager>,
        told: Arc<RecordingSink>,
        _dir: tempfile::TempDir,
    }

    fn history() -> Made {
        let dir = tempfile::tempdir().expect("a folder");
        let told = Arc::new(RecordingSink::default());
        let history = HistoryManager::open_without_flushes(
            dir.path(),
            told.clone(),
            Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
        )
        .expect("open history");
        Made {
            history: Arc::new(history),
            told,
            _dir: dir,
        }
    }

    impl Made {
        /// An entry dictated into `app` (its id and its name) and `title`.
        fn dictate(&self, words: &str, app: Option<(&str, &str)>, title: Option<&str>) -> i64 {
            let id = self
                .history
                .save_entry(
                    format!("{words}.opus"),
                    words.into(),
                    false,
                    None,
                    TranscribedWith::default(),
                )
                .expect("save")
                .id;
            if let Some((app_id, app_name)) = app {
                let window = CapturedApp {
                    app_id: app_id.into(),
                    app_name: app_name.into(),
                    title: title.map(str::to_string),
                };
                self.history
                    .record_entry_context(id, Some(&window), &[], None)
                    .expect("window");
            }
            id
        }

        /// Every column of the entry's row, by its name.
        fn row(&self, id: i64) -> Vec<(String, Value)> {
            let conn = self.history.get_connection().expect("connection");
            let mut statement = conn
                .prepare("SELECT * FROM transcription_history WHERE id = ?1")
                .expect("read");
            let names: Vec<String> = statement.column_names().map(str::to_string).collect();
            statement
                .query_row([id], |row| {
                    let read = |(at, name): (usize, &String)| Ok((name.clone(), row.get(at)?));
                    names.iter().enumerate().map(read).collect()
                })
                .expect("the entry")
        }

        /// The texts of the entries `query` finds, the newest first, and
        /// how many it says there are.
        fn found(&self, query: &HistorySearchQuery) -> (Vec<String>, u32) {
            let page = search_page(&self.history, query, None, 30).expect("search");
            let texts = page
                .entries
                .into_iter()
                .map(|entry| entry.transcription_text)
                .collect();
            (texts, search_count(&self.history, query).expect("count"))
        }

        fn apps(&self) -> Vec<(String, u32)> {
            history_apps(&self.history)
                .expect("apps")
                .into_iter()
                .map(|known| (known.name, known.count))
                .collect()
        }

        fn windows(&self, app: &str) -> Vec<(String, u32)> {
            history_windows(&self.history, &[id(app)])
                .expect("windows")
                .into_iter()
                .map(|known| match known.window {
                    ChosenWindow::Window { title, .. } => (title, known.count),
                    ChosenWindow::File { name } => panic!("a file: {name}"),
                })
                .collect()
        }

        /// The earlier dictations a new one made in `place` takes along.
        fn earlier(&self, place: SamePlace) -> Vec<String> {
            let query = ContextQuery {
                before_timestamp: i64::MAX,
                before_id: i64::MAX,
                ..ContextQuery::default()
            };
            self.history
                .earlier_in_place(&place, &query, 0, &[])
                .expect("earlier dictations")
                .into_iter()
                .map(|(_, text)| text)
                .collect()
        }

        fn updates(&self) -> Vec<i64> {
            self.told
                .take()
                .into_iter()
                .filter_map(|event| match event {
                    CoreEvent::History(HistoryChange::Updated { entry }) => Some(entry.id),
                    _ => None,
                })
                .collect()
        }
    }

    const MAIL: Option<(&str, &str)> = Some(("com.example.mail", "Mail"));
    const NOTES: Option<(&str, &str)> = Some(("com.example.notes", "Notes"));
    const PLACE_COLUMNS: [&str; 3] = ["window_app_id", "window_app_name", "window_title"];

    fn id(id: &str) -> ChosenApp {
        ChosenApp::Id { id: id.into() }
    }

    fn chosen(app: &str, title: Option<&str>) -> ChosenPlace {
        ChosenPlace {
            app: id(app),
            title: title.map(str::to_string),
        }
    }

    fn named(list: &[(&str, u32)]) -> Vec<(String, u32)> {
        list.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    fn by_app(app: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            apps: vec![id(app)],
            ..Default::default()
        }
    }

    fn same_app(app: &str) -> SamePlace {
        SamePlace::App { app_id: app.into() }
    }

    fn same_window(app: &str, title: &str) -> SamePlace {
        SamePlace::Window {
            app_id: app.into(),
            title: title.into(),
        }
    }

    #[test]
    fn the_entry_counts_for_its_new_app_everywhere_and_for_the_old_one_nowhere() {
        let made = history();
        made.dictate("inbox", MAIL, Some("Inbox"));
        made.dictate("shopping", NOTES, Some("Shopping"));
        let wrong = made.dictate("milk", MAIL, Some("Inbox"));

        let there = chosen("com.example.notes", Some("Shopping"));
        let change = made.history.change_place(wrong, &there).expect("change");
        assert!(matches!(change, PlaceChange::Changed { .. }), "{change:?}");

        // The search, by the lists, by one app and by its typed name.
        let notes = (vec!["milk".to_string(), "shopping".to_string()], 2);
        let mail = (vec!["inbox".to_string()], 1);
        assert_eq!(made.found(&by_app("com.example.notes")), notes);
        assert_eq!(made.found(&by_app("com.example.mail")), mail);
        let typed = |app: &str| HistorySearchQuery {
            app: app.into(),
            ..Default::default()
        };
        assert_eq!(made.found(&typed("note")), notes);
        assert_eq!(made.found(&typed("mai")), mail);
        // The lists' numbers.
        assert_eq!(made.apps(), named(&[("Notes", 2), ("Mail", 1)]));
        assert_eq!(made.windows("com.example.notes"), named(&[("Shopping", 2)]));
        assert_eq!(made.windows("com.example.mail"), named(&[("Inbox", 1)]));
        // The context of a later dictation.
        assert_eq!(
            made.earlier(same_app("com.example.notes")),
            ["milk", "shopping"]
        );
        assert_eq!(
            made.earlier(same_window("com.example.notes", "Shopping")),
            ["milk", "shopping"]
        );
        assert_eq!(made.earlier(same_app("com.example.mail")), ["inbox"]);
        assert_eq!(
            made.earlier(same_window("com.example.mail", "Inbox")),
            ["inbox"]
        );
    }

    #[test]
    fn only_the_app_and_the_window_change_and_undo_leaves_the_row_as_it_was() {
        let made = history();
        let right = made.dictate("shopping", NOTES, Some("Shopping"));
        // The only entry of its app, whose window keeps an odd title.
        let wrong = made.dictate("milk", Some(("com.example.odd", "")), Some(" Odd  title "));
        made.history
            .save_version(wrong, 0, "Milk.", SaveVersionMode::New)
            .expect("a version");
        let before = made.row(wrong);
        made.updates();

        let there = chosen("com.example.notes", None);
        let change = made.history.change_place(wrong, &there).expect("change");
        let PlaceChange::Changed { before: had, .. } = change else {
            panic!("{change:?}");
        };
        assert_eq!(made.updates(), [wrong]);
        let now = made.row(wrong);
        let (theirs, after): (Vec<_>, Vec<_>) = now
            .iter()
            .cloned()
            .partition(|(name, _)| PLACE_COLUMNS.contains(&name.as_str()));
        let others: Vec<_> = before
            .iter()
            .filter(|(name, _)| !PLACE_COLUMNS.contains(&name.as_str()))
            .cloned()
            .collect();
        assert_eq!(after, others);
        // What a dictation into Notes keeps, but for the window.
        let real = made.row(right);
        let value = |row: &[(String, Value)], name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .expect("column")
                .1
                .clone()
        };
        for name in ["window_app_id", "window_app_name"] {
            assert_eq!(value(&theirs, name), value(&real, name));
        }
        assert_eq!(value(&theirs, "window_title"), Value::Null);

        assert!(made.history.restore_place(wrong, &had).expect("undo"));
        assert_eq!(made.row(wrong), before);
        assert_eq!(made.updates(), [wrong]);
    }

    #[test]
    fn an_entry_without_an_app_gets_one_and_loses_it_again_by_undo() {
        let made = history();
        made.dictate("shopping", NOTES, Some("Shopping"));
        let bare = made.dictate("milk", None, None);
        let before = made.row(bare);
        let there = chosen("com.example.notes", Some("Shopping"));
        let change = made.history.change_place(bare, &there).expect("change");
        assert_eq!(made.windows("com.example.notes"), named(&[("Shopping", 2)]));
        let PlaceChange::Changed { before: had, .. } = change else {
            panic!("{change:?}");
        };
        assert_eq!(had, EntryPlace::default());
        assert!(made.history.restore_place(bare, &had).expect("undo"));
        assert_eq!(made.row(bare), before);
    }

    #[test]
    fn an_entry_that_is_gone_is_no_error_and_tells_nobody() {
        let made = history();
        made.dictate("shopping", NOTES, Some("Shopping"));
        let gone = made.dictate("milk", MAIL, None);
        let there = chosen("com.example.notes", None);
        let request = ClearRequest {
            scope: ClearScope::Entries { ids: vec![gone] },
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        };
        // Hidden by a clearing, which "Undo" can still take back, and gone.
        let batch = made.history.hide_for_clearing(&request).expect("hide");
        made.updates();
        let now = |made: &Made| made.history.change_place(gone, &there).expect("no error");
        assert_eq!(now(&made), PlaceChange::EntryGone);
        made.history
            .finish_clearing(batch.expect("a batch").batch)
            .expect("finish");
        assert_eq!(now(&made), PlaceChange::EntryGone);
        assert!(!made
            .history
            .restore_place(gone, &EntryPlace::default())
            .expect("no error"));
        assert_eq!(made.updates(), Vec::<i64>::new());
    }

    #[test]
    fn a_place_history_no_longer_has_changes_nothing() {
        let made = history();
        let entry = made.dictate("milk", MAIL, Some("Inbox"));
        let notes = made.dictate("shopping", NOTES, None);
        danywhere_core::runtime::block_on(made.history.delete_entry(notes)).expect("delete");
        let before = made.row(entry);
        made.updates();
        let there = chosen("com.example.notes", None);
        assert_eq!(
            made.history.change_place(entry, &there).expect("no error"),
            PlaceChange::PlaceGone
        );
        assert_eq!(made.row(entry), before);
        assert_eq!(made.updates(), Vec::<i64>::new());
    }

    /// A second change, a new dictation and a clearing taken back come in
    /// between: what the first change answered still gives the row back, and
    /// no other row was touched.
    #[test]
    fn undo_gives_the_row_back_whatever_came_in_between() {
        let made = history();
        let odd = Some(("com.example.odd", "\u{200e}Odd"));
        let shopping = made.dictate("shopping", NOTES, Some("Shopping"));
        let wrong = made.dictate("milk", odd, Some(" Letter to Ada – “Ä”\t"));
        let neighbour = made.dictate("bread", odd, Some("Other"));
        let rows = |made: &Made| [shopping, wrong, neighbour].map(|id| made.row(id));
        let before = rows(&made);
        let give = |title| {
            let there = chosen("com.example.notes", title);
            match made.history.change_place(wrong, &there).expect("change") {
                PlaceChange::Changed { before, .. } => before,
                other => panic!("{other:?}"),
            }
        };
        let had = give(None);
        give(Some("Shopping"));
        made.dictate("eggs", NOTES, Some("Shopping"));
        let everything = ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        };
        let hidden = made.history.hide_for_clearing(&everything).expect("hide");
        assert!(!made.history.restore_place(wrong, &had).expect("no error"));
        let batch = hidden.expect("a batch").batch;
        made.history.undo_clearing(batch).expect("back");
        assert_ne!(rows(&made), before);
        assert!(made.history.restore_place(wrong, &had).expect("undo"));
        assert_eq!(rows(&made), before);
    }

    /// While a clearing's step holds the database the change waits for its
    /// turn, and what it then gives the entry is what History has by then.
    #[test]
    fn a_change_waits_for_a_clearings_step_and_never_fails_with_a_lock() {
        let made = history();
        made.dictate("shopping", NOTES, Some("Shopping"));
        let wrong = made.dictate("milk", MAIL, Some("Inbox"));
        let step = made.history.hold_as_a_clearing(Held::Everything);
        let (done, came) = channel();
        let history = made.history.clone();
        std::thread::spawn(move || {
            let there = chosen("com.example.notes", None);
            let changed = history.change_place(wrong, &there);
            let _ = done.send(changed.map_err(|e| e.to_string()));
        });
        assert_eq!(
            came.recv_timeout(Duration::from_millis(300)),
            Err(RecvTimeoutError::Timeout)
        );
        drop(step);
        let changed = came
            .recv_timeout(Duration::from_secs(60))
            .expect("the change never ended")
            .expect("no lock");
        assert!(
            matches!(changed, PlaceChange::Changed { .. }),
            "{changed:?}"
        );
        assert_eq!(made.apps(), named(&[("Notes", 2)]));
    }

    /// Beside dictations being saved and an entry's own text being changed
    /// nothing of either is lost.
    #[test]
    fn a_change_beside_other_writes_loses_nothing_of_theirs() {
        let made = history();
        made.dictate("shopping", NOTES, Some("Shopping"));
        let wrong = made.dictate("milk", MAIL, Some("Inbox"));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 0..20 {
                    made.dictate(&format!("dictation {n}"), MAIL, Some("Inbox"));
                    made.history
                        .save_version(wrong, 0, &format!("Milk {n}."), SaveVersionMode::New)
                        .expect("a version");
                }
            });
            for n in 0..20 {
                let app = ["com.example.notes", "com.example.mail"][n % 2];
                made.history
                    .change_place(wrong, &chosen(app, None))
                    .expect("change");
            }
            made.history
                .change_place(wrong, &chosen("com.example.notes", None))
                .expect("change");
        });
        assert_eq!(made.apps(), named(&[("Mail", 20), ("Notes", 2)]));
        let conn = made.history.get_connection().expect("connection");
        let entry = HistoryManager::entry_with_conn(&conn, wrong).expect("the entry");
        assert_eq!(entry.versions.len(), 21);
        assert_eq!(entry.window_context.window_title, None);
    }
}
