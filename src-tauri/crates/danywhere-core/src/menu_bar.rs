//! macOS's menu bar as values: its menus with their entries in order
//! ([`menus`]), what each entry says ([`Menu::label`], [`System::label`],
//! [`Own::label`]) and on which key it is ([`Own::key`]), and what a click on
//! one of DanyWhere's own does ([`clicked`]), carried out through the port
//! [`App`]. The app (`menu_bar`) hands them to the system.
//!
//! Only macOS has a menu bar; on Windows and Linux the window hears the same
//! keys itself, with Ctrl (`src/lib/windowKeys.ts`), the settings have a
//! gear in the head of History and the windows' sizes a row in the settings. The menu's keys act while DanyWhere is in front and
//! are never registered with the system; a field that records a combination
//! keeps its keys from the menu bar (`src/lib/keyCapture.ts`).

use crate::app_windows::AppWindow;
use crate::places::AskedPage;
use crate::quit::{self, Quits};
use crate::tray_i18n::TrayStrings;
use crate::tray_menu::{self, AppWindows, Opens};
use crate::window_zoom::ZoomStep;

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
    ViewEditor,
    /// Searches in the window in front, and in History where none is.
    Search,
    /// The size of the window in front (`window_zoom`), on the keys macOS's
    /// own apps have for it.
    ActualSize,
    Larger,
    /// [`Own::Larger`] on ⌘= too, for the keyboards whose "+" needs Shift;
    /// it never shows ([`Own::hidden`]).
    LargerOnEquals,
    Smaller,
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
                O(Own::Search),
                Separator,
                O(Own::ActualSize),
                O(Own::Larger),
                O(Own::LargerOnEquals),
                O(Own::Smaller),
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
                O(Own::ViewHistory),
                O(Own::ViewSettings),
                O(Own::ViewManual),
                O(Own::ViewEditor),
                Separator,
                // Below it macOS lists the windows that are open.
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
    pub const ALL: [Own; 15] = [
        Own::About,
        Own::CheckUpdates,
        Own::Settings,
        Own::Quit,
        Own::ViewHistory,
        Own::ViewSettings,
        Own::ViewManual,
        Own::ViewEditor,
        Own::Search,
        Own::ActualSize,
        Own::Larger,
        Own::LargerOnEquals,
        Own::Smaller,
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
            Own::ViewEditor => "menu_bar:view_editor",
            Own::Search => "menu_bar:search",
            Own::ActualSize => "menu_bar:actual_size",
            Own::Larger => "menu_bar:larger",
            Own::LargerOnEquals => "menu_bar:larger_on_equals",
            Own::Smaller => "menu_bar:smaller",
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
            Own::ViewEditor => &strings.menu_bar_editor,
            Own::Search => &strings.menu_bar_search,
            Own::ActualSize => &strings.menu_bar_actual_size,
            Own::Larger | Own::LargerOnEquals => &strings.menu_bar_larger,
            Own::Smaller => &strings.menu_bar_smaller,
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
            Own::ViewEditor => Some("Cmd+3"),
            Own::Search => Some("Cmd+F"),
            // By what a key types: AppKit finds it on every keyboard, "="
            // on German's Shift+0 too, and on the number pad, and keeps ⌘0
            // and ⌘= apart there (`danywhere-platform`'s
            // `tests/menu_quit.rs`). "NumpadAdd" is how Tauri writes "+".
            Own::ActualSize => Some("Cmd+0"),
            Own::Larger => Some("Cmd+NumpadAdd"),
            Own::LargerOnEquals => Some("Cmd+="),
            Own::Smaller => Some("Cmd+-"),
            Own::About | Own::CheckUpdates | Own::HelpManual | Own::ReportProblem => None,
        }
    }

    /// Whether it only gives a key to what another entry says already, so
    /// that the menu never shows it (`app_menu::settle` in
    /// `danywhere-platform`).
    pub fn hidden(self) -> bool {
        self == Own::LargerOnEquals
    }

    /// What it asks of the size of the window in front.
    fn zoom(self) -> Option<ZoomStep> {
        match self {
            Own::ActualSize => Some(ZoomStep::Normal),
            Own::Larger | Own::LargerOnEquals => Some(ZoomStep::Larger),
            Own::Smaller => Some(ZoomStep::Smaller),
            _ => None,
        }
    }

    /// The page it asks for, if it asks for one, while `in_front` is the
    /// window in front.
    fn page(self, in_front: Option<AppWindow>) -> Option<AskedPage> {
        match self {
            Own::About => Some(AskedPage::About),
            Own::Settings | Own::ViewSettings => Some(AskedPage::Settings),
            Own::ViewHistory => Some(AskedPage::History),
            Own::ViewManual | Own::HelpManual => Some(AskedPage::Manual),
            Own::ViewEditor => Some(AskedPage::Editor),
            // The window in front hears ⌘F itself, before the menu bar; this
            // is the click, and the key without a window.
            Own::Search => Some(match in_front {
                Some(AppWindow::Settings) => AskedPage::SettingsSearch,
                Some(AppWindow::Manual) => AskedPage::ManualSearch,
                Some(AppWindow::Editor) => AskedPage::EditorSearch,
                Some(AppWindow::Main) | None => AskedPage::HistorySearch,
            }),
            Own::ReportProblem => Some(AskedPage::ReportProblem),
            Own::CheckUpdates
            | Own::Quit
            | Own::ActualSize
            | Own::Larger
            | Own::LargerOnEquals
            | Own::Smaller => None,
        }
    }
}

/// The app as its menu bar asks it: its windows, and what the tray's lines
/// of the same name do.
pub trait App: AppWindows {
    fn look_for_updates(&self);
    /// Changes the size of the window in front; nothing without one.
    fn zoom(&self, step: ZoomStep);
    /// The window of the app's own that is in front, if one is.
    fn in_front(&self) -> Option<AppWindow>;
}

/// Does what the menu item `id` is for; whether it was the menu bar's.
pub fn clicked(app: &impl App, quits: &impl Quits, id: &str) -> bool {
    let Some(own) = Own::ALL.into_iter().find(|own| own.id() == id) else {
        return false;
    };
    match own {
        Own::CheckUpdates => app.look_for_updates(),
        Own::Quit => quit::asked(quits),
        _ => {
            if let Some(step) = own.zoom() {
                app.zoom(step);
            } else if let Some(page) = own.page(app.in_front()) {
                tray_menu::open(app, Opens::At(page));
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
