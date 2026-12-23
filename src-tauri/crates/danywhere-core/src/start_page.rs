//! DanyWhere: what the window shows after DanyWhere starts: History, or the
//! page it last showed (`start_page`, user, 2026-12-22). The start of the
//! app is meant, not the window coming back while DanyWhere runs: a window
//! that comes back (the Dock, the tray's icon on Windows, a second start) shows what it last
//! showed, whatever is chosen here.
//!
//! The window names its pages itself (`locationKey` in
//! `src/lib/navigation.ts`, such as `application/server`); here the last one
//! is only kept (`last_shown_page`), and the window asks for that only while
//! the start is to show it. A page that is gone when the app starts (a
//! deleted profile's, say) gives way to History, which the window decides
//! (`startLocation`), since it knows its pages.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::settings_access::{self, SettingsAccess};

/// What the window shows after DanyWhere starts.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartPage {
    /// History, the app's first page.
    #[default]
    History,
    /// The page the window last showed, also before the app was quit.
    LastShown,
}

/// Keeps `page` as the page the window last showed, for the next start.
/// Writes nothing where it is kept already.
pub fn note_shown(access: &(impl SettingsAccess + ?Sized), page: &str) -> Result<(), String> {
    if settings_access::read(access).last_shown_page.as_deref() == Some(page) {
        return Ok(());
    }
    settings_access::update(access, |settings| {
        settings.last_shown_page = Some(page.to_string());
        Ok(())
    })
    .map(|_| ())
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

    #[test]
    fn the_page_shown_is_kept_and_a_later_one_takes_its_place() {
        let app = app();
        note_shown(&app, "application/server").unwrap();
        assert_eq!(
            app.settings().last_shown_page.as_deref(),
            Some("application/server")
        );
        note_shown(&app, "profile/profile_1795300000001/models").unwrap();
        assert_eq!(
            app.settings().last_shown_page.as_deref(),
            Some("profile/profile_1795300000001/models")
        );
    }

    #[test]
    fn a_page_kept_already_writes_nothing() {
        let app = app();
        note_shown(&app, "about").unwrap();
        let writes = app.file.writes();
        note_shown(&app, "about").unwrap();
        assert_eq!(app.file.writes(), writes);
        note_shown(&app, "history").unwrap();
        assert!(app.file.writes() > writes, "another page is written");
    }

    #[test]
    fn it_changes_no_other_setting() {
        let app = app();
        note_shown(&app, "history").unwrap();
        let mut before = app.settings();
        note_shown(&app, "about").unwrap();
        before.last_shown_page = Some("about".into());
        assert_eq!(
            serde_json::to_value(app.settings()).unwrap(),
            serde_json::to_value(before).unwrap()
        );
    }
}
