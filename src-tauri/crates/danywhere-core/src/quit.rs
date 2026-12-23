//! DanyWhere's own Quit, whoever asks for it: the tray's menu
//! (`tray_menu::clicked`), macOS's menu bar with ⌘Q (`menu_bar::clicked`)
//! and the windows' Ctrl+Q (the command `quit_app`) come through [`asked`].
//!
//! A field that saves as it is left hears nothing of a menu, nor, in WebKit,
//! of its window going to the back or off the screen, so each of the app's
//! windows is asked to save first (`src/lib/fieldSaves.ts`), and DanyWhere
//! quits once the last of them did ([`saved`]): the one the Quit was asked
//! in says nothing of what is typed in the other. Whatever they do,
//! DanyWhere quits within [`WINDOW_QUITS_WITHIN`].
//!
//! macOS asks before it ends the app itself (`terminate:`: the Dock's Quit, a
//! log-out, a restart, a shutdown): it waits for the same way
//! ([`asked_by_system`]). The ends that ask nobody (a signal, Windows' and
//! Linux's log-out) never come here and never wait for a window.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::app_windows::{self, OwnWindow};

/// How long a window has to save and quit; longer than its own wait for a
/// saving (`src/lib/fieldSaves.ts`).
pub const WINDOW_QUITS_WITHIN: Duration = Duration::from_secs(3);

/// The windows a Quit asked that haven't saved yet, by their labels.
#[derive(Debug, Default)]
pub struct WindowsSaving(Mutex<BTreeSet<String>>);

impl WindowsSaving {
    fn begin(&self, labels: BTreeSet<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = labels;
    }

    /// `label` saved; whether it was the last one waited for.
    fn over(&self, label: &str) -> bool {
        let mut saving = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        saving.remove(label) && saving.is_empty()
    }
}

/// The app as a Quit needs it.
pub trait Quits {
    /// The app's windows there are now, shown or not.
    fn windows(&self) -> Vec<OwnWindow>;
    /// Asks the windows to save what is typed in the field with the cursor
    /// and then to say so ([`saved`]); whether the question went out.
    fn ask_windows_to_save(&self) -> bool;
    /// The windows asked that haven't saved yet.
    fn saving(&self) -> &WindowsSaving;
    /// Quits now: an update that waits for it is installed first. Asked
    /// again while it quits, it does nothing more.
    fn quit(&self);
    /// The same Quit once `limit` is over, unless one came before.
    fn quit_after(&self, limit: Duration);
}

/// The person asked DanyWhere to quit.
pub fn asked(app: &impl Quits) {
    // Whether one shows doesn't matter: its page runs on without a screen.
    let there: BTreeSet<String> = app
        .windows()
        .into_iter()
        .map(|window| window.label)
        .filter(|label| app_windows::is_own(label))
        .collect();
    if there.is_empty() {
        app.quit();
        return;
    }
    app.saving().begin(there);
    if app.ask_windows_to_save() {
        app.quit_after(WINDOW_QUITS_WITHIN);
    } else {
        app.quit();
    }
}

/// The window `label` saved what was typed in it, as a Quit asked it to.
pub fn saved(app: &impl Quits, label: &str) {
    if app.saving().over(label) {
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
    use crate::app_windows::{MAIN, OVERLAY, SETTINGS};
    use std::cell::RefCell;

    /// The app with `windows`; `hears`: a question reaches them.
    pub(crate) struct Fake {
        windows: Vec<OwnWindow>,
        hears: bool,
        saving: WindowsSaving,
        did: RefCell<Vec<String>>,
    }

    impl Fake {
        pub(crate) fn with(windows: Vec<OwnWindow>) -> Self {
            Self {
                windows,
                hears: true,
                saving: WindowsSaving::default(),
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
        fn ask_windows_to_save(&self) -> bool {
            self.note("ask windows");
            self.hears
        }
        fn saving(&self) -> &WindowsSaving {
            &self.saving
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

    fn settings(visible: bool) -> OwnWindow {
        OwnWindow {
            label: SETTINGS.to_string(),
            visible,
            ..OwnWindow::default()
        }
    }

    /// Each of them may hold a field that saves as it is left; the first one
    /// to answer must not take the other's text.
    #[test]
    fn it_quits_once_the_last_window_saved_whichever_that_is() {
        for order in [[MAIN, SETTINGS], [SETTINGS, MAIN]] {
            for shown in [true, false] {
                let app = Fake::with(vec![main(true, false, true), settings(shown)]);
                asked(&app);
                saved(&app, order[0]);
                assert_eq!(*app.did.borrow(), ASKED, "{} is still saving", order[1]);
                // Asked twice, a window may answer twice.
                saved(&app, order[0]);
                assert_eq!(*app.did.borrow(), ASKED);
                saved(&app, order[1]);
                assert_eq!(app.did(), ["ask windows", "quit after 3s", "quit"]);
            }
        }
    }

    #[test]
    fn a_window_nobody_asked_ends_nothing() {
        let app = Fake::with(vec![main(true, false, true)]);
        saved(&app, MAIN);
        assert!(app.did.borrow().is_empty());
        asked(&app);
        saved(&app, OVERLAY);
        assert_eq!(app.did(), ASKED);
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
