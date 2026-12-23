//! DanyWhere: the apps and the windows History's entries were dictated in,
//! for the lists of its search fields "App" and "Window title or file"
//! (user, 2026-12-23: choose among what is there instead of typing how it
//! is called), and what a value chosen from such a list matches: exactly
//! that app or that window, never a part of a name.
//!
//! An app goes by its id, whatever its name was over time, and by its name
//! only where its entries keep no id. A window goes by its app and its
//! title, so windows of the same title in two apps are two. A transcribed
//! file has no window; its name stands among the titles.
//!
//! The adapter `danywhere_storage::history_places` reads the rows
//! ([`PlaceRow`]) and hands them to [`known_apps`] and [`known_windows`].
//! Giving an entry one of them afterwards is [`assign`].

use std::cmp::Reverse;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;

pub mod assign;

/// An app chosen from the list: exactly this one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChosenApp {
    /// The app with this id, whatever its entries call it.
    Id { id: String },
    /// The entries that keep no app id, only this name.
    Name { name: String },
}

/// A window, or a transcribed file, chosen from the list: exactly this one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChosenWindow {
    /// The windows of this title in `app` (`None`: entries that keep a
    /// title and no app).
    Window {
        app: Option<ChosenApp>,
        title: String,
    },
    /// The files transcribed under this name.
    File { name: String },
}

/// An app History's entries were dictated in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct KnownApp {
    pub app: ChosenApp,
    /// The name its newest entry with a name keeps, else its id.
    pub name: String,
    /// How many entries History has of it.
    pub count: u32,
}

/// A window History's entries were dictated in, or a file one was
/// transcribed from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct KnownWindow {
    pub window: ChosenWindow,
    /// The name of its app, as [`KnownApp::name`]; `None` for a file and for
    /// a window whose entries keep no app.
    pub app_name: Option<String>,
    /// How many entries History has of it.
    pub count: u32,
}

/// The entries of one app name, one title and one file name: how many, and
/// the newest one's time and id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceRow {
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub file: Option<String>,
    pub count: u32,
    pub last_at: i64,
    pub last_id: i64,
}

impl PlaceRow {
    fn app(&self) -> Option<ChosenApp> {
        ChosenApp::of(self.app_id.as_deref(), self.app_name.as_deref())
    }
}

/// `text` without white space around it, `None` where nothing is left.
fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

impl ChosenApp {
    /// The app an entry with this id and this name was dictated in.
    pub fn of(app_id: Option<&str>, app_name: Option<&str>) -> Option<Self> {
        match app_id.filter(|id| !id.is_empty()) {
            Some(id) => Some(ChosenApp::Id { id: id.to_string() }),
            None => filled(app_name).map(|name| ChosenApp::Name {
                name: name.to_string(),
            }),
        }
    }

    /// Whether an entry with this id and this name was dictated in it.
    pub fn is(&self, app_id: Option<&str>, app_name: Option<&str>) -> bool {
        let app_id = app_id.filter(|id| !id.is_empty());
        match self {
            ChosenApp::Id { id } => app_id == Some(id),
            ChosenApp::Name { name } => app_id.is_none() && filled(app_name) == Some(name),
        }
    }
}

impl ChosenWindow {
    /// Whether an entry with this app, this window's title and this file's
    /// name was made there.
    pub fn is(
        &self,
        app_id: Option<&str>,
        app_name: Option<&str>,
        title: Option<&str>,
        file: Option<&str>,
    ) -> bool {
        match self {
            ChosenWindow::Window { app, title: wanted } => {
                filled(title) == Some(wanted)
                    && match app {
                        Some(app) => app.is(app_id, app_name),
                        None => ChosenApp::of(app_id, app_name).is_none(),
                    }
            }
            ChosenWindow::File { name } => file == Some(name),
        }
    }
}

/// What the rows of one app or one window come to.
struct Gathered {
    count: u32,
    /// The newest entry's time and id.
    last: (i64, i64),
}

impl Gathered {
    const NONE: Self = Self {
        count: 0,
        last: (i64::MIN, i64::MIN),
    };

    fn add(&mut self, row: &PlaceRow) {
        self.count = self.count.saturating_add(row.count);
        self.last = self.last.max((row.last_at, row.last_id));
    }
}

/// The values of `found`, the one used last first.
fn newest_first<K>(found: HashMap<K, Gathered>) -> impl Iterator<Item = (K, u32)> {
    let mut found: Vec<(K, Gathered)> = found.into_iter().collect();
    found.sort_by_key(|(_, gathered)| Reverse(gathered.last));
    found
        .into_iter()
        .map(|(key, gathered)| (key, gathered.count))
}

