//! DanyWhere: giving an entry another app and another window afterwards
//! (user, 2026-12-23: a dictation that went into the wrong app would stay
//! with it for ever, or could only be deleted).
//!
//! Only an app and a window History already has can be chosen, as its
//! search's lists show them ([`super::known_apps`], [`super::known_windows`]),
//! and the entry then keeps them exactly as those entries do
//! ([`EntryPlace`], copied from them): the app's id as this system names it,
//! its name and the window's title as it was stored. So it counts for the
//! new app everywhere, as a dictation into it would: in the search, in the
//! lists' numbers and as an earlier dictation in a later one's context.
//! Nothing else of the entry changes, where its text went included.
//!
//! The adapter `danywhere_storage::history_places` reads what the entry and
//! History have now and writes what [`change`] says, in one transaction.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{filled, ChosenApp, PlaceRow};

/// What is chosen for an entry: an app, and at most one window of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChosenPlace {
    pub app: ChosenApp,
    /// The window's title, as [`super::ChosenWindow`] names it; `None`: only
    /// the app was chosen.
    pub title: Option<String>,
}

/// Where an entry was made, exactly as its row keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EntryPlace {
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub title: Option<String>,
}

/// What became of a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaceChange {
    /// The entry had `before` and has `after` now; giving it `before` again
    /// takes the change back.
    Changed {
        before: EntryPlace,
        after: EntryPlace,
    },
    /// It was made there already.
    Unchanged,
    /// The entry was deleted meanwhile.
    EntryGone,
    /// No entry of the app or of the window chosen is left in History.
    PlaceGone,
}

/// What choosing `chosen` does to an entry made in `now`; `rows`: what
/// History's entries were made in. Another app without a window leaves the
/// title empty, since the old window isn't one of the new app; the app the
/// entry has already keeps its window.
pub fn change(now: &EntryPlace, chosen: &ChosenPlace, rows: &[PlaceRow]) -> PlaceChange {
    let there = chosen
        .app
        .is(now.app_id.as_deref(), now.app_name.as_deref());
    let title = chosen.title.as_deref();
    if there && (title.is_none() || title == filled(now.title.as_deref())) {
        return PlaceChange::Unchanged;
    }
    match place_in(chosen, rows) {
        Some(after) => PlaceChange::Changed {
            before: now.clone(),
            after,
        },
        None => PlaceChange::PlaceGone,
    }
}

