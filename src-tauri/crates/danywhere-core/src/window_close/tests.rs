use super::*;
use crate::app_windows::{MAIN, OVERLAY};
use crate::fake_app::FakeApp;
use crate::settings::{self, AppSettings, SettingsFile};
use std::cell::{Cell, RefCell};

const SETTINGS: &str = "settings";

fn window(label: &str, visible: bool, minimized: bool) -> OwnWindow {
    OwnWindow {
        label: label.to_string(),
        visible,
        minimized,
        focused: visible,
    }
}

/// The app with its windows; notes what closing one comes to.
struct Fake {
    windows: Vec<OwnWindow>,
    choice: ShowInDock,
    tray_icon: bool,
    did: RefCell<Vec<String>>,
}

impl Closing for Fake {
    fn hide(&self, label: &str) {
        self.did.borrow_mut().push(format!("hide {label}"));
    }
    fn windows(&self) -> Vec<OwnWindow> {
        self.windows.clone()
    }
    fn show_in_dock(&self) -> ShowInDock {
        self.choice
    }
    fn tray_icon(&self) -> bool {
        self.tray_icon
    }
    fn leave_dock(&self) {
        self.did.borrow_mut().push("leave dock".into());
    }
    fn tell_soon(&self) {
        self.did.borrow_mut().push("tell".into());
    }
}

fn close(label: &str, windows: &[OwnWindow], choice: ShowInDock, tray_icon: bool) -> Vec<String> {
    let app = Fake {
        windows: windows.to_vec(),
        choice,
        tray_icon,
        did: RefCell::default(),
    };
    closed(&app, label);
    app.did.into_inner()
}

use ShowInDock::{Always, WhileWindowOpen};

#[test]
fn out_of_the_box_the_dock_icon_goes_with_the_window() {
    let main = [window(MAIN, true, false)];
    assert_eq!(
        close(MAIN, &main, WhileWindowOpen, true),
        ["hide main", "leave dock", "tell"]
    );
}

#[test]
fn always_in_the_dock_the_icon_stays_and_only_the_window_goes() {
    let main = [window(MAIN, true, false)];
    assert_eq!(close(MAIN, &main, Always, true), ["hide main", "tell"]);
}

#[test]
fn without_a_tray_icon_the_dock_icon_stays_as_the_way_back() {
    let main = [window(MAIN, true, false)];
    for choice in [WhileWindowOpen, Always] {
        assert_eq!(close(MAIN, &main, choice, false), ["hide main", "tell"]);
    }
}

/// The question is whether a window is still open, not which was closed.
#[test]
fn while_another_window_is_open_nothing_but_the_window_goes() {
    for other in [window(SETTINGS, true, false), window(SETTINGS, false, true)] {
        let windows = [window(MAIN, true, false), other];
        assert_eq!(
            close(MAIN, &windows, WhileWindowOpen, true),
            ["hide main"],
            "the other shows or is minimized"
        );
    }
    let windows = [window(MAIN, false, false), window(SETTINGS, true, false)];
    assert_eq!(
        close(SETTINGS, &windows, WhileWindowOpen, true),
        ["hide settings", "leave dock", "tell"],
        "the last one, whichever it is"
    );
}

#[test]
fn the_overlay_is_no_open_window_and_its_end_is_no_close() {
    let windows = [window(MAIN, true, false), window(OVERLAY, true, false)];
    assert_eq!(
        close(MAIN, &windows, WhileWindowOpen, true),
        ["hide main", "leave dock", "tell"]
    );
    let hidden = [window(MAIN, false, false), window(OVERLAY, true, false)];
    assert_eq!(
        close(OVERLAY, &hidden, WhileWindowOpen, true),
        ["hide recording_overlay"]
    );
}

#[test]
fn the_dock_shows_an_open_window_the_choice_always_and_an_app_without_a_tray_icon() {
    for (choice, tray_icon, open, shows) in [
        (WhileWindowOpen, true, true, true),
        (WhileWindowOpen, true, false, false),
        (WhileWindowOpen, false, false, true),
        (Always, true, true, true),
        (Always, true, false, true),
        (Always, false, false, true),
    ] {
        assert_eq!(
            in_dock(choice, tray_icon, open),
            shows,
            "{choice:?}, tray icon {tray_icon}, window open {open}"
        );
    }
}