/// What each app of `rows` is called: by its newest entry with a name, else
/// by its id.
fn app_names(rows: &[PlaceRow]) -> HashMap<ChosenApp, &str> {
    let mut names: HashMap<ChosenApp, (&str, (i64, i64))> = HashMap::new();
    for row in rows {
        let (Some(app), Some(name)) = (row.app(), filled(row.app_name.as_deref())) else {
            continue;
        };
        let last = (row.last_at, row.last_id);
        let known = names.entry(app).or_insert((name, last));
        if last > known.1 {
            *known = (name, last);
        }
    }
    names
        .into_iter()
        .map(|(app, (name, _))| (app, name))
        .collect()
}

fn name_of(app: &ChosenApp, names: &HashMap<ChosenApp, &str>) -> String {
    match (names.get(app), app) {
        (Some(name), _) => name.to_string(),
        (None, ChosenApp::Id { id }) => id.clone(),
        (None, ChosenApp::Name { name }) => name.clone(),
    }
}

/// The apps of `rows`, each once, the one used last first.
pub fn known_apps(rows: &[PlaceRow]) -> Vec<KnownApp> {
    let names = app_names(rows);
    let mut found: HashMap<ChosenApp, Gathered> = HashMap::new();
    for row in rows {
        if let Some(app) = row.app() {
            found.entry(app).or_insert(Gathered::NONE).add(row);
        }
    }
    newest_first(found)
        .map(|(app, count)| KnownApp {
            name: name_of(&app, &names),
            app,
            count,
        })
        .collect()
}

