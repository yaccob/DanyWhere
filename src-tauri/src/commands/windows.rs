//! DanyWhere: what a window tells and asks about the app's windows
//! (`app_ports::windows`).

use danywhere_core::places::{AskedPage, AskedPlace, Place};
use danywhere_core::window_zoom::ZoomStep;
use tauri::AppHandle;

/// Opens the window of `page` at it: a window's own keys and the gear in the
/// head of History ask for the same as the menus do.
#[tauri::command]
#[specta::specta]
pub fn open_page(app: AppHandle, page: AskedPage) {
    crate::app_ports::windows::open_page(&app, page);
}

/// Opens the window of `place` at it: what a button in the other window
/// leads to, with what opens there.
#[tauri::command]
#[specta::specta]
pub fn show_place(app: AppHandle, place: Place) {
    crate::app_ports::windows::open_place(&app, place);
}

/// The place the window that asks was asked to show, once: as it hears of it
/// (`PlaceAsked`) and as its page begins.
#[tauri::command]
#[specta::specta]
pub fn take_asked_place(app: AppHandle, window: tauri::WebviewWindow) -> Option<AskedPlace> {
    crate::app_ports::windows::take_place(&app, window.label())
}

/// The main window shows a screen of the first setup, or one that comes
/// once, in its page's place, or none (`places::SetupScreens`).
#[tauri::command]
#[specta::specta]
pub fn note_setup_screens(app: AppHandle, show: bool) {
    crate::app_ports::windows::setup_screens(&app, show);
}

/// The settings window shows `page` now, by its own name for it.
#[tauri::command]
#[specta::specta]
pub fn note_shown_page(app: AppHandle, page: String) {
    crate::app_ports::windows::settings_page(&app, &page);
}

/// The window that asks saved what was typed in it, as a Quit asked it to
/// (`QuitAsked`).
#[tauri::command]
#[specta::specta]
pub fn answer_quit(app: AppHandle, window: tauri::WebviewWindow) {
    danywhere_core::quit::saved(&crate::app_ports::quit::AppQuits(&app), window.label());
}

/// Makes the page of the window `label` one step larger or smaller, or as
/// large as it is out of the box: that window's own key, or its row in the
/// settings. On macOS the menu bar does it.
#[tauri::command(async)]
#[specta::specta]
pub fn zoom_window(app: AppHandle, label: String, step: ZoomStep) -> Result<(), String> {
    crate::app_ports::window_zoom::change(&app, &label, step)
}
