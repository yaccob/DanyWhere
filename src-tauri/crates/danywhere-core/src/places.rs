//! DanyWhere: which window shows what, and the one way in which anything
//! outside a window asks it to show a place ([`open`]): the tray's menu,
//! macOS's menu bar, the windows' own keys, a button in the other window.
//!
//! - **The main window** has History, and with it the first setup and the
//!   screens that come once. While one of those shows, everything asked for
//!   brings the main window forward and nothing else ([`SetupScreens`]).
//! - **The manual window** has the user manual, so that a setting stays in
//!   sight while one reads about it (user, 2026-12-23).
//! - **The editor window** has the sheet one writes and dictates on
//!   (`crate::editor_sheet`).
//! - **The settings window** has all else.
//!
//! The latter three are made the first time somebody asks for them, and show
//! themselves as they were left where the ask names no page of theirs
//! ([`Place::as_left`]).
//!
//! A place asked for waits in [`AskedPlaces`] until its window takes it: a
//! window made for it right now has no page yet that could hear of it, nor
//! has one whose page is being loaded anew. The windows name their pages
//! themselves (`locationKey` in `src/lib/navigation.ts`), and what opens
//! there is theirs too ([`PlaceOpens`]); here a name only says whose page it
//! is.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_windows::AppWindow;
use crate::events::SignInProvider;

/// The windows' name for History, the main window's one page.
pub const HISTORY_KEY: &str = "history";

/// The windows' name for the user manual, the manual window's one page.
pub const MANUAL_KEY: &str = "manual";

/// The windows' name for the editor, the editor window's one page.
pub const EDITOR_KEY: &str = "editor";

/// A page something outside the windows asks for, by what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AskedPage {
    /// History.
    History,
    /// The settings, as they were left.
    Settings,
    /// Application settings › Server (`speech_server`).
    Server,
    /// History with the cursor in its search field.
    HistorySearch,
    /// The settings as they were left, with the cursor in their search field.
    SettingsSearch,
    /// The user manual's search, over the page one read last.
    ManualSearch,
    /// The editor as it was left, with its search open.
    EditorSearch,
    /// The user manual, where one read last.
    Manual,
    /// The editor, as it was left.
    Editor,
    /// About.
    About,
    /// About with "Report a Problem" open.
    ReportProblem,
}

/// What opens at a place one window asks the other for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PlaceOpens {
    /// The user manual at this chapter (`MANUAL_PAGES` in
    /// `src/lib/manual.ts`).
    ManualChapter(String),
    /// The manual's search with this typed in it.
    ManualSearch(String),
    /// The questions of the setup of post-processing.
    PostProcessQuestions,
    /// A new sign-in with this provider.
    SignInAgain(SignInProvider),
    /// Debug: this step of the first setup, inert, in the main window.
    SetupPreview(String),
    /// Debug: the first setup from its beginning, in the main window.
    RunSetup,
    /// Debug: the screen that updates a retired model, in the main window.
    RunModelMigration,
}

/// A place of a window that is to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Place {
    /// A page asked for from outside the windows.
    Page(AskedPage),
    /// The group "Pieces" of the defaults, with this collected piece whole;
    /// an empty id for the group alone.
    Piece(String),
    /// A page one window asks for by the windows' own name for it, and what
    /// opens there.
    Named {
        page: String,
        opens: Option<PlaceOpens>,
    },
}

impl Place {
    /// The window that shows it.
    pub fn window(&self) -> AppWindow {
        match self {
            Place::Page(AskedPage::History | AskedPage::HistorySearch) => AppWindow::Main,
            Place::Named { page, .. } if page == HISTORY_KEY => AppWindow::Main,
            Place::Page(AskedPage::Manual | AskedPage::ManualSearch) => AppWindow::Manual,
            Place::Named { page, .. } if page == MANUAL_KEY => AppWindow::Manual,
            Place::Page(AskedPage::Editor | AskedPage::EditorSearch) => AppWindow::Editor,
            Place::Named { page, .. } if page == EDITOR_KEY => AppWindow::Editor,
            Place::Page(_) | Place::Piece(_) | Place::Named { .. } => AppWindow::Settings,
        }
    }