/// The windows and the files of `rows`, each once, the one used last first.
/// `within`: only the windows of these apps, which no file belongs to;
/// empty for every window and every file.
pub fn known_windows(rows: &[PlaceRow], within: &[ChosenApp]) -> Vec<KnownWindow> {
    let names = app_names(rows);
    let mut found: HashMap<ChosenWindow, Gathered> = HashMap::new();
    let mut add = |window: ChosenWindow, row: &PlaceRow| {
        found.entry(window).or_insert(Gathered::NONE).add(row);
    };
    for row in rows {
        let app = row.app();
        let belongs = within.is_empty() || app.as_ref().is_some_and(|app| within.contains(app));
        if let Some(title) = filled(row.title.as_deref()).filter(|_| belongs) {
            let title = title.to_string();
            add(ChosenWindow::Window { app, title }, row);
        }
        let file = row.file.as_deref().filter(|name| !name.trim().is_empty());
        if let Some(name) = file.filter(|_| within.is_empty()) {
            let name = name.to_string();
            add(ChosenWindow::File { name }, row);
        }
    }
    newest_first(found)
        .map(|(window, count)| KnownWindow {
            app_name: match &window {
                ChosenWindow::Window { app, .. } => app.as_ref().map(|app| name_of(app, &names)),
                ChosenWindow::File { .. } => None,
            },
            window,
            count,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(app: Option<(&str, &str)>, title: Option<&str>, count: u32, last_at: i64) -> PlaceRow {
        PlaceRow {
            app_id: app.map(|(id, _)| id.to_string()),
            app_name: app.map(|(_, name)| name.to_string()),
            title: title.map(str::to_string),
            file: None,
            count,
            last_at,
            last_id: last_at,
        }
    }

    fn file(name: &str, count: u32, last_at: i64) -> PlaceRow {
        PlaceRow {
            file: Some(name.to_string()),
            ..row(None, None, count, last_at)
        }
    }

    fn id(id: &str) -> ChosenApp {
        ChosenApp::Id { id: id.to_string() }
    }

    const LETTERS: (&str, &str) = ("com.example.letters", "Letters");
    const BROWSER: (&str, &str) = ("com.example.browser", "Browser");

    fn known_places(rows: &[PlaceRow], within: &[ChosenApp]) -> (Vec<KnownApp>, Vec<KnownWindow>) {
        (known_apps(rows), known_windows(rows, within))
    }

    /// Each window as "title | app's name | count", a file as "file: name".
    fn lines(windows: &[KnownWindow]) -> Vec<String> {
        windows
            .iter()
            .map(|known| {
                let title = match &known.window {
                    ChosenWindow::Window { title, .. } => title.clone(),
                    ChosenWindow::File { name } => format!("file: {name}"),
                };
                let app = known.app_name.as_deref().unwrap_or("-");
                format!("{title} | {app} | {}", known.count)
            })
            .collect()
    }

    #[test]
    fn each_app_stands_once_the_one_used_last_first_with_all_its_entries() {
        let rows = [
            row(Some(LETTERS), Some("Inbox"), 3, 10),
            row(Some(BROWSER), Some("Weather"), 2, 40),
            row(Some(LETTERS), Some("Drafts"), 4, 30),
            // Without a title of its own the entry still counts for its app.
            row(Some(LETTERS), None, 1, 5),
        ];
        let (apps, _) = known_places(&rows, &[]);
        let seen: Vec<(&str, u32)> = apps.iter().map(|a| (a.name.as_str(), a.count)).collect();
        assert_eq!(seen, vec![("Browser", 2), ("Letters", 8)]);
        assert_eq!(apps[1].app, id("com.example.letters"));
    }

    #[test]
    fn of_two_used_at_the_same_second_the_newer_entry_is_first() {
        let mut older = row(Some(LETTERS), Some("Inbox"), 1, 10);
        older.last_id = 1;
        let mut newer = row(Some(BROWSER), Some("Weather"), 1, 10);
        newer.last_id = 2;
        let (apps, windows) = known_places(&[older, newer], &[]);
        assert_eq!(apps[0].name, "Browser");
        assert_eq!(lines(&windows)[0], "Weather | Browser | 1");
    }

    #[test]
    fn a_renamed_app_is_one_by_its_newest_name_and_two_of_a_name_are_two() {
        let rows = [
            row(Some(("com.example.chat", "Chat Beta")), Some("Team"), 2, 10),
            row(Some(("com.example.chat", "Chat")), Some("Team"), 1, 20),
            row(Some(("com.example.chat", " ")), Some("Anna"), 1, 30),
            row(Some(("chat.exe", "Chat")), Some("Team"), 5, 5),
        ];
        let (apps, windows) = known_places(&rows, &[]);
        let seen: Vec<_> = apps
            .iter()
            .map(|a| (a.app.clone(), a.name.as_str(), a.count))
            .collect();
        assert_eq!(
            seen,
            vec![
                (id("com.example.chat"), "Chat", 4),
                (id("chat.exe"), "Chat", 5)
            ]
        );
        assert_eq!(
            lines(&windows),
            vec!["Anna | Chat | 1", "Team | Chat | 3", "Team | Chat | 5"]
        );
    }

    #[test]
    fn an_app_without_a_name_goes_by_its_id_and_one_without_an_id_by_its_name() {
        let rows = [
            row(Some(("com.example.quiet", "")), Some("One"), 1, 20),
            row(Some(("", " Named ")), Some("Two"), 1, 10),
        ];
        let (apps, _) = known_places(&rows, &[]);
        assert_eq!(apps[0].name, "com.example.quiet");
        assert_eq!(
            apps[1].app,
            ChosenApp::Name {
                name: "Named".to_string()
            }
        );
        assert_eq!(apps[1].name, "Named");
    }

    #[test]
    fn the_windows_stand_with_their_app_and_the_files_among_them() {
        let rows = [
            row(Some(LETTERS), Some("Overview"), 3, 10),
            row(Some(BROWSER), Some("Overview"), 2, 40),
            row(Some(BROWSER), Some("  "), 9, 50),
            row(None, None, 7, 60),
            row(None, Some("No app"), 1, 5),
            file("Interview.m4a", 2, 30),
            file("", 2, 70),
        ];
        let (apps, windows) = known_places(&rows, &[]);
        assert_eq!(apps.len(), 2);
        assert_eq!(
            lines(&windows),
            vec![
                "Overview | Browser | 2",
                "file: Interview.m4a | - | 2",
                "Overview | Letters | 3",
                "No app | - | 1",
            ]
        );
    }

    #[test]
    fn within_chosen_apps_only_their_windows_stand_and_no_file() {
        let rows = [
            row(Some(LETTERS), Some("Inbox"), 3, 10),
            row(Some(BROWSER), Some("Weather"), 2, 40),
            row(Some(("com.example.chat", "Chat")), Some("Team"), 1, 20),
            row(None, Some("No app"), 1, 5),
            file("Interview.m4a", 2, 30),
        ];
        let (apps, windows) = known_places(&rows, &[id(LETTERS.0)]);
        assert_eq!(lines(&windows), vec!["Inbox | Letters | 3"]);
        assert_eq!(apps.len(), 3, "the apps to choose stay all of them");
        let (_, windows) = known_places(&rows, &[id(LETTERS.0), id("com.example.chat")]);
        assert_eq!(
            lines(&windows),
            vec!["Team | Chat | 1", "Inbox | Letters | 3"]
        );
    }

    #[test]
    fn what_the_lists_give_matches_the_entries_it_was_counted_from() {
        let rows = [
            row(Some(("com.example.quiet", "")), Some(" One "), 1, 20),
            row(Some(("", "Named")), Some("Two"), 1, 10),
            row(None, Some("Three"), 1, 9),
            file("Notes.wav", 1, 8),
        ];
        let (apps, windows) = known_places(&rows, &[]);
        let is_app = |app: &ChosenApp, row: &PlaceRow| {
            app.is(row.app_id.as_deref(), row.app_name.as_deref())
        };
        for known in &apps {
            assert_eq!(rows.iter().filter(|row| is_app(&known.app, row)).count(), 1);
        }
        assert_eq!(windows.len(), 4);
        for known in &windows {
            let found = rows.iter().filter(|row| {
                known.window.is(
                    row.app_id.as_deref(),
                    row.app_name.as_deref(),
                    row.title.as_deref(),
                    row.file.as_deref(),
                )
            });
            assert_eq!(found.count(), 1, "{known:?}");
        }
    }
}
