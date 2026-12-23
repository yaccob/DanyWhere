//! macOS's menu bar as values: its menus with their entries in order
//! ([`menus`]), what each entry says ([`Menu::label`], [`System::label`],
//! [`Own::label`]) and on which key it is ([`Own::key`]), and what a click on
//! one of DanyWhere's own does ([`clicked`]), carried out through the port
//! [`App`]. The app (`menu_bar`) hands them to the system.
//!
//! Only macOS has a menu bar; on Windows and Linux the window hears the same
//! keys itself, with Ctrl (`src/lib/windowKeys.ts`), and the settings have a
//! gear in the sidebar. The menu's keys act while DanyWhere is in front and
//! are never registered with the system; a field that records a combination
//! keeps its keys from the menu bar (`src/lib/keyCapture.ts`).

use std::time::Duration;

use crate::events::SettingsPage;
use crate::tray_i18n::TrayStrings;
use crate::tray_menu::{self, MainWindow, Opens};

/// A menu of the bar, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// The first one, which macOS names after the app whatever it is called.
    App,
    Edit,
    View,
    Window,
    Help,
}

/// An entry that is the system's: it carries it out itself, on the key macOS
/// has for it in every app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    FullScreen,
    Minimize,
    Zoom,
    Close,
    BringAllToFront,
}

/// An entry that is DanyWhere's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    About,
    CheckUpdates,
    Settings,
    /// Ends DanyWhere as the tray's Quit does. Never the system's own Quit,
    /// `terminate:`, which would install a waiting update only while the
    /// process already ends.
    Quit,
    ViewHistory,
    ViewSettings,
    ViewManual,
    SearchHistory,
    HelpManual,
    ReportProblem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Separator,
    System(System),
    Own(Own),
}

/// The bar's menus from left to right, each with its entries from the top
/// down. `check_updates`: looking for updates isn't switched off from
/// outside, as for the tray's line.
pub fn menus(check_updates: bool) -> Vec<(Menu, Vec<Entry>)> {
    use Entry::{Own as O, Separator, System as S};
    let mut app = vec![O(Own::About)];
    if check_updates {
        app.push(O(Own::CheckUpdates));
    }
    app.extend([
        Separator,
        O(Own::Settings),
        Separator,
        S(System::Services),
        Separator,
        S(System::Hide),
        S(System::HideOthers),
        S(System::ShowAll),
        Separator,
        O(Own::Quit),
    ]);
    vec![
        (Menu::App, app),
        // As the system's own menu has it, so that ⌘C and ⌘V go on working
        // in the fields.
        (
            Menu::Edit,
            vec![
                S(System::Undo),
                S(System::Redo),
                Separator,
                S(System::Cut),
                S(System::Copy),
                S(System::Paste),
                S(System::SelectAll),
            ],
        ),
        (
            Menu::View,
            vec![
                O(Own::ViewHistory),
                O(Own::ViewSettings),
                O(Own::ViewManual),
                Separator,
                O(Own::SearchHistory),
                Separator,
                S(System::FullScreen),
            ],
        ),
        (
            Menu::Window,
            vec![
                S(System::Minimize),
                S(System::Zoom),
                Separator,
                S(System::Close),
                Separator,
                S(System::BringAllToFront),
            ],
        ),
        (Menu::Help, vec![O(Own::HelpManual), O(Own::ReportProblem)]),
    ]
}

impl Menu {
    pub fn label(self, strings: &TrayStrings) -> &str {
        match self {
            Menu::App => "DanyWhere",
            Menu::Edit => &strings.menu_bar_edit,
            Menu::View => &strings.menu_bar_view,
            Menu::Window => &strings.menu_bar_window,
            Menu::Help => &strings.menu_bar_help,
        }
    }
}

impl System {
    pub fn label(self, strings: &TrayStrings) -> &str {
        match self {
            System::Services => &strings.menu_bar_services,
            System::Hide => &strings.menu_bar_hide,
            System::HideOthers => &strings.menu_bar_hide_others,
            System::ShowAll => &strings.menu_bar_show_all,
            System::Undo => &strings.menu_bar_undo,
            System::Redo => &strings.menu_bar_redo,
            System::Cut => &strings.menu_bar_cut,
            System::Copy => &strings.menu_bar_copy,
            System::Paste => &strings.menu_bar_paste,
            System::SelectAll => &strings.menu_bar_select_all,
            System::FullScreen => &strings.menu_bar_full_screen,
            System::Minimize => &strings.menu_bar_minimize,
            System::Zoom => &strings.menu_bar_zoom,
            System::Close => &strings.menu_bar_close,
            System::BringAllToFront => &strings.menu_bar_bring_all_to_front,
        }
    }
}

