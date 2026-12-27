//! DanyWhere: the app's side of the core's ports, over the `AppHandle` and
//! its managers: what a dictation's start (`dictation_start`) and its end
//! (`dictation_flow`) ask of the app. The core defines the ports; the app
//! layer implements them here, so the core's folders hold no app code
//! (step 1g of the backend rework).

// The dictation under way when the app ends
// (`danywhere_core::dictation_flow::at_exit`).
pub(crate) mod at_exit;
pub(crate) mod cancel;
// The shortcuts of the collected context (`danywhere_core::context_keys`).
pub(crate) mod context_keys;
pub(crate) mod dictation_flow;
pub(crate) mod dictation_start;
// The first setup's names and terms (`danywhere_core::first_terms`).
pub(crate) mod first_terms;
// The answers to DanyWhere's services, which exist on macOS only.
pub(crate) mod held_key;
// "Insert" while a language model's answer is waited for.
pub(crate) mod insert_now;
#[cfg(target_os = "macos")]
pub(crate) mod insert_service;
pub(crate) mod key_hints;
pub(crate) mod key_labels;
pub(crate) mod key_lock;
pub(crate) mod preview_hint;
// The first setup's key test (`danywhere_core::key_test`).
pub(crate) mod key_test;
pub(crate) mod main_window;
pub(crate) mod offered_recording;
pub(crate) mod package_fit;
pub(crate) mod package_replaced;
// DanyWhere as the application in front (`danywhere_core::own_app`).
pub(crate) mod own_app;
// DanyWhere's own keys after a text (`danywhere_core::own_keys`).
pub(crate) mod own_keys;
pub(crate) mod platform;
// What "Report a Problem" fills in (`danywhere_core::problem_report`).
pub(crate) mod problem_report;
// DanyWhere's own Quit (`danywhere_core::quit`).
pub(crate) mod quit;
pub(crate) mod redo;
pub(crate) mod secure_input;
pub(crate) mod settings_reset;
pub(crate) mod shortcut_startup;
pub(crate) mod sign_in;
pub(crate) mod system_languages;
// A new version announced by itself (`danywhere_core::updates::announce`).
pub(crate) mod update_announce;
// Loading and installing updates (`danywhere_core::updates::install`).
pub(crate) mod update_install;
// Closing the window (`danywhere_core::window_close`).
pub(crate) mod window_close;
// macOS: a window comes up on the Space the person is on.
pub(crate) mod window_space;
pub(crate) mod window_zoom;
pub(crate) mod windows;
pub(crate) mod word_list_check;
pub(crate) mod workflow_circle;

use tauri::AppHandle;

/// The app as the core's ports (decision N11 of the backend rework), for
/// the `AppHandle` it holds: [`danywhere_core::events::EventSink`] (`app_events`),
/// [`danywhere_core::surface::Surface`] (`app_surface`),
/// [`danywhere_core::settings_access::SettingsAccess`] (`settings_store`),
/// [`danywhere_core::settings::SettingsFile`] and
/// [`danywhere_transcription::transcription_jobs::JobPostProcessing`]
/// (`app_managers`), [`danywhere_core::notices::NoticeStoreHost`] and with it
/// [`danywhere_core::notice_board::NoticeBoard`], and [`danywhere_core::machinery::Machinery`]
/// (`app_machinery`), [`danywhere_core::own_app::OwnApp`] and
/// [`danywhere_core::app_profiles::FrontmostApp`] (`app_ports::own_app`).
/// The ports can't be implemented on `AppHandle` itself
/// once they live in the core crate: trait and type would both be foreign
/// to the app crate (Rust's orphan rule). Code that holds an `AppHandle`
/// keeps calling the ports' methods it uses on it through the app's
/// extension traits (`app_events::EventSinkExt`, `app_surface::SurfaceExt`),
/// and passes `&AppSide::of(&app)` where a port is asked for.
#[derive(Clone)]
pub struct AppSide(pub AppHandle);

impl AppSide {
    /// The app's side of `app`.
    pub fn of(app: &AppHandle) -> Self {
        Self(app.clone())
    }
}

/// The app's state of the dictation in progress
/// (`danywhere_core::dictation_state`), managed from the start (`lib.rs`).
pub fn dictation_state<R: tauri::Runtime>(
    app: &AppHandle<R>,
) -> tauri::State<'_, danywhere_core::dictation_state::DictationState> {
    use tauri::Manager;
    app.state::<danywhere_core::dictation_state::DictationState>()
}
