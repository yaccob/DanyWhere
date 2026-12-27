//! DanyWhere: the app's side of "Insert" while a language model's answer is
//! waited for (`danywhere_core::insert_now`): the overlay's button and the
//! line of the tray's menu, offered in the same moments.

use danywhere_core::insert_now::{Offers, Waiting};
use danywhere_platform::front_before_menu::FrontBeforeMenu;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// The wait of the dictation of recording session `session`.
pub fn waiting(app: &AppHandle, session: u64) -> Arc<Waiting> {
    super::dictation_state(app).insert_now().waiting(AppOffers {
        app: app.clone(),
        session,
    })
}

struct AppOffers {
    app: AppHandle,
    session: u64,
}

impl Offers for AppOffers {
    fn newest(&self) -> bool {
        crate::actions::current_recording_session(&self.app) == self.session
    }

    fn told(&self, offered: bool) {
        if offered {
            if let Some(front) = self.app.try_state::<FrontBeforeMenu>() {
                front.forget();
            }
        }
        if let Err(e) = (crate::app_events::InsertNowOffered { offered }).emit(&self.app) {
            log::warn!("Failed to send InsertNowOffered: {e}");
        }
        // Not here: a click comes on the main thread, which must not wait for
        // what the tray's lines ask of the managers.
        let app = self.app.clone();
        danywhere_core::runtime::spawn_blocking(move || crate::tray::update_tray_menu(&app));
    }

    fn still_offered(&self) {
        if let Some(front) = self.app.try_state::<FrontBeforeMenu>() {
            front.note();
        }
    }
}

/// The overlay's button: the text goes in as it was recognized.
pub fn asked_on_overlay(app: &AppHandle) {
    if !super::dictation_state(app).insert_now().ask() {
        log::info!("Insert came after the language model's answer; nothing to end");
    }
}

/// The line of the tray's menu: the same, once the window the menu took the
/// focus from has it again (`FrontBeforeMenu`).
pub fn asked_in_menu(app: &AppHandle) {
    if let Some(front) = app.try_state::<FrontBeforeMenu>() {
        front.give_back();
    }
    asked_on_overlay(app);
}