impl Own {
    pub const ALL: [Own; 10] = [
        Own::About,
        Own::CheckUpdates,
        Own::Settings,
        Own::Quit,
        Own::ViewHistory,
        Own::ViewSettings,
        Own::ViewManual,
        Own::SearchHistory,
        Own::HelpManual,
        Own::ReportProblem,
    ];

    /// Its menu item's id. Tauri hands every menu's events to every handler,
    /// so none is an id of the tray's menu.
    pub fn id(self) -> &'static str {
        match self {
            Own::About => "menu_bar:about",
            Own::CheckUpdates => "menu_bar:check_updates",
            Own::Settings => "menu_bar:settings",
            Own::Quit => "menu_bar:quit",
            Own::ViewHistory => "menu_bar:view_history",
            Own::ViewSettings => "menu_bar:view_settings",
            Own::ViewManual => "menu_bar:view_manual",
            Own::SearchHistory => "menu_bar:search_history",
            Own::HelpManual => "menu_bar:help_manual",
            Own::ReportProblem => "menu_bar:report_problem",
        }
    }

    pub fn label(self, strings: &TrayStrings) -> &str {
        match self {
            Own::About => &strings.menu_bar_about,
            Own::CheckUpdates => &strings.check_updates,
            Own::Settings => &strings.settings,
            Own::Quit => &strings.menu_bar_quit,
            Own::ViewHistory => &strings.menu_bar_history,
            Own::ViewSettings => &strings.menu_bar_settings,
            Own::ViewManual => &strings.menu_bar_manual,
            Own::SearchHistory => &strings.menu_bar_search_history,
            Own::HelpManual => &strings.menu_bar_help_manual,
            Own::ReportProblem => &strings.menu_bar_report_problem,
        }
    }

    /// Its key, as Tauri reads one. None is on ⌘? (⇧⌘/): macOS has that for
    /// "Show Help menu" and takes it from every item of a menu once the menu
    /// was open (`danywhere-platform`'s `tests/menu_quit.rs`). The window
    /// opens the manual at ⌘? itself (`src/lib/windowKeys.ts`).
    pub fn key(self) -> Option<&'static str> {
        match self {
            Own::Settings | Own::ViewSettings => Some("Cmd+,"),
            Own::Quit => Some("Cmd+Q"),
            Own::ViewHistory => Some("Cmd+1"),
            Own::ViewManual => Some("Cmd+2"),
            Own::SearchHistory => Some("Cmd+F"),
            Own::About | Own::CheckUpdates | Own::HelpManual | Own::ReportProblem => None,
        }
    }

    /// The page of the main window it asks for, if it asks for one.
    fn page(self) -> Option<SettingsPage> {
        match self {
            Own::About => Some(SettingsPage::About),
            Own::Settings | Own::ViewSettings => Some(SettingsPage::Settings),
            Own::ViewHistory => Some(SettingsPage::History),
            Own::ViewManual | Own::HelpManual => Some(SettingsPage::Manual),
            Own::SearchHistory => Some(SettingsPage::HistorySearch),
            Own::ReportProblem => Some(SettingsPage::ReportProblem),
            Own::CheckUpdates | Own::Quit => None,
        }
    }
}

/// How long the window has to save and quit; longer than its own wait for a
/// saving (`src/lib/fieldSaves.ts`).
const WINDOW_QUITS_WITHIN: Duration = Duration::from_secs(3);

/// The app as its menu bar asks it: its main window, and what the tray's
/// lines of the same name do.
pub trait App: MainWindow {
    fn look_for_updates(&self);
    /// Asks the main window, where it shows, to save what is typed in the
    /// field with the cursor and then to quit; whether it was asked.
    fn ask_window_to_quit(&self) -> bool;
    /// The tray's Quit: an update that waits for it is installed first.
    /// Asked again while it quits, it does nothing more.
    fn quit(&self);
    /// The same Quit once `limit` is over, unless one came before.
    fn quit_after(&self, limit: Duration);
}

/// Does what the menu item `id` is for; whether it was the menu bar's.
pub fn clicked(app: &impl App, id: &str) -> bool {
    let Some(own) = Own::ALL.into_iter().find(|own| own.id() == id) else {
        return false;
    };
    match own {
        Own::CheckUpdates => app.look_for_updates(),
        // The menu leaves the cursor in its field, which saves only as it
        // is left.
        Own::Quit if app.ask_window_to_quit() => app.quit_after(WINDOW_QUITS_WITHIN),
        Own::Quit => app.quit(),
        _ => {
            if let Some(page) = own.page() {
                tray_menu::open(app, Opens::At(page));
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
