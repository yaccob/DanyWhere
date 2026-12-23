//! The tray's menu as values: which lines it has, in which order
//! ([`lines`]), and what of the main window a line or a click on the icon
//! asks for ([`opens`], [`ICON_CLICK`]), carried out through the port
//! [`MainWindow`], and its Quit ([`clicked`]). The app (`tray`) fills the
//! lines with their texts and hands them to the system.

use crate::events::SettingsPage;
use crate::quit::{self, Quits};

/// The menu item ids of the lines that open the main window.
pub const OPEN_HISTORY_ID: &str = "open_history";
pub const SETTINGS_ID: &str = "settings";
pub const SERVER_ID: &str = "server";
pub const SECURE_INPUT_ID: &str = "secure_input_warning";
pub const NOTICE_ID: &str = "notice";

/// The menu item id of "Quit".
pub const QUIT_ID: &str = "quit";

/// One line of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// A new version that waits: its news.
    UpdateNews,
    Version,
    Separator,
    SecureInputWarning,
    Notice,
    /// The main window with History.
    OpenHistory,
    /// Cancels the dictation under way.
    Cancel,
    /// The collected pieces' lines, several.
    CollectedPieces,
    Profile,
    Model,
    Language,
    WordLists,
    /// Where a dictation is transcribed.
    Place,
    UnloadModel,
    /// The main window with the settings.
    Settings,
    CheckUpdates,
    Quit,
}

/// What the lines depend on: which of those that come and go are there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// A dictation runs: "Cancel", and nothing that switches the model, its
    /// languages, the word lists or the profile.
    pub busy: bool,
    pub update_news: bool,
    pub secure_input: bool,
    pub notice: bool,
    pub profiles: bool,
    pub language: bool,
    pub word_lists: bool,
    pub place: bool,
    /// Looking for updates isn't switched off from outside
    /// (`DANYWHERE_DISABLE_UPDATER=all`): a line that could never do
    /// anything isn't there at all.
    pub check_updates: bool,
}

/// The menu's lines from the top down.
pub fn lines(shown: Shown) -> Vec<Line> {
    let mut lines = Vec::new();
    // A new version is above all the rest, which stays as it is.
    if shown.update_news {
        lines.extend([Line::UpdateNews, Line::Separator]);
    }
    lines.extend([Line::Version, Line::Separator]);
    // What is wrong is the first thing to click that one sees.
    if shown.secure_input {
        lines.push(Line::SecureInputWarning);
    }
    if shown.notice {
        lines.push(Line::Notice);
    }
    if shown.secure_input || shown.notice {
        lines.push(Line::Separator);
    }
    lines.push(Line::OpenHistory);
    if shown.busy {
        lines.push(Line::Cancel);
    }
    lines.extend([Line::Separator, Line::CollectedPieces, Line::Separator]);
    if !shown.busy {
        // The profile above the model, since it decides the model, the
        // language and the word lists; below the model and the language the
        // words the model is given, and where a dictation is transcribed
        // right above "Unload Model".
        for (there, line) in [
            (shown.profiles, Line::Profile),
            (true, Line::Model),
            (shown.language, Line::Language),
            (shown.word_lists, Line::WordLists),
            (shown.place, Line::Place),
            (true, Line::UnloadModel),
            (true, Line::Separator),
        ] {
            if there {
                lines.push(line);
            }
        }
    }
    lines.push(Line::Settings);
    if shown.check_updates {
        lines.push(Line::CheckUpdates);
    }
    lines.extend([Line::Separator, Line::Quit]);
    lines
}

/// What of the main window a click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The window as it was: what it showed last.
    AsItWas,
    /// The window at this page.
    At(SettingsPage),
}

/// A click on the tray's icon itself, where it opens the window rather than
/// the menu (Windows' left click): the window comes to the front with what
/// it showed last.
pub const ICON_CLICK: Opens = Opens::AsItWas;

/// What of the main window the menu item `id` asks for, if it is one that
/// opens the window. A warning or a notice is explained in the window
/// whatever page it shows.
pub fn opens(id: &str) -> Option<Opens> {
    match id {
        OPEN_HISTORY_ID => Some(Opens::At(SettingsPage::History)),
        SETTINGS_ID => Some(Opens::At(SettingsPage::Settings)),
        SERVER_ID => Some(Opens::At(SettingsPage::Server)),
        SECURE_INPUT_ID | NOTICE_ID => Some(Opens::AsItWas),
        _ => None,
    }
}

