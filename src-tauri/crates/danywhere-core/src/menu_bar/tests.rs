use super::*;
use crate::app_windows::AppWindow;
use crate::places::AskedPlaces;
use crate::quit::tests::{main, Fake};
use crate::tray_i18n::{get_tray_translations, TRANSLATIONS};
use crate::tray_menu::tests::Asked as Windows;
use std::cell::Cell;
use std::collections::HashSet;

/// `menu` as a person reads it, one entry per line, "-" between groups.
fn read(menu: Menu, locale: &str) -> Vec<String> {
    let strings = get_tray_translations(Some(locale.to_string()));
    menus(true)
        .into_iter()
        .find(|(which, _)| *which == menu)
        .expect("the bar has every menu")
        .1
        .into_iter()
        .filter(|entry| !matches!(entry, Entry::Own(own) if own.hidden()))
        .map(|entry| match entry {
            Entry::Separator => "-".to_string(),
            Entry::System(system) => system.label(&strings).to_string(),
            Entry::Own(own) => match own.key() {
                Some(key) => format!("{} [{key}]", own.label(&strings)),
                None => own.label(&strings).to_string(),
            },
        })
        .collect()
}

#[test]
fn the_app_s_menu_has_the_settings_and_danywhere_s_own_quit() {
    assert_eq!(
        read(Menu::App, "de"),
        [
            "Über DanyWhere",
            "Nach Updates suchen …",
            "-",
            "Einstellungen … [Cmd+,]",
            "-",
            "Dienste",
            "-",
            "DanyWhere ausblenden",
            "Andere ausblenden",
            "Alle einblenden",
            "-",
            "DanyWhere beenden [Cmd+Q]",
        ]
    );
}

#[test]
fn the_view_has_the_search_the_size_and_the_full_screen() {
    assert_eq!(
        read(Menu::View, "de"),
        [
            "Suchen [Cmd+F]",
            "-",
            "Originalgröße [Cmd+0]",
            "Vergrößern [Cmd+NumpadAdd]",
            "Verkleinern [Cmd+-]",
            "-",
            "Vollbild",
        ]
    );
}

/// "+" is on Shift and "=" on many keyboards: ⌘= does the same, by an entry
/// nobody sees.
#[test]
fn larger_is_on_the_key_of_the_equals_sign_too() {
    assert_eq!(Own::LargerOnEquals.key(), Some("Cmd+="));
    let hidden: Vec<Own> = Own::ALL.into_iter().filter(|own| own.hidden()).collect();
    assert_eq!(hidden, [Own::LargerOnEquals]);
    let strings = get_tray_translations(Some("de".into()));
    assert_eq!(
        Own::LargerOnEquals.label(&strings),
        Own::Larger.label(&strings)
    );
}

/// No two entries of the bar are on one key, but the two that lead to the
/// settings.
#[test]
fn no_key_is_taken_twice() {
    let mut keys = HashSet::new();
    for own in Own::ALL {
        if let Some(key) = own.key().filter(|_| own != Own::ViewSettings) {
            assert!(keys.insert(key), "{own:?}: {key}");
        }
    }
}

#[test]
fn the_window_menu_leads_to_each_window_and_edit_and_help_are_the_usual_ones() {
    assert_eq!(
        read(Menu::Edit, "de"),
        [
            "Widerrufen",
            "Wiederholen",
            "-",
            "Ausschneiden",
            "Kopieren",
            "Einsetzen",
            "Alles auswählen",
        ]
    );
    assert_eq!(
        read(Menu::Window, "de"),
        [
            "Minimieren",
            "Zoomen",
            "-",
            "Schließen",
            "-",
            "Verlauf [Cmd+1]",
            "Einstellungen [Cmd+,]",
            "Handbuch [Cmd+2]",
            "Editor [Cmd+3]",
            "-",
            "Alle nach vorne bringen",
        ]
    );
    assert_eq!(
        read(Menu::Help, "en"),
        ["DanyWhere Manual", "Report a Problem…"]
    );
}

#[test]
fn the_menus_stand_in_macos_s_order_named_in_the_app_s_language() {
    let names = |locale: &str| -> Vec<String> {
        let strings = get_tray_translations(Some(locale.to_string()));
        menus(true)
            .iter()
            .map(|(menu, _)| menu.label(&strings).to_string())
            .collect()
    };
    assert_eq!(
        names("de"),
        ["DanyWhere", "Bearbeiten", "Darstellung", "Fenster", "Hilfe"]
    );
    assert_eq!(names("en"), ["DanyWhere", "Edit", "View", "Window", "Help"]);
}

