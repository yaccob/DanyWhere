//! DanyWhere: commands of the first setup's names and terms
//! (`danywhere_core::first_terms`).

use crate::app_ports::AppSide;
use danywhere_core::first_terms::{self, TermsWay};
use danywhere_platform::account_name::{self, SystemAccount};
use tauri::AppHandle;

/// What the setup may promise for names and terms now, and whether it
/// asks for them at all.
#[tauri::command]
#[specta::specta]
pub fn get_first_terms_way(app: AppHandle) -> TermsWay {
    crate::app_ports::first_terms::way_now(&app)
}

/// The account's full name as the setup suggests it in grey; `None`
/// without one. Never logged.
#[tauri::command]
#[specta::specta]
pub fn get_account_name_suggestion() -> Option<String> {
    account_name::suggestion(&SystemAccount)
}

/// Puts the setup's `terms` into the defaults' word list in place of
/// `ours`, the terms it put there before; returns those it has there now.
#[tauri::command]
#[specta::specta]
pub fn save_first_terms(
    app: AppHandle,
    ours: Vec<String>,
    terms: Vec<String>,
) -> Result<Vec<String>, String> {
    let way = crate::app_ports::first_terms::way_now(&app);
    danywhere_core::word_lists::change(&AppSide::of(&app), |settings| {
        Ok(first_terms::save(settings, &ours, &terms, &way))
    })
}
