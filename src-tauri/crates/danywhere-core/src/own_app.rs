//! DanyWhere itself as the application a dictation goes into: with one of
//! its own windows in front it is an application like any other (user,
//! 2026-12-23), so History names it and the window's title, and a profile
//! can be assigned to it.
//!
//! macOS and Windows say themselves that DanyWhere is in front, Linux names
//! no application at all; the app knows its own windows everywhere, without
//! a permission of the system. So it answers for itself through [`OwnApp`],
//! and the platform's `window_capture` asks it wherever the system names
//! DanyWhere, on Linux always: DanyWhere is in front while a window of its
//! own has the focus, not with its process alone in front.

/// DanyWhere as an application in front.
pub trait OwnApp: Send + Sync {
    /// The id it goes by among the applications: the bundle id, on Windows
    /// the program's file name, on Linux the bundle's identifier.
    fn id(&self) -> String;

    /// The name people know it by.
    fn name(&self) -> String;

    /// Whether one of its own windows has the focus, never the recording
    /// overlay. Waits for no window.
    fn in_front(&self) -> bool;

    /// The title of its window that has the focus, as the window has it.
    /// May wait for the main thread.
    fn window_title(&self) -> Option<String>;
}

/// `title` of a window of DanyWhere's own as History keeps it: as it is,
/// since DanyWhere puts no counter and no sign of a state into its titles,
/// so nothing is taken off as from another application's
/// (`dictation_context::clean_window_title`), "Trip (2026)" say. `None`
/// for one that says no more than `app_name`, as the main window's does.
pub fn own_window_title(title: &str, app_name: &str) -> Option<String> {
    let title = title.trim();
    (!title.is_empty() && !title.eq_ignore_ascii_case(app_name.trim())).then(|| title.to_string())
}

/// An [`OwnApp`] for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::OwnApp;

    pub const ID: &str = "com.yaccob.danywhere";

    /// "DanyWhere", with a window titled `front` in front, or none.
    #[derive(Debug, Clone, Default)]
    pub struct FixedOwnApp {
        pub front: Option<String>,
    }

    impl FixedOwnApp {
        pub fn in_front(title: &str) -> Self {
            Self {
                front: Some(title.to_string()),
            }
        }
    }

    impl OwnApp for FixedOwnApp {
        fn id(&self) -> String {
            ID.to_string()
        }

        fn name(&self) -> String {
            "DanyWhere".to_string()
        }

        fn in_front(&self) -> bool {
            self.front.is_some()
        }

        fn window_title(&self) -> Option<String> {
            self.front.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_of_its_own_stays_as_it_is() {
        for title in [
            "Settings – DanyWhere",
            "Einstellungen",
            "Trip (2026)",
            "(3) Mail",
            "* Draft",
            "– – –",
            "DanyWhere notes",
        ] {
            assert_eq!(own_window_title(title, "DanyWhere").as_deref(), Some(title));
        }
        assert_eq!(
            own_window_title("  Mail to Anna ", "DanyWhere").as_deref(),
            Some("Mail to Anna")
        );
    }

    #[test]
    fn a_title_that_only_names_the_app_is_none() {
        for title in ["", "  ", "DanyWhere", "danywhere", " DanyWhere "] {
            assert_eq!(own_window_title(title, "DanyWhere"), None, "{title:?}");
        }
        assert_eq!(own_window_title("DanyWhere Dev", "DanyWhere Dev"), None);
    }
}