/// Every text is there in every language, none twice in a menu, and none
/// with an "&", which the menu would take out.
#[test]
fn every_language_has_every_text() {
    assert_eq!(TRANSLATIONS.len(), 28);
    for (locale, strings) in TRANSLATIONS.iter() {
        for (menu, entries) in menus(true) {
            assert!(!menu.label(strings).is_empty(), "{locale} {menu:?}");
            let mut seen = HashSet::new();
            for entry in entries {
                let label = match entry {
                    Entry::Separator => continue,
                    Entry::Own(own) if own.hidden() => continue,
                    Entry::System(system) => system.label(strings),
                    Entry::Own(own) => own.label(strings),
                };
                assert!(!label.trim().is_empty(), "{locale} {entry:?}");
                assert!(!label.contains('&'), "{locale} {entry:?}: {label}");
                assert!(seen.insert(label.to_string()), "{locale}: {label} twice");
            }
        }
    }
}

/// Each language sets the ellipsis one way in the whole bar: the sign, never
/// three dots, with a space before it or without.
#[test]
fn every_language_sets_its_ellipsis_one_way() {
    for (locale, strings) in TRANSLATIONS.iter() {
        let spaced = strings.menu_bar_report_problem.ends_with(" …");
        for own in [Own::Settings, Own::CheckUpdates, Own::ReportProblem] {
            let label = own.label(strings);
            assert!(label.ends_with('…'), "{locale}: {label}");
            assert_eq!(label.ends_with(" …"), spaced, "{locale}: {label}");
        }
        for own in Own::ALL {
            assert!(!own.label(strings).contains("..."), "{locale} {own:?}");
        }
    }
}

/// ⇧⌘/, which is ⌘?, is macOS's own key for the Help menu: it takes it from
/// every item of a menu once that menu was open.
#[test]
fn no_entry_is_on_the_key_macos_has_for_the_help_menu() {
    for own in Own::ALL {
        let key = own.key().unwrap_or_default();
        assert!(!key.contains(['/', '?']), "{own:?}: {key}");
    }
}

#[test]
fn without_the_look_for_updates_only_its_line_is_gone() {
    let mut with = menus(true);
    with[0]
        .1
        .retain(|entry| *entry != Entry::Own(Own::CheckUpdates));
    assert_eq!(menus(false), with);
}

/// No separator begins or ends a menu, nor do two meet; every own entry is in
/// the bar once.
#[test]
fn every_menu_is_well_formed() {
    let mut own = Vec::new();
    for (menu, entries) in menus(true) {
        assert_ne!(entries.first(), Some(&Entry::Separator), "{menu:?}");
        assert_ne!(entries.last(), Some(&Entry::Separator), "{menu:?}");
        assert!(!entries
            .windows(2)
            .any(|two| two == [Entry::Separator, Entry::Separator]));
        own.extend(entries.into_iter().filter_map(|entry| match entry {
            Entry::Own(own) => Some(own),
            _ => None,
        }));
    }
    assert_eq!(own.len(), Own::ALL.len());
    assert!(Own::ALL.iter().all(|each| own.contains(each)));
}

#[derive(Default)]
struct Asked {
    windows: Windows,
    updates: Cell<bool>,
    zoomed: Cell<Option<ZoomStep>>,
    in_front: Option<AppWindow>,
}

impl Asked {
    fn did(self) -> Vec<String> {
        let mut did = self.windows.did();
        if self.updates.get() {
            did.push("updates".into());
        }
        if let Some(step) = self.zoomed.get() {
            did.push(format!("zoom {step:?}"));
        }
        did
    }
}

impl crate::places::Windows for Asked {
    fn setup_shows(&self) -> bool {
        self.windows.setup_shows()
    }
    fn shows(&self, window: AppWindow) -> bool {
        self.windows.shows(window)
    }
    fn bring_forward(&self, window: AppWindow) {
        self.windows.bring_forward(window);
    }
    fn tell(&self, window: AppWindow) {
        self.windows.tell(window);
    }
    fn places(&self) -> &AskedPlaces {
        self.windows.places()
    }
}

impl AppWindows for Asked {
    fn bring_back(&self) {
        self.windows.bring_back();
    }
}

