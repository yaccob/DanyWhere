use super::*;
use crate::quit::tests::{main, Fake};
use crate::tray_i18n::{get_tray_translations, TRANSLATIONS};
use std::cell::RefCell;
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
fn the_view_leads_to_the_pages_and_the_search() {
    assert_eq!(
        read(Menu::View, "de"),
        [
            "Verlauf [Cmd+1]",
            "Einstellungen [Cmd+,]",
            "Handbuch [Cmd+2]",
            "-",
            "Im Verlauf suchen [Cmd+F]",
            "-",
            "Vollbild",
        ]
    );
}

#[test]
fn edit_window_and_help_are_the_usual_ones() {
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

/// What the app was asked for, and whether its window is on the screen.
#[derive(Default)]
struct Asked(RefCell<Vec<String>>, bool);

impl Asked {
    fn note(&self, what: impl Into<String>) {
        self.0.borrow_mut().push(what.into());
    }
}

impl MainWindow for Asked {
    fn bring_forward(&self) -> bool {
        self.note("front");
        self.1
    }
    fn show_page(&self, page: SettingsPage, window_was_shown: bool) {
        self.note(format!(
            "{page:?}{}",
            if window_was_shown { ", was shown" } else { "" }
        ));
    }
}

impl App for Asked {
    fn look_for_updates(&self) {
        self.note("updates");
    }
}

/// What a click on `own`, no Quit, comes to with the window closed.
fn asked(own: Own) -> Vec<String> {
    asked_where(own, false)
}

fn asked_where(own: Own, window_shown: bool) -> Vec<String> {
    let app = Asked(RefCell::default(), window_shown);
    let quits = Fake::with(vec![main(true, false, true)]);
    assert!(clicked(&app, &quits, own.id()));
    assert!(quits.did().is_empty(), "{own:?} quits nothing");
    app.0.into_inner()
}

#[test]
fn the_look_for_updates_shows_no_window() {
    assert_eq!(asked(Own::CheckUpdates), ["updates"]);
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
        assert!(app.0.into_inner().is_empty());
    }
}

/// The window comes forward first: without a tray icon the menu bar stays
/// while the window is closed.
#[test]
fn an_entry_of_a_page_shows_the_window_with_it() {
    for (own, page) in [
        (Own::About, "About"),
        (Own::Settings, "Settings"),
        (Own::ViewSettings, "Settings"),
        (Own::ViewHistory, "History"),
        (Own::SearchHistory, "HistorySearch"),
        (Own::ViewManual, "Manual"),
        (Own::HelpManual, "Manual"),
        (Own::ReportProblem, "ReportProblem"),
    ] {
        assert_eq!(asked(own), ["front", page], "{own:?}");
        assert_eq!(
            asked_where(own, true),
            ["front".to_string(), format!("{page}, was shown")],
            "{own:?}"
        );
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
    assert!(app.0.into_inner().is_empty());
    assert!(quits.did().is_empty());
    for own in Own::ALL {
        assert_eq!(tray_menu::opens(own.id()), None, "{own:?}");
    }
}
