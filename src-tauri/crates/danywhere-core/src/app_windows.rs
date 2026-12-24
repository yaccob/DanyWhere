//! DanyWhere: the app's own windows among everything it draws on the
//! screen, as values: whoever asks whether the person has DanyWhere in
//! front, or which window says something that is to be said once, asks here
//! instead of naming one window.
//!
//! The recording overlay is none of them: it shows over other applications
//! and never means that the person looks at DanyWhere.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The main window's label: History.
pub const MAIN: &str = "main";

/// The settings window's label.
pub const SETTINGS: &str = "settings";

/// The manual window's label.
pub const MANUAL: &str = "manual";

/// The editor window's label.
pub const EDITOR: &str = "editor";

/// The recording overlay's label.
pub const OVERLAY: &str = "recording_overlay";

/// A window of the app's own that a person opens: the main window shows
/// History, the manual window the user manual, the editor window the sheet
/// one writes on (`crate::editor_sheet`), the settings window everything else
/// (`crate::places`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AppWindow {
    Main,
    Settings,
    Manual,
    Editor,
}

impl AppWindow {
    pub const ALL: [AppWindow; 4] = [
        AppWindow::Main,
        AppWindow::Settings,
        AppWindow::Manual,
        AppWindow::Editor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppWindow::Main => MAIN,
            AppWindow::Settings => SETTINGS,
            AppWindow::Manual => MANUAL,
            AppWindow::Editor => EDITOR,
        }
    }

    /// The window `label` names, if it is one a person opens.
    pub fn of(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|window| window.label() == label)
    }
}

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

/// Which windows come to the front, one after the other, so that the last
/// of them has the focus, when the person asks for DanyWhere and for no
/// window of it (the Dock, a second start, Windows' click on the tray's
/// icon): those that are open, each as it is, `last` (the one last in
/// front) behind the others. One minimized stays so beside another that
/// shows. With every window closed the main window, whichever was closed
/// last (user, 2026-12-23).
pub fn brought_back(windows: &[OwnWindow], last: &str) -> Vec<AppWindow> {
    let open: Vec<&OwnWindow> = windows.iter().filter(|window| window.open()).collect();
    let any_shows = open.iter().any(|window| !window.minimized);
    let mut back: Vec<AppWindow> = open
        .into_iter()
        .filter(|window| !(any_shows && window.minimized))
        .filter_map(|window| AppWindow::of(&window.label))
        .collect();
    back.sort_by_key(|window| (window.label() == last, *window));
    if back.is_empty() {
        back.push(AppWindow::Main);
    }
    back
}

/// Which window of the app's own is in front and which are open, as each
/// change was told: whoever asks here waits for no window, as a dictation that
/// raises a notice must not (asking a window waits for the main thread).
#[derive(Debug, Default)]
pub struct WindowInFront(Mutex<Front>);

#[derive(Debug, Default)]
struct Front {
    now: Option<String>,
    /// The one that lost the focus, until it is closed or another gets it.
    left: Option<String>,
    last: Option<String>,
    open: BTreeSet<String>,
}

impl WindowInFront {
    fn front(&self) -> MutexGuard<'_, Front> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window `label` got the focus, or lost it.
    pub fn focused(&self, label: &str, focused: bool) {
        if !is_own(label) {
            return;
        }
        let mut front = self.front();
        if focused {
            front.now = Some(label.to_string());
            front.left = None;
            front.last = front.now.clone();
            front.open.insert(label.to_string());
        } else if front.now.as_deref() == Some(label) {
            front.left = front.now.take();
        }
    }

    /// The window `label` shows now, in front or not.
    pub fn shown(&self, label: &str) {
        if is_own(label) {
            self.front().open.insert(label.to_string());
        }
    }

    /// The window `label` was taken off the screen, which not every system
    /// tells as a focus lost.
    pub fn hidden(&self, label: &str) {
        self.focused(label, false);
        let mut front = self.front();
        front.open.remove(label);
        if front.left.as_deref() == Some(label) {
            front.left = None;
        }
    }

    /// Whether the window `label` is in front now.
    pub fn is(&self, label: &str) -> bool {
        self.front().now.as_deref() == Some(label)
    }

    /// The label of the window the person works in: the one in front now,
    /// or the one that lost the focus last and is still open where
    /// `focus_kept` says that the system's keyboard focus never left the
    /// app. X11 tells a window of a focus lost for as long as the key of a
    /// system-wide shortcut is held down, though the person went nowhere.
    /// `focus_kept` is asked only then, without this one's lock.
    pub fn worked_in(&self, focus_kept: impl FnOnce() -> bool) -> Option<String> {
        let left = {
            let front = self.front();
            if front.now.is_some() {
                return front.now.clone();
            }
            front.left.clone()?
        };
        focus_kept().then_some(left)
    }