/// `chosen` as the entries of `rows` made there keep it, the newest of them
/// where they differ; the app's name is the one the lists show it by, its
/// newest entry's with a name. `None`: no entry was made there.
fn place_in(chosen: &ChosenPlace, rows: &[PlaceRow]) -> Option<EntryPlace> {
    let in_app = || {
        let app = |row: &&PlaceRow| {
            chosen
                .app
                .is(row.app_id.as_deref(), row.app_name.as_deref())
        };
        rows.iter().filter(app)
    };
    let newest = |row: &&PlaceRow| (row.last_at, row.last_id);
    let made_there = match &chosen.title {
        None => in_app().max_by_key(newest)?,
        Some(wanted) => in_app()
            .filter(|row| filled(row.title.as_deref()) == Some(wanted))
            .max_by_key(newest)?,
    };
    let named = in_app()
        .filter(|row| filled(row.app_name.as_deref()).is_some())
        .max_by_key(newest);
    Some(EntryPlace {
        app_id: made_there.app_id.clone(),
        app_name: named.unwrap_or(made_there).app_name.clone(),
        title: chosen.title.as_ref().and(made_there.title.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(app: (Option<&str>, Option<&str>), title: Option<&str>, last_at: i64) -> PlaceRow {
        PlaceRow {
            app_id: app.0.map(str::to_string),
            app_name: app.1.map(str::to_string),
            title: title.map(str::to_string),
            count: 1,
            last_at,
            last_id: last_at,
            ..PlaceRow::default()
        }
    }

    fn place(app_id: Option<&str>, app_name: Option<&str>, title: Option<&str>) -> EntryPlace {
        EntryPlace {
            app_id: app_id.map(str::to_string),
            app_name: app_name.map(str::to_string),
            title: title.map(str::to_string),
        }
    }

    fn id(id: &str) -> ChosenApp {
        ChosenApp::Id { id: id.to_string() }
    }

    fn chosen(app: ChosenApp, title: Option<&str>) -> ChosenPlace {
        ChosenPlace {
            app,
            title: title.map(str::to_string),
        }
    }

    const MAIL: (Option<&str>, Option<&str>) = (Some("com.example.mail"), Some("Mail"));
    const NOTES: (Option<&str>, Option<&str>) = (Some("com.example.notes"), Some("Notes"));

    fn history() -> Vec<PlaceRow> {
        vec![
            row(MAIL, Some("Inbox"), 1),
            row(NOTES, Some("Shopping"), 2),
            row(NOTES, None, 3),
        ]
    }

    fn in_mail() -> EntryPlace {
        place(MAIL.0, MAIL.1, Some("Inbox"))
    }

    #[test]
    fn another_app_leaves_the_window_empty() {
        assert_eq!(
            change(
                &in_mail(),
                &chosen(id("com.example.notes"), None),
                &history()
            ),
            PlaceChange::Changed {
                before: in_mail(),
                after: place(NOTES.0, NOTES.1, None),
            }
        );
    }

    #[test]
    fn a_window_comes_with_its_app() {
        assert_eq!(
            change(
                &EntryPlace::default(),
                &chosen(id("com.example.notes"), Some("Shopping")),
                &history()
            ),
            PlaceChange::Changed {
                before: EntryPlace::default(),
                after: place(NOTES.0, NOTES.1, Some("Shopping")),
            }
        );
    }

    #[test]
    fn what_the_entry_has_already_changes_nothing() {
        let app = || id("com.example.mail");
        for title in [None, Some("Inbox")] {
            assert_eq!(
                change(&in_mail(), &chosen(app(), title), &history()),
                PlaceChange::Unchanged,
                "{title:?}"
            );
        }
        // Also where its app was called something else in its time.
        let older = place(MAIL.0, Some("Old Mail"), Some(" Inbox"));
        assert_eq!(
            change(&older, &chosen(app(), Some("Inbox")), &history()),
            PlaceChange::Unchanged
        );
    }

    /// The entry keeps the same as a dictation made there: the id, the name
    /// and the title as they are stored, on whichever system.
    #[test]
    fn it_keeps_what_the_entries_made_there_keep() {
        let rows = vec![
            // Windows: the program's path as it was, its newest name.
            row(
                (Some(r"C:\Apps\Editor.exe"), Some("Editor")),
                Some(" Draft – Ä "),
                5,
            ),
            row((Some(r"C:\Apps\Editor.exe"), None), Some("Other"), 7),
            row((Some(r"C:\Apps\Editor.exe"), Some("Old Editor")), None, 1),
            // An app known by its name only, once with an empty id.
            row((Some(""), Some(" Terminal ")), Some("~"), 2),
            row((None, Some("Terminal")), Some("~"), 1),
        ];
        let now = EntryPlace::default();
        let after = |app, title| match change(&now, &chosen(app, title), &rows) {
            PlaceChange::Changed { after, .. } => after,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            after(id(r"C:\Apps\Editor.exe"), Some("Draft – Ä")),
            place(
                Some(r"C:\Apps\Editor.exe"),
                Some("Editor"),
                Some(" Draft – Ä ")
            )
        );
        assert_eq!(
            after(id(r"C:\Apps\Editor.exe"), Some("Other")),
            place(Some(r"C:\Apps\Editor.exe"), Some("Editor"), Some("Other"))
        );
        let terminal = ChosenApp::Name {
            name: "Terminal".to_string(),
        };
        assert_eq!(
            after(terminal, Some("~")),
            place(Some(""), Some(" Terminal "), Some("~"))
        );
        // One without any name keeps none.
        let nameless = vec![row((Some("com.example.x"), None), None, 1)];
        assert_eq!(
            change(&now, &chosen(id("com.example.x"), None), &nameless),
            PlaceChange::Changed {
                before: now,
                after: place(Some("com.example.x"), None, None),
            }
        );
    }

    /// Nothing new can be made: only what History has.
    #[test]
    fn an_app_or_a_window_history_no_longer_has_is_gone() {
        for (app, title) in [
            ("com.example.browser", None),
            ("com.example.Notes", None),
            ("com.example.notes", Some("Inbox")),
            ("com.example.notes", Some("")),
        ] {
            assert_eq!(
                change(&in_mail(), &chosen(id(app), title), &history()),
                PlaceChange::PlaceGone,
                "{app} {title:?}"
            );
        }
        // A file's name is no window's title.
        let file = vec![PlaceRow {
            file: Some("Interview.m4a".to_string()),
            ..row(NOTES, None, 1)
        }];
        assert_eq!(
            change(
                &in_mail(),
                &chosen(id("com.example.notes"), Some("Interview.m4a")),
                &file
            ),
            PlaceChange::PlaceGone
        );
    }
}
