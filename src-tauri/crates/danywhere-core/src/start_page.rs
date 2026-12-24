//! DanyWhere: which windows show after DanyWhere starts: the main window
//! with History, or with it the settings window at its page and the manual
//! window and the editor where they were open when DanyWhere ended (`start_page`, user, 2026-12-22 and
//! 2026-12-23). The start of the app is meant, not a window coming back
//! while DanyWhere runs (`crate::app_windows::brought_back`).
//!
//! The windows name their pages themselves (`locationKey` in
//! `src/lib/navigation.ts`, such as `application/server`). Kept is one of
//! those names (`last_shown_page`), and only while the start asks for it:
//! the settings window's page while that is open, else History's
//! ([`WindowsOpen`]). It is what the one window of before kept, so its
//! settings file means the same, and a version from before opens its window
//! at that page. Whether the manual window and the editor were open
//! stands beside it (`last_shown_manual`, `last_shown_editor`). A page that is gone when the app starts (a deleted
//! profile's, say) gives way to the settings' first one, which the window
//! decides (`startLocation`), since it knows its pages.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_windows::AppWindow;
use crate::places::{EDITOR_KEY, HISTORY_KEY, MANUAL_KEY};
use crate::settings::AppSettings;
use crate::settings_access::{self, SettingsAccess};

/// The settings window's first page, by its name for it.
const FIRST_PAGE: &str = "defaults/general";

/// What shows after DanyWhere starts.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartPage {
    /// History, the app's first page.
    #[default]
    History,
    /// The windows that were open last, the settings at their last page.
    LastShown,
}

/// The windows beside the main one as the next start is to find them: which
/// are open, and the page the settings window shows.
#[derive(Debug, Default)]
pub struct WindowsOpen(Mutex<Shown>);

#[derive(Debug, Default)]
struct Shown {
    settings: bool,
    page: Option<String>,
    manual: bool,
    editor: bool,
}

/// What the settings keep of them (`last_shown_page`, `last_shown_manual`,
/// `last_shown_editor`).
type Kept = (Option<String>, bool, bool);

fn kept_in(settings: &AppSettings) -> Kept {
    (
        settings.last_shown_page.clone(),
        settings.last_shown_manual,
        settings.last_shown_editor,
    )
}

/// Whether `page` is one of the settings window's: neither another window's,
/// nor the manual, which was one of its pages once.
fn is_settings_page(page: &str) -> bool {
    page != HISTORY_KEY && page != MANUAL_KEY && page != EDITOR_KEY
}

impl WindowsOpen {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The settings window shows `page` now.
    pub fn page(&self, page: &str) {
        self.shown().page = Some(page.to_string());
    }

    /// `window` opened, or was closed; whether that is anything to keep
    /// ([`Self::keep`]). The main one always shows at a start, and nothing is
    /// kept because of it: it shows before the start has read which others
    /// were open.
    pub fn opened(&self, window: AppWindow, open: bool) -> bool {
        match window {
            AppWindow::Main => return false,
            AppWindow::Settings => self.shown().settings = open,
            AppWindow::Manual => self.shown().manual = open,
            AppWindow::Editor => self.shown().editor = open,
        }
        true
    }

    /// What the next start is to find, where `kept` is kept so far: a
    /// settings window that hasn't said its page yet is about to open at
    /// that one.
    fn now(&self, kept: &Kept) -> Kept {
        let shown = self.shown();
        let page = match (&shown.page, shown.settings) {
            (_, false) => HISTORY_KEY,
            (Some(page), true) => page,
            (None, true) => kept
                .0
                .as_deref()
                .filter(|page| is_settings_page(page))
                .unwrap_or(FIRST_PAGE),
        };
        (Some(page.to_string()), shown.manual, shown.editor)
    }

    /// Keeps the windows as they are now for the next start, where the start
    /// asks for it. Off the main thread: it writes the settings.
    pub fn keep(&self, access: &(impl SettingsAccess + ?Sized)) -> Result<(), String> {
        let settings = settings_access::read(access);
        let kept = kept_in(&settings);
        if settings.start_page != StartPage::LastShown || kept == self.now(&kept) {
            return Ok(());
        }
        settings_access::update(access, |settings| {
            // Asked once more under the settings' lock: of two changes at
            // once the later one stays.
            (
                settings.last_shown_page,
                settings.last_shown_manual,
                settings.last_shown_editor,
            ) = self.now(&kept_in(settings));
            Ok(())
        })
        .map(|_| ())
    }
}

