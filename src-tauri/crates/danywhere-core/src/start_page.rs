//! DanyWhere: which windows show after DanyWhere starts: the main window
//! with History, or with it the settings window at its page where that was
//! open when DanyWhere ended (`start_page`, user, 2026-12-22 and
//! 2026-12-23). The start of the app is meant, not a window coming back
//! while DanyWhere runs (`crate::app_windows::brought_back`).
//!
//! The windows name their pages themselves (`locationKey` in
//! `src/lib/navigation.ts`, such as `application/server`). Kept is one of
//! those names (`last_shown_page`), and only while the start asks for it:
//! the settings window's page while that is open, else History's
//! ([`SettingsWindow`]). It is what the one window of before kept, so its
//! settings file means the same, and a version from before opens its window
//! at that page. A page that is gone when the app starts (a deleted
//! profile's, say) gives way to the settings' first one, which the window
//! decides (`startLocation`), since it knows its pages.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::places::HISTORY_KEY;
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

/// The settings window as the next start is to find it: whether it is open
/// and the page it shows.
#[derive(Debug, Default)]
pub struct SettingsWindow(Mutex<Shown>);

#[derive(Debug, Default)]
struct Shown {
    open: bool,
    page: Option<String>,
}

impl SettingsWindow {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window shows `page` now.
    pub fn page(&self, page: &str) {
        self.shown().page = Some(page.to_string());
    }

    /// The window opened, or was closed.
    pub fn opened(&self, open: bool) {
        self.shown().open = open;
    }

    /// The page the next start is to show now, where `kept` is kept so far:
    /// a window that hasn't said its page yet is about to open at that one.
    fn now(&self, kept: Option<&str>) -> String {
        let shown = self.shown();
        match (&shown.page, shown.open) {
            (_, false) => HISTORY_KEY,
            (Some(page), true) => page,
            (None, true) => kept
                .filter(|page| *page != HISTORY_KEY)
                .unwrap_or(FIRST_PAGE),
        }
        .to_string()
    }

    /// Keeps the window as it is now for the next start, where the start
    /// asks for it. Off the main thread: it writes the settings.
    pub fn keep(&self, access: &(impl SettingsAccess + ?Sized)) -> Result<(), String> {
        let settings = settings_access::read(access);
        let kept = settings.last_shown_page.as_deref();
        if settings.start_page != StartPage::LastShown || kept == Some(self.now(kept).as_str()) {
            return Ok(());
        }
        settings_access::update(access, |settings| {
            // Asked once more under the settings' lock: of two changes at
            // once the later one stays.
            settings.last_shown_page = Some(self.now(settings.last_shown_page.as_deref()));
            Ok(())
        })
        .map(|_| ())
    }
}

/// Whether the start opens the settings window beside the main one.
pub fn opens_settings(settings: &AppSettings) -> bool {
    settings.start_page == StartPage::LastShown
        && settings
            .last_shown_page
            .as_deref()
            .is_some_and(|page| page != HISTORY_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_app::FakeApp;
    use crate::settings::{self, AppSettings};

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
        let window = SettingsWindow::default();
        window.opened(true);
        window.keep(&app).unwrap();
        assert_eq!(kept(&app).as_deref(), Some("defaults/general"), "just made");
        for page in ["application/server", "profile/profile_1795300000001/models"] {
            window.page(page);
            window.keep(&app).unwrap();
            assert_eq!(kept(&app).as_deref(), Some(page));
            assert!(opens_settings(&app.settings()), "it was open at the end");
        }
        window.opened(false);
        window.keep(&app).unwrap();
        assert_eq!(kept(&app).as_deref(), Some("history"));
        assert!(!opens_settings(&app.settings()));
        // Opened again it shows itself as it was left, and tells no page.
        window.opened(true);
        window.keep(&app).unwrap();
        assert_eq!(
            kept(&app).as_deref(),
            Some("profile/profile_1795300000001/models")
        );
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
            let window = SettingsWindow::default();
            window.opened(true);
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
        let window = SettingsWindow::default();
        window.opened(true);
        window.page("application/server");
        // The first read settles the settings and writes them.
        assert_eq!(kept(&app), None);
        let writes = app.file.writes();
        window.keep(&app).unwrap();
        assert_eq!(app.file.writes(), writes);
        assert_eq!(kept(&app), None);
        let mut settings = app.settings();
        settings.last_shown_page = Some("application/server".into());
        assert!(!opens_settings(&settings));
    }

    #[test]
    fn what_is_kept_already_writes_nothing_and_no_other_setting_changes() {
        let app = app_of_last_windows();
        let window = SettingsWindow::default();
        window.opened(true);
        window.page("about");
        window.keep(&app).unwrap();
        let writes = app.file.writes();
        window.keep(&app).unwrap();
        assert_eq!(app.file.writes(), writes);
        let mut before = app.settings();
        window.page("manual");
        window.keep(&app).unwrap();
        before.last_shown_page = Some("manual".into());
        assert_eq!(
            serde_json::to_value(app.settings()).unwrap(),
            serde_json::to_value(before).unwrap()
        );
    }

    /// The page the one window of before last showed: any but History was a
    /// page of the settings, which come back beside History then.
    #[test]
    fn a_page_the_one_window_kept_counts_as_the_window_that_has_it_now() {
        for (page, opens) in [
            (Some("application/server"), true),
            (Some("profile/profile_1795300000001/models"), true),
            (Some("manual"), true),
            (Some("history"), false),
            (None, false),
        ] {
            let mut store = store_without_them();
            store["start_page"] = "last_shown".into();
            store["last_shown_page"] = page.into();
            let read: AppSettings = serde_json::from_value(store).unwrap();
            assert_eq!(read.start_page, StartPage::LastShown);
            assert_eq!(opens_settings(&read), opens, "{page:?}");
        }
    }
}
