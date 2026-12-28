//! The tray's menu as values: which lines it has, in which order
//! ([`lines`]), and which window a line or a click on the icon asks for
//! ([`opens`], [`ICON_CLICK`]), carried out through the port [`AppWindows`],
//! and its Quit ([`clicked`]). The app (`tray`) fills the
//! lines with their texts and hands them to the system.

use crate::app_windows::AppWindow;
use crate::places::{self, AskedPage, Place, Windows};
use crate::quit::{self, Quits};
use crate::workflow::{WorkflowCircleNow, REST};

/// The menu item ids of the lines that open a window.
pub const OPEN_HISTORY_ID: &str = "open_history";
pub const SETTINGS_ID: &str = "settings";
pub const MANUAL_ID: &str = "manual";
pub const EDITOR_ID: &str = "editor";
pub const SERVER_ID: &str = "server";
pub const SECURE_INPUT_ID: &str = "secure_input_warning";
pub const NOTICE_ID: &str = "notice";

/// The menu item id of the line that brings the workflow back to rest.
pub const CIRCLE_TO_REST_ID: &str = "circle_to_rest";

/// The menu item id of "Insert" while a language model's answer is waited
/// for (`insert_now`), before the number of its offer.
const INSERT_NOW_ID: &str = "insert_now:";

/// The menu item id of "Insert" for the offer `turn`
/// (`insert_now::Offer::turn`).
pub fn insert_now_id(turn: u32) -> String {
    format!("{INSERT_NOW_ID}{turn}")
}

/// The offer a click on the menu item `id` was made for; `None` for every
/// other item.
pub fn insert_now_turn(id: &str) -> Option<u32> {
    id.strip_prefix(INSERT_NOW_ID)?.parse().ok()
}

/// The menu item id of "Insert" while no key ends the recording with its
/// text (`offered_recording`), before the number of its offer.
const INSERT_RECORDING_ID: &str = "insert_recording:";

/// The menu item id of "Insert" for the recording offered as `turn`
/// (`offered_recording::RecordingOffer::stands`).
pub fn insert_recording_id(turn: u32) -> String {
    format!("{INSERT_RECORDING_ID}{turn}")
}

/// The offer of a recording a click on the menu item `id` was made for;
/// `None` for every other item.
pub fn insert_recording_turn(id: &str) -> Option<u32> {
    id.strip_prefix(INSERT_RECORDING_ID)?.parse().ok()
}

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
    /// The state the workflow is in, other than rest (`circle_sign`).
    Circle,
    /// Brings it back to rest.
    CircleToRest,
    /// The main window with History.
    OpenHistory,
    /// Cancels the dictation under way.
    Cancel,
    /// Puts its text in without the language model's answer (`insert_now`),
    /// or ends the recording no key ends (`offered_recording`).
    InsertNow,
    /// The collected pieces' lines, several.
    CollectedPieces,
    Profile,
    Model,
    Language,
    WordLists,
    /// Where a dictation is transcribed.
    Place,
    UnloadModel,
    /// The editor window.
    Editor,
    /// The settings window.
    Settings,
    /// The manual window.
    Manual,
    CheckUpdates,
    Quit,
}

/// What the lines depend on: which of those that come and go are there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// A dictation runs: "Cancel", and nothing that switches the model, its
    /// languages, the word lists or the profile.
    pub busy: bool,
    /// It has waited for a language model's answer long enough that "Insert"
    /// is offered (`insert_now`), or the recording's (`offered_recording`).
    pub insert_now: bool,
    pub update_news: bool,
    pub secure_input: bool,
    pub notice: bool,
    /// The state the workflow is in, other than rest, has its line.
    pub circle: bool,
    /// The workflow isn't at rest, so there is a way back ([`to_rest`]):
    /// also where no line names its state.
    pub to_rest: bool,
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
    // Other keys mean something else now: above everything one opens, and
    // during a dictation too.
    if shown.circle {
        lines.push(Line::Circle);
    }
    if shown.to_rest {
        lines.push(Line::CircleToRest);
    }
    if shown.circle || shown.to_rest {
        lines.push(Line::Separator);
    }
    lines.push(Line::OpenHistory);
    if shown.busy {
        lines.push(Line::Cancel);
        // Below it, so that "Cancel" stays where it was when the line comes
        // while somebody aims at it: it would lose the text.
        if shown.insert_now {
            lines.push(Line::InsertNow);
        }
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
    lines.extend([Line::Editor, Line::Settings, Line::Manual]);
    if shown.check_updates {
        lines.push(Line::CheckUpdates);
    }
    lines.extend([Line::Separator, Line::Quit]);
    lines
}

