//! DanyWhere: macOS's menu bar, in place of Tauri's own: the menus of
//! `danywhere_core::menu_bar` as the system gets them, in the app's language,
//! and a click handed back to the core. Windows and Linux have no menu bar;
//! `start` and `follow_language` do nothing there.
//!
//! Tauri's own menu stays where this one can't be built, so ⌘C and ⌘V work in
//! any case.

use danywhere_core::app_windows::AppWindow;
use danywhere_core::menu_bar::{self, Entry, Own, System};
use danywhere_core::places::{AskedPlaces, Windows};
use danywhere_core::tray_i18n::{get_tray_translations, TrayStrings};
use danywhere_core::tray_menu::AppWindows;
use danywhere_core::window_zoom::ZoomStep;
use log::error;
use tauri::menu::{
    IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID, WINDOW_SUBMENU_ID,
};
use tauri::AppHandle;

use crate::app_ports::quit::AppQuits;
use crate::app_ports::windows::OpenWindows;

/// The app as its menu bar asks it.
struct MenuBarApp<'a>(&'a AppHandle);

impl Windows for MenuBarApp<'_> {
    fn setup_shows(&self) -> bool {
        OpenWindows(self.0).setup_shows()
    }

    fn shows(&self, window: AppWindow) -> bool {
        OpenWindows(self.0).shows(window)
    }

    fn bring_forward(&self, window: AppWindow) {
        OpenWindows(self.0).bring_forward(window);
    }

    fn tell(&self, window: AppWindow) {
        OpenWindows(self.0).tell(window);
    }

    fn places(&self) -> &AskedPlaces {
        crate::app_ports::windows::places(self.0)
    }
}

impl AppWindows for MenuBarApp<'_> {
    fn bring_back(&self) {
        OpenWindows(self.0).bring_back();
    }
}

impl menu_bar::App for MenuBarApp<'_> {
    fn look_for_updates(&self) {
        crate::app_ports::update_announce::look_by_hand(self.0);
    }

    fn zoom(&self, step: ZoomStep) {
        crate::app_ports::window_zoom::change_in_front(self.0, step);
    }

    fn in_front(&self) -> Option<AppWindow> {
        crate::app_ports::windows::in_front(self.0).and_then(|label| AppWindow::of(&label))
    }
}

/// Puts the menu bar up and listens for its clicks.
pub(crate) fn start(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    app.on_menu_event(|app, event| {
        menu_bar::clicked(&MenuBarApp(app), &AppQuits(app), event.id.as_ref());
    });
    follow_language(app);
}

/// Puts the menu bar up anew in the app's language as it is now. The main
/// thread does it, one time after the other, so the last change stays.
pub(crate) fn follow_language(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || put_up(&handle)) {
        error!("Failed to dispatch the menu bar to the main thread: {e}");
    }
}

fn put_up(app: &AppHandle) {
    let locale = crate::settings_store::get_settings(app).app_language;
    let strings = get_tray_translations(Some(locale));
    let built = build(app, &strings, !crate::update_checks::looking_locked());
    if let Err(e) = built.and_then(|menu| app.set_menu(menu)) {
        error!("Failed to put up the menu bar: {e}");
    }
    // What Tauri's items can't say themselves.
    danywhere_platform::app_menu::settle();
}

/// The bar as the core has it. The menus "Window" and "Help" carry the ids
/// by which Tauri hands them to macOS as such: it lists the windows in one
/// and puts its search into the other.
fn build(
    app: &AppHandle,
    strings: &TrayStrings,
    check_updates: bool,
) -> tauri::Result<Menu<tauri::Wry>> {
    let bar = Menu::new(app)?;
    for (menu, entries) in menu_bar::menus(check_updates) {
        let label = menu.label(strings);
        let submenu = match menu {
            menu_bar::Menu::Window => Submenu::with_id(app, WINDOW_SUBMENU_ID, label, true)?,
            menu_bar::Menu::Help => Submenu::with_id(app, HELP_SUBMENU_ID, label, true)?,
            _ => Submenu::new(app, label, true)?,
        };
        for entry in entries {
            submenu.append(item(app, strings, entry)?.as_ref())?;
        }
        bar.append(&submenu)?;
    }
    Ok(bar)
}

fn item(
    app: &AppHandle,
    strings: &TrayStrings,
    entry: Entry,
) -> tauri::Result<Box<dyn IsMenuItem<tauri::Wry>>> {
    Ok(match entry {
        Entry::Separator => Box::new(PredefinedMenuItem::separator(app)?),
        Entry::System(system) => Box::new(system_item(app, strings, system)?),
        Entry::Own(own) => Box::new(own_item(app, strings, own)?),
    })
}

fn own_item(
    app: &AppHandle,
    strings: &TrayStrings,
    own: Own,
) -> tauri::Result<MenuItem<tauri::Wry>> {
    MenuItem::with_id(app, own.id(), own.label(strings), true, own.key())
}

fn system_item(
    app: &AppHandle,
    strings: &TrayStrings,
    system: System,
) -> tauri::Result<PredefinedMenuItem<tauri::Wry>> {
    let text = Some(system.label(strings));
    match system {
        System::Services => PredefinedMenuItem::services(app, text),
        System::Hide => PredefinedMenuItem::hide(app, text),
        System::HideOthers => PredefinedMenuItem::hide_others(app, text),
        System::ShowAll => PredefinedMenuItem::show_all(app, text),
        System::Undo => PredefinedMenuItem::undo(app, text),
        System::Redo => PredefinedMenuItem::redo(app, text),
        System::Cut => PredefinedMenuItem::cut(app, text),
        System::Copy => PredefinedMenuItem::copy(app, text),
        System::Paste => PredefinedMenuItem::paste(app, text),
        System::SelectAll => PredefinedMenuItem::select_all(app, text),
        System::FullScreen => PredefinedMenuItem::fullscreen(app, text),
        System::Minimize => PredefinedMenuItem::minimize(app, text),
        System::Zoom => PredefinedMenuItem::maximize(app, text),
        System::Close => PredefinedMenuItem::close_window(app, text),
        System::BringAllToFront => PredefinedMenuItem::bring_all_to_front(app, text),
    }
}
