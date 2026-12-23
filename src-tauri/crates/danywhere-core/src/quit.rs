//! DanyWhere's own Quit, whoever asks for it: the tray's menu
//! (`tray_menu::clicked`) and macOS's menu bar with ⌘Q
//! (`menu_bar::clicked`) come through [`asked`]. The window's Ctrl+Q takes
//! the page's part of the same way (`src/lib/fieldSaves.ts`).
//!
//! A field that saves as it is left hears nothing of a menu, nor, in WebKit,
//! of its window going to the back or off the screen, so the app's windows
//! are asked to save first. Whatever they do, DanyWhere quits within
//! [`WINDOW_QUITS_WITHIN`].
//!
//! macOS asks before it ends the app itself (`terminate:`: the Dock's Quit, a
//! log-out, a restart, a shutdown): it waits for the same way
//! ([`asked_by_system`]). The ends that ask nobody (a signal, Windows' and
//! Linux's log-out) never come here and never wait for a window.

use std::time::Duration;

use crate::app_windows::{self, OwnWindow};

/// How long a window has to save and quit; longer than its own wait for a
/// saving (`src/lib/fieldSaves.ts`).
pub const WINDOW_QUITS_WITHIN: Duration = Duration::from_secs(3);

/// The app as a Quit needs it.
pub trait Quits {
    /// The app's windows there are now, shown or not.
    fn windows(&self) -> Vec<OwnWindow>;
    /// Asks the windows to save what is typed in the field with the cursor
    /// and then to quit; whether the question went out.
    fn ask_windows_to_quit(&self) -> bool;
    /// Quits now: an update that waits for it is installed first. Asked
    /// again while it quits, it does nothing more.
    fn quit(&self);
    /// The same Quit once `limit` is over, unless one came before.
    fn quit_after(&self, limit: Duration);
}

/// The person asked DanyWhere to quit.
pub fn asked(app: &impl Quits) {
    // Whether it shows doesn't matter: its page runs on without a screen.
    let there = app
        .windows()
        .iter()
        .any(|window| app_windows::is_own(&window.label));
    if there && app.ask_windows_to_quit() {
        app.quit_after(WINDOW_QUITS_WITHIN);
    } else {
        app.quit();
    }
}

/// The system ends the app and asks first (macOS): whether the end is put
/// off until DanyWhere quit as at a person's Quit, windows, update and all,
/// which then lets the end go on. `quits`: DanyWhere quits already, past its
/// windows, and nothing is left to wait for.
pub fn asked_by_system(app: &impl Quits, quits: bool) -> bool {
    if quits {
        return false;
    }
    asked(app);
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app_windows::{MAIN, OVERLAY};
    use std::cell::RefCell;

    /// The app with `windows`; `hears`: a question reaches them.
    pub(crate) struct Fake {
        windows: Vec<OwnWindow>,
        hears: bool,
        did: RefCell<Vec<String>>,
    }

    impl Fake {
        pub(crate) fn with(windows: Vec<OwnWindow>) -> Self {
            Self {
                windows,
                hears: true,
                did: RefCell::default(),
            }
        }

        pub(crate) fn did(self) -> Vec<String> {
            self.did.into_inner()
        }

        fn note(&self, what: impl Into<String>) {
            self.did.borrow_mut().push(what.into());
        }
    }

    impl Quits for Fake {
        fn windows(&self) -> Vec<OwnWindow> {
            self.windows.clone()
        }
        fn ask_windows_to_quit(&self) -> bool {
            self.note("ask windows");
            self.hears
        }
        fn quit(&self) {
            self.note("quit");
        }
        fn quit_after(&self, limit: Duration) {
            self.note(format!("quit after {limit:?}"));
        }
    }

    /// The main window: shown, minimized, with the focus.
    pub(crate) fn main(visible: bool, minimized: bool, focused: bool) -> OwnWindow {
        OwnWindow {
            label: MAIN.to_string(),
            visible,
            minimized,
            focused,
        }
    }

    fn after(windows: Vec<OwnWindow>) -> Vec<String> {
        let app = Fake::with(windows);
        asked(&app);
        app.did()
    }

    /// The question and the limit's Quit, whatever the window does with the
    /// question: one that loads, hangs or was asked twice keeps nobody.
    const ASKED: [&str; 2] = ["ask windows", "quit after 3s"];

    #[test]
    fn a_shown_window_saves_first() {
        assert_eq!(after(vec![main(true, false, true)]), ASKED);
        // Behind another application's window.
        assert_eq!(after(vec![main(true, false, false)]), ASKED);
    }

    /// WebKit tells a field nothing when its window goes (⌘W, ⌘H, ⌘M), so
    /// what is typed in it is unsaved still.
    #[test]
    fn a_window_closed_hidden_or_minimized_saves_first_too() {
        assert_eq!(after(vec![main(false, false, false)]), ASKED, "closed");
        assert_eq!(after(vec![main(false, true, false)]), ASKED, "macOS's ⌘M");
        assert_eq!(after(vec![main(true, true, false)]), ASKED, "minimized");
    }

    #[test]
    fn without_a_window_it_quits_at_once() {
        assert_eq!(after(vec![]), ["quit"]);
        // The recording overlay has no fields.
        let overlay = OwnWindow {
            label: OVERLAY.to_string(),
            visible: true,
            ..OwnWindow::default()
        };
        assert_eq!(after(vec![overlay]), ["quit"]);
    }

    #[test]
    fn a_question_that_does_not_go_out_quits_at_once() {
        let app = Fake {
            hears: false,
            ..Fake::with(vec![main(true, false, true)])
        };
        asked(&app);
        assert_eq!(app.did(), ["ask windows", "quit"]);
    }

    /// The Dock's Quit and a log-out, whatever the window shows: with "Show
    /// in Dock" on "Always" it is closed most of the time.
    #[test]
    fn the_system_s_end_waits_for_the_window_as_a_person_s_quit_does() {
        for window in [
            main(true, false, true),
            main(false, false, false),
            main(false, true, false),
        ] {
            let app = Fake::with(vec![window]);
            assert!(asked_by_system(&app, false), "put off");
            assert_eq!(app.did(), ASKED);
        }
    }

    /// The Quit itself, which installs a waiting update, runs off the main
    /// thread and lets the end go on.
    #[test]
    fn without_a_window_the_system_s_end_waits_for_the_quit_only() {
        let app = Fake::with(vec![]);
        assert!(asked_by_system(&app, false));
        assert_eq!(app.did(), ["quit"]);
    }

    #[test]
    fn an_end_while_it_quits_already_isn_t_put_off() {
        let app = Fake::with(vec![main(true, false, true)]);
        assert!(!asked_by_system(&app, true));
        assert!(app.did().is_empty());
    }
}