#[test]
fn a_store_from_before_keeps_the_dock_as_it_was_and_was_told_nothing() {
    let mut store = serde_json::to_value(settings::get_default_settings()).unwrap();
    let map = store.as_object_mut().unwrap();
    assert!(map.remove("show_in_dock").is_some());
    assert!(map.remove("keeps_running_told").is_some());
    let read: AppSettings = serde_json::from_value(store).unwrap();
    assert_eq!(read.show_in_dock, WhileWindowOpen);
    assert!(!read.keeps_running_told);
    for (choice, name) in [(WhileWindowOpen, "while_window_open"), (Always, "always")] {
        assert_eq!(serde_json::to_value(choice).unwrap(), name);
    }
}

/// The app as the hint asks it.
struct Teller {
    app: FakeApp,
    overlay: Cell<bool>,
    busy: Cell<bool>,
    tray: Cell<bool>,
    refused: Cell<bool>,
    said: RefCell<Vec<(&'static str, KeyHint)>>,
}

impl Teller {
    fn new() -> Self {
        Self {
            app: FakeApp::with(&settings::get_default_settings()),
            overlay: Cell::new(true),
            busy: Cell::new(false),
            tray: Cell::new(true),
            refused: Cell::new(false),
            said: RefCell::default(),
        }
    }

    fn close(&self) -> Vec<(&'static str, KeyHint)> {
        let told = tell_keeps_running(self);
        let said = self.said.take();
        assert_eq!(told, !said.is_empty());
        said
    }
}

impl SettingsAccess for Teller {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        self.app.settings_file()
    }
}

impl KeepsRunning for Teller {
    fn overlay_shows(&self) -> bool {
        self.overlay.get()
    }
    fn overlay_busy(&self) -> bool {
        self.busy.get()
    }
    fn tray_icon_shows(&self) -> bool {
        self.tray.get()
    }
    fn say_on_overlay(&self, hint: KeyHint) {
        self.said.borrow_mut().push(("overlay", hint));
    }
    fn notify(&self, hint: KeyHint) -> Result<(), String> {
        if self.refused.get() {
            return Err("no notification server".into());
        }
        self.said.borrow_mut().push(("system", hint));
        Ok(())
    }
}

#[test]
fn the_first_close_says_where_it_runs_on_and_no_later_one() {
    let app = Teller::new();
    assert_eq!(app.close(), [("overlay", KeyHint::KeepsRunningInTray)]);
    assert!(app.app.settings().keeps_running_told);
    assert_eq!(app.close(), []);
    // Nor where the way back changed since.
    app.tray.set(false);
    assert_eq!(app.close(), []);
}

#[test]
fn without_a_tray_icon_it_says_how_the_window_comes_back() {
    let app = Teller::new();
    app.tray.set(false);
    assert_eq!(app.close(), [("overlay", KeyHint::KeepsRunning)]);
    assert_eq!(app.close(), []);
}

/// GNOME's Wayland out of the box: no overlay, no tray.
#[test]
fn with_the_overlay_off_the_system_says_it() {
    let app = Teller::new();
    app.overlay.set(false);
    app.tray.set(false);
    assert_eq!(app.close(), [("system", KeyHint::KeepsRunning)]);
    assert_eq!(app.close(), []);
}

#[test]
fn what_nobody_could_see_is_said_at_the_next_close() {
    let app = Teller::new();
    app.busy.set(true);
    assert_eq!(app.close(), [], "a dictation has the overlay");
    assert!(!app.app.settings().keeps_running_told);
    app.busy.set(false);
    app.overlay.set(false);
    app.refused.set(true);
    assert_eq!(app.close(), [], "the system took no notification");
    assert!(!app.app.settings().keeps_running_told);
    app.overlay.set(true);
    assert_eq!(app.close(), [("overlay", KeyHint::KeepsRunningInTray)]);
}

/// The system's notification says what the overlay says, in the app's
/// language.
#[test]
fn the_sentences_name_where_it_is_quit_or_how_the_window_comes_back() {
    let said = |hint, language| sentence(hint, language).expect("a sentence");
    assert_eq!(
        said(KeyHint::KeepsRunningInTray, "de"),
        "DanyWhere läuft weiter im Tray. Beenden über das Tray-Menü."
    );
    assert_eq!(
        said(KeyHint::KeepsRunning, "en"),
        "DanyWhere keeps running. Start it again to bring the window back."
    );
    assert_eq!(sentence(KeyHint::TooShort, "en"), None);
}