    /// The label of the one window that says what every window hears of and
    /// the person is to read once: the one in front, else the main window,
    /// or, while that is closed, the settings, the manual, the editor, in
    /// this order.
    pub fn telling(&self) -> String {
        let front = self.front();
        if let Some(now) = &front.now {
            return now.clone();
        }
        AppWindow::ALL
            .into_iter()
            .map(AppWindow::label)
            .find(|label| front.open.contains(*label))
            .unwrap_or(MAIN)
            .to_string()
    }

    /// The label of the window that is in front now, if one of the app's own
    /// is.
    pub fn now(&self) -> Option<String> {
        self.front().now.clone()
    }

    /// The label of the window that was in front last, in front or not.
    pub fn last(&self) -> String {
        self.front()
            .last
            .clone()
            .unwrap_or_else(|| MAIN.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let kept = WindowInFront::default();
        kept.focused(OVERLAY, true);
        assert_eq!(kept.telling(), MAIN);
        assert_eq!(kept.last(), MAIN);
    }

    #[test]
    fn one_window_tells_the_one_in_front_else_the_main_window() {
        let kept = WindowInFront::default();
        assert_eq!(kept.telling(), MAIN, "none was in front yet");
        kept.focused(SETTINGS, true);
        assert_eq!(kept.telling(), SETTINGS);
        // The system may tell the window that got the focus before the one
        // that lost it.
        kept.focused(MAIN, true);
        kept.focused(SETTINGS, false);
        assert_eq!(kept.telling(), MAIN);
        kept.focused(SETTINGS, true);
        kept.focused(MAIN, false);
        assert_eq!(kept.telling(), SETTINGS);
        assert!(kept.is(SETTINGS) && !kept.is(MAIN));
        assert_eq!(kept.now().as_deref(), Some(SETTINGS));
        kept.focused(SETTINGS, false);
        assert_eq!(kept.now(), None);
        assert_eq!(kept.telling(), MAIN, "another application is in front");
    }

    #[test]
    fn a_window_taken_off_the_screen_tells_nothing_more() {
        let kept = WindowInFront::default();
        kept.focused(SETTINGS, true);
        kept.hidden(SETTINGS);
        assert_eq!(kept.telling(), MAIN);
        assert_eq!(kept.last(), SETTINGS);
    }

    #[test]
    fn behind_another_application_the_window_that_is_open_tells() {
        // The main window was closed, the settings are open.
        let kept = WindowInFront::default();
        kept.shown(MAIN);
        kept.shown(SETTINGS);
        kept.focused(SETTINGS, true);
        kept.hidden(MAIN);
        kept.focused(SETTINGS, false);
        assert_eq!(kept.telling(), SETTINGS);

        // Opened again it tells, as with both open.
        kept.shown(MAIN);
        assert_eq!(kept.telling(), MAIN);
        kept.hidden(SETTINGS);
        assert_eq!(kept.telling(), MAIN);
        kept.hidden(MAIN);
        assert_eq!(kept.telling(), MAIN, "every window is closed");
    }

    /// X11: the key of a shortcut goes down in the settings, whose window
    /// hears of a focus lost until the key is up again; the X server says
    /// that the focus never left.
    #[test]
    fn a_shortcuts_key_held_down_doesnt_take_the_person_out_of_the_window() {
        for label in [MAIN, SETTINGS, MANUAL] {
            let kept = WindowInFront::default();
            kept.focused(label, true);
            kept.focused(label, false);
            assert!(!kept.is(label));
            assert_eq!(kept.worked_in(|| true).as_deref(), Some(label));
            // The person went to another application.
            assert_eq!(kept.worked_in(|| false), None);
            kept.focused(label, true);
            assert_eq!(
                kept.worked_in(|| unreachable!("asked with a window in front"))
                    .as_deref(),
                Some(label)
            );
        }
    }

    #[test]
    fn a_window_closed_or_left_for_another_isnt_worked_in() {
        let kept = WindowInFront::default();
        let nobody = || -> bool { unreachable!("asked without a window that lost the focus") };
        assert_eq!(kept.worked_in(nobody), None, "none was in front yet");
        kept.focused(SETTINGS, true);
        kept.hidden(SETTINGS);
        assert_eq!(kept.worked_in(nobody), None, "closed in front");
        kept.focused(SETTINGS, true);
        kept.focused(SETTINGS, false);
        kept.hidden(SETTINGS);
        assert_eq!(kept.worked_in(nobody), None, "closed behind another");
        // The system tells the window that got the focus first, or last.
        kept.focused(MAIN, true);
        kept.focused(SETTINGS, true);
        kept.focused(MAIN, false);
        assert_eq!(kept.worked_in(nobody).as_deref(), Some(SETTINGS));
        kept.focused(SETTINGS, false);
        kept.focused(MAIN, true);
        assert_eq!(kept.worked_in(nobody).as_deref(), Some(MAIN));
        kept.focused(MAIN, false);
        kept.focused(OVERLAY, true);
        assert_eq!(kept.worked_in(|| true).as_deref(), Some(MAIN));
    }

    #[test]
    fn a_window_only_ever_seen_in_front_counts_as_open() {
        let kept = WindowInFront::default();
        kept.focused(SETTINGS, true);
        kept.focused(SETTINGS, false);
        assert_eq!(kept.telling(), SETTINGS);
    }

    #[test]
    fn the_overlay_open_alone_tells_nothing() {
        let kept = WindowInFront::default();
        kept.shown(OVERLAY);
        assert_eq!(kept.telling(), MAIN);
    }

    #[test]
    fn with_the_main_window_closed_the_settings_tell_before_the_manual() {
        let kept = WindowInFront::default();
        kept.shown(MANUAL);
        assert_eq!(kept.telling(), MANUAL, "the only one open");
        kept.shown(SETTINGS);
        assert_eq!(kept.telling(), SETTINGS);
        kept.focused(MANUAL, true);
        assert_eq!(kept.telling(), MANUAL, "in front");
    }

    #[test]
    fn with_the_main_window_closed_the_editor_tells_last() {
        let kept = WindowInFront::default();
        kept.shown(EDITOR);
        assert_eq!(kept.telling(), EDITOR, "the only one open");
        kept.shown(MANUAL);
        assert_eq!(kept.telling(), MANUAL);
        kept.focused(EDITOR, true);
        assert_eq!(kept.telling(), EDITOR, "in front");
    }

    use AppWindow::{Editor, Main, Manual, Settings};

    #[test]
    fn the_editor_open_alone_is_an_open_window_and_comes_back() {
        let windows = [window(MAIN, false, false, false), behind(EDITOR)];
        assert!(any_open_beside(&windows, MAIN));
        assert!(!any_open_beside(&windows, EDITOR));
        assert_eq!(brought_back(&windows, MAIN), [Editor]);
        let all = [behind(EDITOR), behind(MAIN), behind(SETTINGS)];
        assert_eq!(brought_back(&all, MAIN), [Settings, Editor, Main]);
    }

    #[test]
    fn the_manual_open_alone_is_an_open_window_and_comes_back() {
        let windows = [
            window(MAIN, false, false, false),
            window(SETTINGS, false, false, false),
            behind(MANUAL),
        ];
        assert!(any_open(&windows));
        assert!(any_open_beside(&windows, MAIN));
        assert!(!any_open_beside(&windows, MANUAL));
        assert_eq!(brought_back(&windows, MAIN), [Manual]);
        let all = [behind(MAIN), behind(SETTINGS), behind(MANUAL)];
        assert_eq!(brought_back(&all, SETTINGS), [Main, Manual, Settings]);
        for window in AppWindow::ALL {
            assert_eq!(AppWindow::of(window.label()), Some(window));
        }
        assert_eq!(AppWindow::of(OVERLAY), None);
    }

    #[test]
    fn with_every_window_closed_the_main_window_comes_back_whichever_closed_last() {
        let closed = [
            window(MAIN, false, false, false),
            window(SETTINGS, false, false, false),
        ];
        for last in [MAIN, SETTINGS] {
            assert_eq!(brought_back(&closed, last), [Main]);
        }
        assert_eq!(brought_back(&[], MAIN), [Main]);
        assert_eq!(brought_back(&[front(OVERLAY)], MAIN), [Main]);
    }

    #[test]
    fn the_open_windows_come_back_and_no_closed_one() {
        let settings_only = [window(MAIN, false, false, false), behind(SETTINGS)];
        assert_eq!(brought_back(&settings_only, MAIN), [Settings]);
        let main_only = [behind(MAIN), window(SETTINGS, false, false, false)];
        assert_eq!(brought_back(&main_only, SETTINGS), [Main]);
    }

    #[test]
    fn of_both_the_one_last_in_front_gets_the_focus() {
        for windows in [
            [behind(MAIN), behind(SETTINGS)],
            [behind(SETTINGS), behind(MAIN)],
        ] {
            assert_eq!(brought_back(&windows, MAIN), [Settings, Main]);
            assert_eq!(brought_back(&windows, SETTINGS), [Main, Settings]);
        }
    }

    #[test]
    fn a_minimized_window_stays_so_beside_one_that_shows() {
        let minimized = |label| window(label, false, true, false);
        assert_eq!(
            brought_back(&[behind(MAIN), minimized(SETTINGS)], SETTINGS),
            [Main]
        );
        assert_eq!(
            brought_back(&[minimized(MAIN), minimized(SETTINGS)], SETTINGS),
            [Main, Settings],
            "with nothing in sight both come back"
        );
        assert_eq!(
            brought_back(
                &[minimized(MAIN), window(SETTINGS, false, false, false)],
                MAIN
            ),
            [Main]
        );
    }
}