    /// The window is to come as it was left: nothing in it is asked for.
    fn as_left(&self) -> bool {
        match self {
            Place::Page(AskedPage::Settings | AskedPage::Manual | AskedPage::Editor) => true,
            Place::Named { page, opens: None } => page == MANUAL_KEY || page == EDITOR_KEY,
            _ => false,
        }
    }
}

/// A place a window is asked for, as the window takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AskedPlace {
    pub place: Place,
    /// The window was on the screen as it was asked: what lay over its page
    /// was seen, "What's New" say, which then gives way to the place.
    pub window_was_shown: bool,
}

/// The places asked for and not shown yet, the last one of each window.
#[derive(Debug, Default)]
pub struct AskedPlaces(Mutex<BTreeMap<AppWindow, AskedPlace>>);

impl AskedPlaces {
    fn asked(&self) -> std::sync::MutexGuard<'_, BTreeMap<AppWindow, AskedPlace>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands `window` the place it was asked for, once.
    pub fn take(&self, window: AppWindow) -> Option<AskedPlace> {
        self.asked().remove(&window)
    }
}

/// Whether the main window shows a screen of the first setup, or one of
/// those that come once, in its page's place: its own word, and until it
/// said it whether the first setup is finished, so that a page that never
/// comes up doesn't keep the settings away.
#[derive(Debug, Default)]
pub struct SetupScreens(Mutex<Option<bool>>);

impl SetupScreens {
    fn told(&self) -> std::sync::MutexGuard<'_, Option<bool>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The main window says that such a screen shows, or none.
    pub fn tell(&self, shows: bool) {
        *self.told() = Some(shows);
    }

    /// The main window's page is being loaded anew: its word is over.
    pub fn page_gone(&self) {
        *self.told() = None;
    }

    pub fn show(&self, setup_finished: bool) -> bool {
        self.told().unwrap_or(!setup_finished)
    }
}

/// The app's windows as [`open`] needs them.
pub trait Windows {
    /// A screen of the setup shows ([`SetupScreens`]).
    fn setup_shows(&self) -> bool;
    /// `window` is on the screen now, not minimized.
    fn shows(&self, window: AppWindow) -> bool;
    /// Shows `window` in front, with the focus, as it is; any but the main
    /// one is made where there is none yet.
    fn bring_forward(&self, window: AppWindow);
    /// Tells `window` that a place waits for it ([`AskedPlaces::take`]).
    fn tell(&self, window: AppWindow);
    /// The places that wait.
    fn places(&self) -> &AskedPlaces;
}

/// Shows `place` in the window it belongs to, in front.
pub fn open(app: &(impl Windows + ?Sized), place: Place) {
    if app.setup_shows() {
        app.bring_forward(AppWindow::Main);
        return;
    }
    let window = place.window();
    if !place.as_left() {
        // Before the window comes: one made for it finds the place there.
        let asked = AskedPlace {
            place,
            window_was_shown: app.shows(window),
        };
        app.places().asked().insert(window, asked);
        app.tell(window);
    }
    app.bring_forward(window);
}

