//! DanyWhere: the app's own windows among everything it draws on the
//! screen, as values: whoever asks whether the person has DanyWhere in
//! front, or which window says something that is to be said once, asks here
//! instead of naming one window.
//!
//! The recording overlay is none of them: it shows over other applications
//! and never means that the person looks at DanyWhere.

/// The main window's label.
pub const MAIN: &str = "main";

/// The recording overlay's label.
pub const OVERLAY: &str = "recording_overlay";

/// Whether the window labelled `label` is one of the app's own.
pub fn is_own(label: &str) -> bool {
    label != OVERLAY
}

/// A window as the system shows it now; what the system doesn't tell
/// counts as not so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnWindow {
    pub label: String,
    /// On the screen: shown (not closed to the tray).
    pub visible: bool,
    pub minimized: bool,
    pub focused: bool,
}

impl OwnWindow {
    /// Open: it shows, or it is minimized, which macOS doesn't count as
    /// shown.
    fn open(&self) -> bool {
        is_own(&self.label) && (self.visible || self.minimized)
    }

    /// On the screen, also behind another application's window: the person
    /// could see what it shows. A minimized one isn't.
    pub fn on_screen(&self) -> bool {
        self.visible && !self.minimized
    }

    /// The person has this window in front: on the screen, with the focus.
    fn in_front(&self) -> bool {
        is_own(&self.label) && self.on_screen() && self.focused
    }
}

/// Whether the person has a window of the app's own in front.
pub fn in_front(windows: &[OwnWindow]) -> bool {
    windows.iter().any(OwnWindow::in_front)
}

/// Whether a window of the app's own is open, minimized or behind others
/// too.
pub fn any_open(windows: &[OwnWindow]) -> bool {
    windows.iter().any(OwnWindow::open)
}

/// [`any_open`] beside the window `label`, which is being closed.
pub fn any_open_beside(windows: &[OwnWindow], label: &str) -> bool {
    windows
        .iter()
        .any(|window| window.label != label && window.open())
}

/// The label of the one window that says what every window hears of and
/// the person is to read once: the one in front, else the main window.
pub fn telling(windows: &[OwnWindow]) -> &str {
    windows
        .iter()
        .find(|window| window.in_front())
        .map_or(MAIN, |window| window.label.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "settings";

    fn window(label: &str, visible: bool, minimized: bool, focused: bool) -> OwnWindow {
        OwnWindow {
            label: label.to_string(),
            visible,
            minimized,
            focused,
        }
    }

    /// Shown behind another application's window.
    fn behind(label: &str) -> OwnWindow {
        window(label, true, false, false)
    }

    fn front(label: &str) -> OwnWindow {
        window(label, true, false, true)
    }

    #[test]
    fn any_window_of_the_apps_own_counts_as_in_front() {
        assert!(!in_front(&[]), "no window");
        assert!(in_front(&[front(MAIN)]));
        assert!(!in_front(&[behind(MAIN)]));
        assert!(in_front(&[behind(MAIN), front(SETTINGS)]));
        assert!(in_front(&[
            window(MAIN, false, false, false),
            front(SETTINGS)
        ]));
        assert!(!in_front(&[behind(MAIN), behind(SETTINGS)]));
    }

    #[test]
    fn a_window_closed_to_the_tray_or_minimized_is_not_in_front() {
        for label in [MAIN, SETTINGS] {
            assert!(!in_front(&[window(label, false, false, true)]));
            assert!(!in_front(&[window(label, true, true, true)]));
        }
    }

    #[test]
    fn a_window_behind_others_is_on_the_screen_a_minimized_or_closed_one_not() {
        assert!(front(MAIN).on_screen());
        assert!(behind(MAIN).on_screen(), "covered");
        assert!(!window(MAIN, false, false, false).on_screen(), "closed");
        // macOS says of a minimized window that it isn't visible, Windows and
        // Linux may say that it is.
        assert!(!window(MAIN, false, true, false).on_screen());
        assert!(!window(MAIN, true, true, false).on_screen());
        assert!(!OwnWindow::default().on_screen(), "nothing known");
    }

    #[test]
    fn a_window_is_open_until_it_is_closed_minimized_or_not() {
        assert!(!any_open(&[]));
        assert!(any_open(&[behind(MAIN)]));
        assert!(any_open(&[window(MAIN, false, true, false)]), "minimized");
        assert!(!any_open(&[window(MAIN, false, false, false)]), "closed");
        assert!(!any_open(&[front(OVERLAY)]));
        assert!(!any_open_beside(&[front(MAIN), front(OVERLAY)], MAIN));
        assert!(any_open_beside(&[front(MAIN), behind(SETTINGS)], MAIN));
    }

    #[test]
    fn the_overlay_never_counts() {
        assert!(!is_own(OVERLAY));
        assert!(!in_front(&[behind(MAIN), front(OVERLAY)]));
        assert_eq!(telling(&[behind(MAIN), front(OVERLAY)]), MAIN);
    }

    #[test]
    fn one_window_tells_the_one_in_front_else_the_main_window() {
        assert_eq!(telling(&[]), MAIN);
        assert_eq!(telling(&[front(MAIN), behind(SETTINGS)]), MAIN);
        assert_eq!(telling(&[behind(MAIN), front(SETTINGS)]), SETTINGS);
        assert_eq!(telling(&[behind(MAIN), behind(SETTINGS)]), MAIN);
    }
}