/// Whether the menu has the way back to rest where the workflow is in `now`,
/// and whether it does something: not while a recording runs, which "Cancel"
/// ends first. `None` at rest alone, however the state is named or shown,
/// since no key may lead out of it any more (`workflow::edit`): the line is
/// then the only way.
pub fn to_rest(now: &WorkflowCircleNow, recording: bool) -> Option<bool> {
    (now.circle != REST).then_some(!recording)
}

/// Which window a click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// DanyWhere as it was: the windows that are open, else the main one
    /// (`app_windows::brought_back`).
    AsItWas,
    /// The main window as it was: its footer lists the notices.
    Main,
    /// The window of this page, at it.
    At(AskedPage),
}

/// A click on the tray's icon itself, where it opens the app rather than
/// the menu (Windows' left click).
pub const ICON_CLICK: Opens = Opens::AsItWas;

/// Which window the menu item `id` asks for, if it is one that opens a
/// window. A warning or a notice is explained in the main window.
pub fn opens(id: &str) -> Option<Opens> {
    match id {
        OPEN_HISTORY_ID => Some(Opens::At(AskedPage::History)),
        SETTINGS_ID => Some(Opens::At(AskedPage::Settings)),
        MANUAL_ID => Some(Opens::At(AskedPage::Manual)),
        EDITOR_ID => Some(Opens::At(AskedPage::Editor)),
        SERVER_ID => Some(Opens::At(AskedPage::Server)),
        SECURE_INPUT_ID | NOTICE_ID => Some(Opens::Main),
        _ => None,
    }
}

/// The app's windows as the tray, the menu bar and the Dock open them.
pub trait AppWindows: Windows {
    /// Brings DanyWhere forward as it was ([`Opens::AsItWas`]).
    fn bring_back(&self);
}

/// Opens what the click asked for.
pub fn open(windows: &impl AppWindows, what: Opens) {
    match what {
        Opens::AsItWas => windows.bring_back(),
        Opens::Main => windows.bring_forward(AppWindow::Main),
        Opens::At(page) => places::open(windows, Place::Page(page)),
    }
}

