//! DanyWhere: what the first setup's names exercise asks of the app
//! (`danywhere_core::first_terms`): whether the dictation's speech model
//! takes the word list here or on the server in use, and whom the word list
//! check would ask, as a dictation with the defaults would find them now.

use std::sync::Arc;

use danywhere_core::first_terms::{self, TermsWay};
use danywhere_core::profile_layers::Scope;
use danywhere_core::settings::AppSettings;
use danywhere_core::sharplight_server::ServerKind;
use danywhere_transcription::model::ModelManager;
use tauri::{AppHandle, Manager};

/// What the setup may promise for terms now ([`first_terms::way`]).
pub fn way_now(app: &AppHandle) -> TermsWay {
    let settings = crate::settings_store::get_settings(app);
    let place = crate::dictation_place::place_now(app, &settings);
    let here = app
        .try_state::<Arc<ModelManager>>()
        .and_then(|models| models.get_model_info(&settings.selected_model))
        .is_some_and(|info| info.supports_vocabulary);
    let recognition =
        first_terms::recognition_takes(place.as_ref(), here, server_takes_prompt(app, &settings));
    let check = crate::app_ports::word_list_check::asks_in(app, &Scope::Defaults);
    first_terms::way(recognition, &check)
}

/// Whether the Sharplight server in use writes the selected model with the
/// word list as its prompt, by its map; `None` for a DanyWhere server,
/// whose runs get their language only, and where the map doesn't say.
pub(crate) fn server_takes_prompt(app: &AppHandle, settings: &AppSettings) -> Option<bool> {
    if settings.server_kind != ServerKind::Sharplight {
        return None;
    }
    let catalog_id = danywhere_core::catalog::catalog_id(&settings.selected_model)?;
    let chosen = crate::chosen_server::ChosenLink::of(app, settings.server_kind)?;
    let map = chosen.link().speech_map()?;
    map.model_of(catalog_id).map(|model| model.takes_prompt)
}