/// The window a sign-in in the browser comes back to: the setup's own, else
/// the settings, whose pages sign in.
pub fn signs_in(setup_shows: bool) -> AppWindow {
    if setup_shows {
        AppWindow::Main
    } else {
        AppWindow::Settings
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The app's windows; notes what they are asked, in order.
    #[derive(Default)]
    pub(crate) struct Fake {
        pub(crate) setup: bool,
        /// The windows on the screen.
        pub(crate) on_screen: Vec<AppWindow>,
        places: AskedPlaces,
        did: RefCell<Vec<String>>,
    }

    impl Fake {
        /// What came of everything asked so far: the windows brought
        /// forward, and the places left for them.
        pub(crate) fn did(self) -> Vec<String> {
            let mut did = self.did.into_inner();
            for window in AppWindow::ALL {
                if let Some(AskedPlace { place, .. }) = self.places.take(window) {
                    did.push(format!("{} shows {place:?}", window.label()));
                }
            }
            did
        }
    }

    impl Windows for Fake {
        fn setup_shows(&self) -> bool {
            self.setup
        }
        fn shows(&self, window: AppWindow) -> bool {
            self.on_screen.contains(&window)
        }
        fn bring_forward(&self, window: AppWindow) {
            self.did
                .borrow_mut()
                .push(format!("front {}", window.label()));
        }
        fn tell(&self, window: AppWindow) {
            assert!(
                self.places.asked().contains_key(&window),
                "a window told finds its place"
            );
            self.did
                .borrow_mut()
                .push(format!("tell {}", window.label()));
        }
        fn places(&self) -> &AskedPlaces {
            &self.places
        }
    }

    fn opened(place: Place) -> Vec<String> {
        let app = Fake::default();
        open(&app, place);
        app.did()
    }

    fn named(page: &str) -> Place {
        Place::Named {
            page: page.to_string(),
            opens: None,
        }
    }

    fn chapter(slug: &str) -> Place {
        Place::Named {
            page: "manual".into(),
            opens: Some(PlaceOpens::ManualChapter(slug.into())),
        }
    }

    #[test]
    fn history_is_the_main_window_s_the_manual_its_own_and_all_else_the_settings() {
        for page in [AskedPage::History, AskedPage::HistorySearch] {
            assert_eq!(Place::Page(page).window(), AppWindow::Main, "{page:?}");
        }
        for page in [
            AskedPage::Settings,
            AskedPage::SettingsSearch,
            AskedPage::Server,
            AskedPage::About,
            AskedPage::ReportProblem,
        ] {
            assert_eq!(Place::Page(page).window(), AppWindow::Settings, "{page:?}");
        }
        assert_eq!(Place::Piece("piece_1".into()).window(), AppWindow::Settings);
        assert_eq!(named("history").window(), AppWindow::Main);
        assert_eq!(Place::Page(AskedPage::Manual).window(), AppWindow::Manual);
        assert_eq!(
            Place::Page(AskedPage::ManualSearch).window(),
            AppWindow::Manual
        );
        assert_eq!(named("manual").window(), AppWindow::Manual);
        assert_eq!(
            Place::Page(AskedPage::EditorSearch).window(),
            AppWindow::Editor
        );
        assert_eq!(chapter("features/").window(), AppWindow::Manual);
        for page in [
            "defaults/general",
            "profiles",
            "profile/history/models",
            "application/storage",
            "about",
        ] {
            assert_eq!(named(page).window(), AppWindow::Settings, "{page}");
        }
    }

    #[test]
    fn the_place_waits_before_its_window_comes() {
        assert_eq!(
            opened(Place::Page(AskedPage::Server)),
            [
                "tell settings",
                "front settings",
                "settings shows Page(Server)"
            ]
        );
        assert_eq!(
            opened(Place::Page(AskedPage::HistorySearch)),
            ["tell main", "front main", "main shows Page(HistorySearch)"]
        );
    }

    /// Whatever page they were left at, and General in a window just made.
    #[test]
    fn the_settings_come_as_they_were_left() {
        assert_eq!(opened(Place::Page(AskedPage::Settings)), ["front settings"]);
    }

    /// The menu's, the tray's and the footer's "Manual", and its key.
    #[test]
    fn the_manual_comes_where_one_read_last_unless_a_chapter_is_asked_for() {
        for place in [Place::Page(AskedPage::Manual), named("manual")] {
            assert_eq!(opened(place), ["front manual"]);
        }
        assert_eq!(
            opened(chapter("features/"))[..2],
            ["tell manual", "front manual"]
        );
        // Whatever is asked of the manual, the settings stay as they are.
        let app = Fake::default();
        open(&app, named("application/server"));
        open(&app, chapter("features/"));
        let taken = app.places().take(AppWindow::Settings).unwrap();
        assert_eq!(taken.place, named("application/server"));
        let taken = app.places().take(AppWindow::Manual).unwrap();
        assert_eq!(taken.place, chapter("features/"));
    }

    /// Its page stays as it was left, but the word is to be looked for.
    #[test]
    fn a_word_looked_for_in_the_manual_waits_for_its_window() {
        let place = Place::Named {
            page: "manual".into(),
            opens: Some(PlaceOpens::ManualSearch("printer".into())),
        };
        assert_eq!(place.window(), AppWindow::Manual);
        assert_eq!(opened(place)[..2], ["tell manual", "front manual"]);
    }

    /// With its text and the cursor where they were, whether it is open
    /// already or not.
    #[test]
    fn the_editor_comes_as_it_was_left() {
        for place in [Place::Page(AskedPage::Editor), named("editor")] {
            assert_eq!(opened(place), ["front editor"]);
        }
    }

    #[test]
    fn a_window_gets_its_place_once_and_the_last_one_asked_for() {
        let app = Fake::default();
        open(&app, named("application/server"));
        open(&app, named("application/storage"));
        open(&app, named("history"));
        let taken = app.places().take(AppWindow::Settings).unwrap();
        assert_eq!(taken.place, named("application/storage"));
        assert_eq!(app.places().take(AppWindow::Settings), None);
        let taken = app.places().take(AppWindow::Main).unwrap();
        assert_eq!(taken.place, named("history"));
    }

    /// As the asked window was then, not the other one.
    #[test]
    fn a_window_hears_whether_it_was_on_the_screen_as_it_was_asked() {
        for on_screen in [vec![], vec![AppWindow::Main], vec![AppWindow::Settings]] {
            let app = Fake {
                on_screen: on_screen.clone(),
                ..Fake::default()
            };
            open(&app, Place::Page(AskedPage::History));
            open(&app, Place::Page(AskedPage::Server));
            for window in [AppWindow::Main, AppWindow::Settings] {
                let asked = app.places().take(window).unwrap();
                assert_eq!(
                    asked.window_was_shown,
                    on_screen.contains(&window),
                    "{window:?} of {on_screen:?}"
                );
            }
        }
    }

    #[test]
    fn while_the_setup_shows_only_the_main_window_comes() {
        for place in [
            Place::Page(AskedPage::Settings),
            Place::Page(AskedPage::Server),
            Place::Page(AskedPage::HistorySearch),
            Place::Page(AskedPage::Manual),
            Place::Page(AskedPage::Editor),
            chapter("features/"),
            named("about"),
        ] {
            let app = Fake {
                setup: true,
                ..Fake::default()
            };
            open(&app, place.clone());
            assert_eq!(app.did(), ["front main"], "{place:?}");
        }
    }

    #[test]
    fn whether_the_setup_shows_is_the_main_window_s_word_once_it_said_it() {
        let screens = SetupScreens::default();
        assert!(screens.show(false), "a new installation");
        assert!(!screens.show(true), "its page never came up");
        screens.tell(true);
        assert!(screens.show(true), "a screen that comes once");
        screens.tell(false);
        assert!(!screens.show(false), "the setup was left (Debug)");
        screens.page_gone();
        assert!(screens.show(false));
        assert!(!screens.show(true));
    }

    #[test]
    fn a_sign_in_comes_back_to_the_window_it_began_in() {
        assert_eq!(signs_in(true), AppWindow::Main);
        assert_eq!(signs_in(false), AppWindow::Settings);
    }

    /// As the windows read them (`src/bindings.ts`).
    #[test]
    fn the_places_are_written_by_their_names() {
        for (place, json) in [
            (
                Place::Page(AskedPage::HistorySearch),
                r#"{"kind":"page","value":"history_search"}"#,
            ),
            (
                Place::Piece("piece_1".into()),
                r#"{"kind":"piece","value":"piece_1"}"#,
            ),
            (
                Place::Named {
                    page: "manual".into(),
                    opens: Some(PlaceOpens::ManualChapter("features/history".into())),
                },
                r#"{"kind":"named","value":{"page":"manual","opens":{"kind":"manual_chapter","value":"features/history"}}}"#,
            ),
            (
                Place::Named {
                    page: "defaults/postprocessing".into(),
                    opens: Some(PlaceOpens::PostProcessQuestions),
                },
                r#"{"kind":"named","value":{"page":"defaults/postprocessing","opens":{"kind":"post_process_questions"}}}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&place).unwrap(), json);
            assert_eq!(serde_json::from_str::<Place>(json).unwrap(), place);
        }
    }
}
