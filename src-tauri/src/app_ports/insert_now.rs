//! DanyWhere: the app's side of "Insert" while a language model's answer is
//! waited for (`danywhere_core::insert_now`): the overlay's button and the
//! line of the tray's menu, offered in the same moments. Each click names
//! the offer it was made for (`Offer::turn`).

use danywhere_core::insert_now::{under_way, Offer, Offers, Waiting};
use danywhere_platform::front_before_menu::FrontBeforeMenu;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// The wait of the dictation of recording session `session`.
pub fn waiting(app: &AppHandle, session: u64) -> Arc<Waiting> {
    super::dictation_state(app)
        .insert_now()
        .waiting(session, AppOffers { app: app.clone() })
}

struct AppOffers {
    app: AppHandle,
}

impl Offers for AppOffers {
    fn newest(&self) -> u64 {
        crate::actions::current_recording_session(&self.app)
    }

    fn busy(&self) -> bool {
        under_way(crate::app_surface::phase_board(&self.app).now())
    }

    fn told(&self, offer: Offer) {
        let event = crate::app_events::InsertNowOffered {
            offered: offer.stands,
            turn: offer.turn,
        };
        if let Err(e) = event.emit(&self.app) {
            log::warn!("Failed to send InsertNowOffered: {e}");
        }
        if !offer.stands {
            crate::overlay::lent::take_back(&self.app);
        }
        // Not here: a click comes on the main thread, which must not wait for
        // what the tray's lines ask of the managers.
        let app = self.app.clone();
        danywhere_core::runtime::spawn_blocking(move || crate::tray::update_tray_menu(&app));
    }

    fn still_offered(&self, offer: Offer, older: bool) {
        if let Some(front) = self.app.try_state::<FrontBeforeMenu>() {
            front.note();
        }
        if older {
            crate::overlay::lent::lend(&self.app, offer);
        }
    }
}

/// The overlay's button of the offer `turn`: the text goes in as it was
/// recognized.
pub fn asked_on_overlay(app: &AppHandle, turn: u32) {
    if !super::dictation_state(app).insert_now().ask(turn) {
        log::info!("Insert came after its offer ended; nothing to end");
    }
}

/// The line of the tray's menu: the same, once the window the menu took the
/// focus from has it again (`FrontBeforeMenu`).
pub fn asked_in_menu(app: &AppHandle, turn: u32) {
    if let Some(front) = app.try_state::<FrontBeforeMenu>() {
        front.give_back();
    }
    asked_on_overlay(app, turn);
}