/// The windows the start opens beside the main one, in this order.
pub fn opens(settings: &AppSettings) -> Vec<AppWindow> {
    if settings.start_page != StartPage::LastShown {
        return Vec::new();
    }
    let page = settings.last_shown_page.as_deref();
    // Kept while the manual was a page of the settings: it is what showed.
    let manual = settings.last_shown_manual || page == Some(MANUAL_KEY);
    [
        (page.is_some_and(is_settings_page), AppWindow::Settings),
        (manual, AppWindow::Manual),
        (settings.last_shown_editor, AppWindow::Editor),
    ]
    .into_iter()
    .filter_map(|(open, window)| open.then_some(window))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_app::FakeApp;
    use crate::settings::{self, AppSettings};
    use AppWindow::{Editor, Manual, Settings};

    fn app() -> FakeApp {
        FakeApp::with(&settings::get_default_settings())
    }

    /// A store of this version without the two values, as an update finds
    /// it.
    fn store_without_them() -> serde_json::Value {
        let mut store = serde_json::to_value(settings::get_default_settings()).unwrap();
        let map = store.as_object_mut().unwrap();
        assert!(map.remove("start_page").is_some());
        assert!(map.remove("last_shown_page").is_some());
        assert!(map.remove("last_shown_manual").is_some());
        assert!(map.remove("last_shown_editor").is_some());
        store
    }

    #[test]
    fn the_start_shows_history_out_of_the_box_and_in_a_store_from_before() {
        assert_eq!(
            settings::get_default_settings().start_page,
            StartPage::History
        );
        let read: AppSettings = serde_json::from_value(store_without_them()).unwrap();
        assert_eq!(read.start_page, StartPage::History);
        assert_eq!(read.last_shown_page, None);
        assert!(!read.last_shown_manual);
        assert!(!read.last_shown_editor);
    }

    #[test]
    fn the_choices_are_stored_by_their_names() {
        for (choice, name) in [
            (StartPage::History, "history"),
            (StartPage::LastShown, "last_shown"),
        ] {
            assert_eq!(serde_json::to_value(choice).unwrap(), name);
        }
    }

    /// The app whose start shows the windows open last.
    fn app_of_last_windows() -> FakeApp {
        let mut settings = settings::get_default_settings();
        settings.start_page = StartPage::LastShown;
        FakeApp::with(&settings)
    }

    fn kept(app: &FakeApp) -> Option<String> {
        app.settings().last_shown_page
    }

    #[test]
    fn the_settings_window_s_page_is_kept_while_it_is_open_and_history_once_it_is_closed() {
        let app = app_of_last_windows();
        let window = WindowsOpen::default();
        window.opened(Settings, true);
        window.keep(&app).unwrap();
        assert_eq!(kept(&app).as_deref(), Some("defaults/general"), "just made");
        for page in ["application/server", "profile/profile_1795300000001/models"] {
            window.page(page);
            window.keep(&app).unwrap();
            assert_eq!(kept(&app).as_deref(), Some(page));
            assert_eq!(opens(&app.settings()), [Settings], "it was open at the end");
        }
        window.opened(Settings, false);
        window.keep(&app).unwrap();
        assert_eq!(kept(&app).as_deref(), Some("history"));
        assert!(opens(&app.settings()).is_empty());
        // Opened again it shows itself as it was left, and tells no page.
        window.opened(Settings, true);
        window.keep(&app).unwrap();
        assert_eq!(
            kept(&app).as_deref(),
            Some("profile/profile_1795300000001/models")
        );
    }

    #[test]
    fn the_manual_comes_back_where_it_was_open_with_the_settings_or_alone() {
        let app = app_of_last_windows();
        let window = WindowsOpen::default();
        let at_start = |settings, manual| {
            window.opened(Settings, settings);
            window.opened(Manual, manual);
            window.keep(&app).unwrap();
            opens(&app.settings())
        };
        assert_eq!(at_start(false, true), [Manual]);
        assert_eq!(kept(&app).as_deref(), Some("history"));
        assert_eq!(at_start(true, true), [Settings, Manual]);
        assert_eq!(at_start(true, false), [Settings]);
        assert_eq!(at_start(false, false), []);
        // The main window shows first at a start, before the others are
        // read: nothing to keep.
        for open in [true, false] {
            assert!(!window.opened(AppWindow::Main, open));
            assert!(window.opened(Settings, false) && window.opened(Manual, false));
        }
        window.keep(&app).unwrap();
        assert_eq!(opens(&app.settings()), []);
    }

    #[test]
    fn the_editor_comes_back_where_it_was_open_last_in_front_of_the_others() {
        let app = app_of_last_windows();
        let window = WindowsOpen::default();
        for (others, editor, expected) in [
            (false, true, vec![Editor]),
            (true, true, vec![Settings, Manual, Editor]),
            (true, false, vec![Settings, Manual]),
        ] {
            window.opened(Settings, others);
            window.opened(Manual, others);
            assert!(window.opened(Editor, editor));
            window.keep(&app).unwrap();
            assert_eq!(opens(&app.settings()), expected);
        }
    }

    /// From when the manual was a page of theirs.
    #[test]
    fn settings_opened_where_the_manual_was_kept_begin_at_their_first_page() {
        let mut settings = settings::get_default_settings();
        settings.start_page = StartPage::LastShown;
        settings.last_shown_page = Some("manual".into());
        let app = FakeApp::with(&settings);
        let window = WindowsOpen::default();
        window.opened(Manual, true);
        window.opened(Settings, true);
        window.keep(&app).unwrap();
        assert_eq!(kept(&app).as_deref(), Some("defaults/general"));
        assert_eq!(opens(&app.settings()), [Settings, Manual]);
    }

    /// The window opens at the page kept, and reads it only once its page is
    /// loaded: shown before that, it must not replace it.
    #[test]
    fn a_window_just_made_leaves_the_page_kept_until_it_says_its_own() {
        for page in ["application/server", "profile/profile_1795300000001/models"] {
            let mut settings = settings::get_default_settings();
            settings.start_page = StartPage::LastShown;
            settings.last_shown_page = Some(page.into());
            let app = FakeApp::with(&settings);
            let window = WindowsOpen::default();
            window.opened(Settings, true);
            window.keep(&app).unwrap();
            assert_eq!(kept(&app).as_deref(), Some(page), "not drawn yet");
            window.page("about");
            window.keep(&app).unwrap();
            assert_eq!(kept(&app).as_deref(), Some("about"));
        }
    }

    #[test]
    fn where_the_start_shows_history_nothing_is_written_and_no_settings_open() {
        let app = app();
        let window = WindowsOpen::default();
        window.opened(Settings, true);
        window.opened(Manual, true);
        window.page("application/server");
        // The first read settles the settings and writes them.
        assert_eq!(kept(&app), None);
        let writes = app.file.writes();
        window.keep(&app).unwrap();
        assert_eq!(app.file.writes(), writes);
        assert_eq!(kept(&app), None);
        let mut settings = app.settings();
        settings.last_shown_page = Some("application/server".into());
        settings.last_shown_manual = true;
        assert!(opens(&settings).is_empty());
    }

    #[test]
    fn what_is_kept_already_writes_nothing_and_no_other_setting_changes() {
        let app = app_of_last_windows();
        let window = WindowsOpen::default();
        window.opened(Settings, true);
        window.page("about");
        window.keep(&app).unwrap();
        let writes = app.file.writes();
        window.keep(&app).unwrap();
        assert_eq!(app.file.writes(), writes);
        let mut before = app.settings();
        window.page("profiles");
        window.keep(&app).unwrap();
        before.last_shown_page = Some("profiles".into());
        assert_eq!(
            serde_json::to_value(app.settings()).unwrap(),
            serde_json::to_value(before).unwrap()
        );
    }

    /// The page the one window of before last showed: any but History was a
    /// page of the settings, which come back beside History then.
    #[test]
    fn a_page_the_one_window_kept_counts_as_the_window_that_has_it_now() {
        for (page, windows) in [
            (Some("application/server"), vec![Settings]),
            (Some("profile/profile_1795300000001/models"), vec![Settings]),
            (Some("manual"), vec![Manual]),
            (Some("history"), vec![]),
            (None, vec![]),
        ] {
            let mut store = store_without_them();
            store["start_page"] = "last_shown".into();
            store["last_shown_page"] = page.into();
            let read: AppSettings = serde_json::from_value(store).unwrap();
            assert_eq!(read.start_page, StartPage::LastShown);
            assert_eq!(opens(&read), windows, "{page:?}");
        }
    }
}