/// The main window as the tray opens it.
pub trait MainWindow {
    /// Shows it in front, with the focus, whatever it shows; whether it was
    /// on the screen before (`app_windows::OwnWindow::on_screen`).
    fn bring_forward(&self) -> bool;
    /// Asks it to show `page`; `window_was_shown` says whether it was on the
    /// screen before the click, so that the person could have seen what it
    /// shows ("What's New" after an update closes only then).
    fn show_page(&self, page: SettingsPage, window_was_shown: bool);
}

/// Opens `window` as the click asked.
pub fn open(window: &impl MainWindow, what: Opens) {
    let window_was_shown = window.bring_forward();
    if let Opens::At(page) = what {
        window.show_page(page, window_was_shown);
    }
}

/// Does what the menu item `id` is for, where it opens the main window or
/// quits; whether it was one of these.
pub fn clicked(window: &impl MainWindow, quits: &impl Quits, id: &str) -> bool {
    if id == QUIT_ID {
        quit::asked(quits);
        return true;
    }
    let Some(what) = opens(id) else {
        return false;
    };
    open(window, what);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quit::tests::{main, Fake};
    use std::cell::{Cell, RefCell};

    /// Everything that comes and goes is there.
    const ALL: Shown = Shown {
        busy: false,
        update_news: true,
        secure_input: true,
        notice: true,
        profiles: true,
        language: true,
        word_lists: true,
        place: true,
        check_updates: true,
    };

    fn plain(busy: bool) -> Shown {
        Shown {
            busy,
            check_updates: true,
            ..Shown::default()
        }
    }

    #[test]
    fn history_is_the_menus_first_line_below_the_version() {
        assert_eq!(
            lines(plain(false)),
            [
                Line::Version,
                Line::Separator,
                Line::OpenHistory,
                Line::Separator,
                Line::CollectedPieces,
                Line::Separator,
                Line::Model,
                Line::UnloadModel,
                Line::Separator,
                Line::Settings,
                Line::CheckUpdates,
                Line::Separator,
                Line::Quit,
            ]
        );
    }

    #[test]
    fn during_a_dictation_cancel_is_right_below_history() {
        assert_eq!(
            lines(plain(true)),
            [
                Line::Version,
                Line::Separator,
                Line::OpenHistory,
                Line::Cancel,
                Line::Separator,
                Line::CollectedPieces,
                Line::Separator,
                Line::Settings,
                Line::CheckUpdates,
                Line::Separator,
                Line::Quit,
            ]
        );
    }

    #[test]
    fn everything_that_comes_and_goes_keeps_its_place() {
        assert_eq!(
            lines(ALL),
            [
                Line::UpdateNews,
                Line::Separator,
                Line::Version,
                Line::Separator,
                Line::SecureInputWarning,
                Line::Notice,
                Line::Separator,
                Line::OpenHistory,
                Line::Separator,
                Line::CollectedPieces,
                Line::Separator,
                Line::Profile,
                Line::Model,
                Line::Language,
                Line::WordLists,
                Line::Place,
                Line::UnloadModel,
                Line::Separator,
                Line::Settings,
                Line::CheckUpdates,
                Line::Separator,
                Line::Quit,
            ]
        );
        // Without the look for updates its line is gone, and only it.
        let locked = lines(Shown {
            check_updates: false,
            ..ALL
        });
        let mut rest = lines(ALL);
        rest.retain(|line| *line != Line::CheckUpdates);
        assert_eq!(locked, rest);
    }

    /// In every state the menu can be in: "Open History" is there once,
    /// with "Cancel" right below it exactly while a dictation runs, and no
    /// two separators meet, nor does one begin or end the menu.
    #[test]
    fn every_menu_has_history_and_no_stray_separator() {
        for bits in 0..512u32 {
            let bit = |at: u32| bits & (1 << at) != 0;
            let shown = Shown {
                busy: bit(0),
                update_news: bit(1),
                secure_input: bit(2),
                notice: bit(3),
                profiles: bit(4),
                language: bit(5),
                word_lists: bit(6),
                place: bit(7),
                check_updates: bit(8),
            };
            let lines = lines(shown);
            let at: Vec<usize> = (0..lines.len())
                .filter(|at| lines[*at] == Line::OpenHistory)
                .collect();
            assert_eq!(at.len(), 1, "{shown:?}");
            assert_eq!(
                lines[at[0] + 1] == Line::Cancel,
                shown.busy,
                "{shown:?}: {lines:?}"
            );
            assert_eq!(lines.contains(&Line::Cancel), shown.busy);
            assert!(!lines
                .windows(2)
                .any(|two| two == [Line::Separator, Line::Separator]));
            assert_ne!(lines.first(), Some(&Line::Separator));
            assert_eq!(lines.last(), Some(&Line::Quit));
        }
    }

    /// What the window was asked for, in order, and whether it is on the
    /// screen.
    #[derive(Default)]
    struct Asked(RefCell<Vec<&'static str>>, Cell<bool>);

    impl MainWindow for Asked {
        fn bring_forward(&self) -> bool {
            self.0.borrow_mut().push("front");
            self.1.replace(true)
        }
        fn show_page(&self, page: SettingsPage, window_was_shown: bool) {
            if window_was_shown {
                self.0.borrow_mut().push("was shown");
            }
            self.0.borrow_mut().push(match page {
                SettingsPage::History => "history",
                SettingsPage::Settings => "settings",
                SettingsPage::Server => "server",
                other => panic!("the tray opens no {other:?}"),
            });
        }
    }

    fn asked(what: Opens) -> Vec<&'static str> {
        let window = Asked::default();
        open(&window, what);
        window.0.into_inner()
    }

    #[test]
    fn open_history_and_settings_lead_to_their_pages() {
        assert_eq!(asked(opens(OPEN_HISTORY_ID).unwrap()), ["front", "history"]);
        assert_eq!(asked(opens(SETTINGS_ID).unwrap()), ["front", "settings"]);
        assert_eq!(asked(opens(SERVER_ID).unwrap()), ["front", "server"]);
    }

    /// Asked before the click brings it forward: the same line a second time
    /// finds the window on the screen.
    #[test]
    fn a_page_is_asked_for_with_whether_the_window_was_on_the_screen() {
        for (id, page) in [
            (OPEN_HISTORY_ID, "history"),
            (SETTINGS_ID, "settings"),
            (SERVER_ID, "server"),
        ] {
            let window = Asked::default();
            let quits = Fake::with(vec![]);
            assert!(clicked(&window, &quits, id));
            assert!(clicked(&window, &quits, id));
            assert_eq!(
                window.0.into_inner(),
                ["front", page, "front", "was shown", page]
            );
        }
    }

    #[test]
    fn the_icon_and_what_is_explained_anywhere_leave_the_page_as_it_was() {
        assert_eq!(asked(ICON_CLICK), ["front"]);
        assert_eq!(asked(opens(SECURE_INPUT_ID).unwrap()), ["front"]);
        assert_eq!(asked(opens(NOTICE_ID).unwrap()), ["front"]);
    }

    #[test]
    fn no_other_item_opens_the_window_here() {
        for id in ["cancel", "quit", "unload_model", "copy_last_transcript", ""] {
            assert_eq!(opens(id), None, "{id}");
        }
    }

    /// The way ⌘Q takes (`crate::quit`), without showing the window.
    #[test]
    fn quit_asks_the_window_first_also_one_that_does_not_show() {
        for shown in [main(true, false, true), main(false, false, false)] {
            let window = Asked::default();
            let quits = Fake::with(vec![shown.clone()]);
            assert!(clicked(&window, &quits, QUIT_ID));
            assert_eq!(quits.did(), ["ask windows", "quit after 3s"], "{shown:?}");
            assert!(window.0.into_inner().is_empty());
        }
    }

    #[test]
    fn a_click_opens_the_window_only_for_its_own_items() {
        for (id, does) in [
            (SETTINGS_ID, &["front", "settings"][..]),
            (NOTICE_ID, &["front"]),
            ("cancel", &[]),
            ("menu_bar:quit", &[]),
        ] {
            let window = Asked::default();
            let quits = Fake::with(vec![main(true, false, true)]);
            assert_eq!(clicked(&window, &quits, id), !does.is_empty(), "{id}");
            assert_eq!(window.0.into_inner(), does, "{id}");
            assert!(quits.did().is_empty(), "{id}");
        }
    }
}