impl App for Asked {
    fn look_for_updates(&self) {
        self.updates.set(true);
    }
    fn zoom(&self, step: ZoomStep) {
        self.zoomed.set(Some(step));
    }
    fn in_front(&self) -> Option<AppWindow> {
        self.in_front
    }
}

/// What a click on `own`, no Quit, comes to.
fn asked(own: Own) -> Vec<String> {
    asked_in(None, own)
}

/// What it comes to while `in_front` is the window in front.
fn asked_in(in_front: Option<AppWindow>, own: Own) -> Vec<String> {
    let app = Asked {
        in_front,
        ..Asked::default()
    };
    let quits = Fake::with(vec![main(true, false, true)]);
    assert!(clicked(&app, &quits, own.id()));
    assert!(quits.did().is_empty(), "{own:?} quits nothing");
    app.did()
}

#[test]
fn the_look_for_updates_shows_no_window() {
    assert_eq!(asked(Own::CheckUpdates), ["updates"]);
}

/// The size is the window's in front: none is shown for it.
#[test]
fn the_size_s_entries_show_no_window() {
    for (own, zoomed) in [
        (Own::ActualSize, "zoom Normal"),
        (Own::Larger, "zoom Larger"),
        (Own::LargerOnEquals, "zoom Larger"),
        (Own::Smaller, "zoom Smaller"),
    ] {
        assert_eq!(asked(own), [zoomed], "{own:?}");
    }
}

/// ⌘Q, also with the window closed: the one way of every Quit
/// (`crate::quit`), without showing a window.
#[test]
fn quit_asks_the_window_first_and_shows_none() {
    for window in [main(true, false, true), main(false, false, false)] {
        let app = Asked::default();
        let quits = Fake::with(vec![window]);
        assert!(clicked(&app, &quits, Own::Quit.id()));
        assert_eq!(quits.did(), ["ask windows", "quit after 3s"]);
        assert!(app.did().is_empty());
    }
}

/// Exactly its window comes, also one that was closed: without a tray icon
/// the menu bar stays while every window is.
#[test]
fn an_entry_of_a_page_shows_its_window_with_it() {
    for own in [Own::Settings, Own::ViewSettings] {
        assert_eq!(asked(own), ["front settings"], "{own:?}: as it was left");
    }
    for own in [Own::ViewManual, Own::HelpManual] {
        assert_eq!(asked(own), ["front manual"], "{own:?}: where one read last");
    }
    assert_eq!(asked(Own::ViewEditor), ["front editor"], "as it was left");
    for (own, window, page) in [
        (Own::About, "settings", "About"),
        (Own::ViewHistory, "main", "History"),
        (Own::ReportProblem, "settings", "ReportProblem"),
    ] {
        assert_eq!(
            asked(own),
            [
                format!("tell {window}"),
                format!("front {window}"),
                format!("{window} shows Page({page})"),
            ],
            "{own:?}"
        );
    }
}

/// Where one is, and in History where no window is open.
#[test]
fn search_looks_in_the_window_in_front() {
    for (in_front, window, page) in [
        (None, "main", "HistorySearch"),
        (Some(AppWindow::Main), "main", "HistorySearch"),
        (Some(AppWindow::Settings), "settings", "SettingsSearch"),
        (Some(AppWindow::Manual), "manual", "ManualSearch"),
        (Some(AppWindow::Editor), "editor", "EditorSearch"),
    ] {
        assert_eq!(
            asked_in(in_front, Own::Search),
            [
                format!("tell {window}"),
                format!("front {window}"),
                format!("{window} shows Page({page})"),
            ],
            "{in_front:?}"
        );
    }
    // Every other entry is the same wherever one is.
    for own in Own::ALL {
        if !matches!(own, Own::Search | Own::Quit) {
            assert_eq!(asked_in(Some(AppWindow::Settings), own), asked(own));
        }
    }
}

/// Tauri hands a click in either menu to both handlers.
#[test]
fn the_tray_s_items_are_not_the_menu_bar_s() {
    let app = Asked::default();
    let quits = Fake::with(vec![]);
    for id in [
        "quit",
        "check_updates",
        "settings",
        "open_history",
        "server",
        "cancel",
        "",
    ] {
        assert!(!clicked(&app, &quits, id), "{id}");
    }
    assert!(app.did().is_empty());
    assert!(quits.did().is_empty());
    for own in Own::ALL {
        assert_eq!(tray_menu::opens(own.id()), None, "{own:?}");
    }
}
