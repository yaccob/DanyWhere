//! DanyWhere: commands of the first setup's names and terms
//! (`danywhere_core::first_terms`).

use std::sync::Arc;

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
/// without one, or where the system hasn't answered within
/// `account_name::READ_LIMIT`. Async, so a read that asks the network
/// never holds the main thread. Never logged.
#[tauri::command]
#[specta::specta]
pub async fn get_account_name_suggestion() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        account_name::suggestion_within(Arc::new(SystemAccount), account_name::READ_LIMIT)
    })
    .await
    .ok()
    .flatten()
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

/// The end of the setup: the word list check as the way chosen last asks
/// for the setup's terms `ours` (`first_terms::settle`).
#[tauri::command]
#[specta::specta]
pub fn settle_first_terms(app: AppHandle, ours: Vec<String>) -> Result<(), String> {
    let way = crate::app_ports::first_terms::way_now(&app);
    danywhere_core::word_lists::change(&AppSide::of(&app), |settings| {
        first_terms::settle(settings, &ours, &way);
        Ok(())
    })
}

/// The `terms` the setup's promise doesn't hold for now
/// (`first_terms::not_found`).
#[tauri::command]
#[specta::specta]
pub fn get_first_terms_not_found(app: AppHandle, terms: Vec<String>) -> Vec<String> {
    first_terms::not_found(&terms, &crate::app_ports::first_terms::way_now(&app))
}