/// Does what the menu item `id` is for, where it opens a window or quits;
/// whether it was one of these.
pub fn clicked(windows: &impl AppWindows, quits: &impl Quits, id: &str) -> bool {
    if id == QUIT_ID {
        quit::asked(quits);
        return true;
    }
    let Some(what) = opens(id) else {
        return false;
    };
    open(windows, what);
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::places::tests::Fake as Places;
    use crate::places::AskedPlaces;
    use crate::quit::tests::{main, Fake};
    use std::cell::Cell;

    /// Everything that comes and goes is there.
    const ALL: Shown = Shown {
        busy: false,
        insert_now: true,
        update_news: true,
        secure_input: true,
        notice: true,
        circle: true,
        to_rest: true,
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
                Line::Editor,
                Line::Settings,
                Line::Manual,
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
                Line::Editor,
                Line::Settings,
                Line::Manual,
                Line::CheckUpdates,
                Line::Separator,
                Line::Quit,
            ]
        );
    }

    #[test]
    fn insert_stands_below_cancel_and_only_during_a_dictation() {
        let with = |busy| {
            lines(Shown {
                insert_now: true,
                ..plain(busy)
            })
        };
        assert_eq!(
            with(true)[2..5],
            [Line::OpenHistory, Line::Cancel, Line::InsertNow]
        );
        let mut rest = with(true);
        rest.retain(|line| *line != Line::InsertNow);
        assert_eq!(rest, lines(plain(true)));
        assert_eq!(with(false), lines(plain(false)));
    }

    #[test]
    fn a_click_on_insert_names_its_offer_and_no_other_item_does() {
        for turn in [0, 7, u32::MAX] {
            assert_eq!(insert_now_turn(&insert_now_id(turn)), Some(turn));
            assert_eq!(
                insert_recording_turn(&insert_recording_id(turn)),
                Some(turn)
            );
            // Two counts of their own: neither takes the other's click.
            assert_eq!(insert_now_turn(&insert_recording_id(turn)), None);
            assert_eq!(insert_recording_turn(&insert_now_id(turn)), None);
        }
        for other in ["cancel", "insert_now", "insert_now:", "insert_now:x", ""] {
            assert_eq!(insert_now_turn(other), None, "{other}");
        }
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
                Line::Circle,
                Line::CircleToRest,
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
                Line::Editor,
                Line::Settings,
                Line::Manual,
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

    #[test]
    fn a_state_of_the_workflow_stands_above_history_also_during_a_dictation() {
        for busy in [false, true] {
            let with = lines(Shown {
                circle: true,
                to_rest: true,
                ..plain(busy)
            });
            assert_eq!(
                with[..5],
                [
                    Line::Version,
                    Line::Separator,
                    Line::Circle,
                    Line::CircleToRest,
                    Line::Separator
                ]
            );
            let mut rest = lines(plain(busy));
            rest.drain(..2);
            assert_eq!(with[5..], rest, "everything else as at rest");
        }
    }

    /// The way back to rest doesn't wait for a line that names the state.
    #[test]
    fn the_way_back_to_rest_is_there_wherever_the_workflow_is_not_at_rest() {
        for busy in [false, true] {
            let with = lines(Shown {
                to_rest: true,
                ..plain(busy)
            });
            let mut rest = lines(plain(busy));
            assert_eq!(with[2..4], [Line::CircleToRest, Line::Separator]);
            rest.drain(..2);
            assert_eq!(with[4..], rest, "everything else as at rest");
        }
        let named = |circle, name: Option<&str>| WorkflowCircleNow {
            layer: "default".to_string(),
            circle,
            name: name.map(str::to_string),
        };
        for name in [None, Some("English")] {
            assert_eq!(to_rest(&named(3, name), false), Some(true));
            assert_eq!(to_rest(&named(3, name), true), Some(false));
        }
        assert_eq!(to_rest(&named(REST, None), false), None);
    }

    /// In every state the menu can be in: "Open History" is there once,
    /// with "Cancel" right below it exactly while a dictation runs, and no
    /// two separators meet, nor does one begin or end the menu.
    #[test]
    fn every_menu_has_history_and_no_stray_separator() {
        for bits in 0..4096u32 {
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
                circle: bit(9),
                insert_now: bit(10),
                to_rest: bit(11),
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

    /// The app's windows; notes what they were asked for.
    #[derive(Default)]
    pub(crate) struct Asked {
        places: Places,
        back: Cell<bool>,
    }

    impl Asked {
        pub(crate) fn did(self) -> Vec<String> {
            let mut did = self.places.did();
            if self.back.get() {
                did.push("back".into());
            }
            did
        }
    }

    impl Windows for Asked {
        fn setup_shows(&self) -> bool {
            self.places.setup_shows()
        }
        fn shows(&self, window: AppWindow) -> bool {
            self.places.shows(window)
        }
        fn bring_forward(&self, window: AppWindow) {
            self.places.bring_forward(window);
        }
        fn tell(&self, window: AppWindow) {
            self.places.tell(window);
        }
        fn places(&self) -> &AskedPlaces {
            self.places.places()
        }
    }

    impl AppWindows for Asked {
        fn bring_back(&self) {
            self.back.set(true);
        }
    }

    fn asked(what: Opens) -> Vec<String> {
        let windows = Asked::default();
        open(&windows, what);
        windows.did()
    }

    #[test]
    fn open_history_settings_the_manual_and_the_server_s_line_lead_to_exactly_their_window() {
        assert_eq!(
            asked(opens(OPEN_HISTORY_ID).unwrap()),
            ["tell main", "front main", "main shows Page(History)"]
        );
        assert_eq!(asked(opens(SETTINGS_ID).unwrap()), ["front settings"]);
        assert_eq!(asked(opens(MANUAL_ID).unwrap()), ["front manual"]);
        assert_eq!(asked(opens(EDITOR_ID).unwrap()), ["front editor"]);
        assert_eq!(
            asked(opens(SERVER_ID).unwrap()),
            [
                "tell settings",
                "front settings",
                "settings shows Page(Server)"
            ]
        );
    }

    #[test]
    fn the_icon_brings_back_what_was_open_and_a_notice_the_main_window() {
        assert_eq!(asked(ICON_CLICK), ["back"]);
        assert_eq!(asked(opens(SECURE_INPUT_ID).unwrap()), ["front main"]);
        assert_eq!(asked(opens(NOTICE_ID).unwrap()), ["front main"]);
    }

    #[test]
    fn no_other_item_opens_a_window_here() {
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
            assert!(window.did().is_empty());
        }
    }

    #[test]
    fn a_click_opens_a_window_only_for_its_own_items() {
        for (id, does) in [
            (SETTINGS_ID, &["front settings"][..]),
            (NOTICE_ID, &["front main"]),
            ("cancel", &[]),
            ("menu_bar:quit", &[]),
        ] {
            let window = Asked::default();
            let quits = Fake::with(vec![main(true, false, true)]);
            assert_eq!(clicked(&window, &quits, id), !does.is_empty(), "{id}");
            assert_eq!(window.did(), does, "{id}");
            assert!(quits.did().is_empty(), "{id}");
        }
    }
}
