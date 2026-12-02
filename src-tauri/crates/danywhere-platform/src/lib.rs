//! DanyWhere's platform adapters: inserting a text (the clipboard, key
//! presses, the receipt-sequenced paste, the input method and the "Insert
//! Last Dictation" service on macOS), reading the selection and the window
//! title of the application in front, Accessibility and Secure Input, and
//! what the operating system says about its languages and memory.
//!
//! The backend has three layers: the core (`danywhere-core`), the adapters
//! (this crate among them) and the app. This crate depends on the core and on
//! the operating system's libraries, never on Tauri or the app. What it needs
//! of the app comes through the port [`platform_host::PlatformHost`] (and
//! `secure_input::SecureInputHost`), which the app implements.
//!
//! The app re-exports each module at its old path (`crate::<module>`), so
//! code that has not moved keeps its paths.
//!
//! Test helpers of this crate (fakes, `testing` modules) are compiled with
//! `cfg(any(test, feature = "test-support"))`; the app's tests turn the
//! feature on through their dev-dependency.

pub mod accessibility;
pub mod clipboard;
pub mod input;
pub mod input_method;
pub mod insert_service;
pub mod paste_tx;
pub mod platform_host;
#[cfg(target_os = "linux")]
pub mod primary_selection;
pub mod secure_input;
pub mod selected_text;
pub mod system_languages;
pub mod system_memory;
#[cfg(target_os = "macos")]
pub mod title_query;
pub mod utils;
pub mod webkit_renderer;
pub mod window_capture;

// The core's modules at the paths the moved code names them by
// (`crate::<module>`), as the app names them. These bridges go in phase 4 of
// the backend rework, with the app's.
use danywhere_core::{
    accessibility_choice, app_profiles, append_text, delivery, dictation_context, env_vars, events,
    insertion, overlay_look, profiles, prompt_frame, redaction, settings, settings_access,
    start_keys, text_selection, tray_state,
};
// Named only by the macOS input method and the Secure Input monitor.
#[cfg(target_os = "macos")]
use danywhere_core::{app_paths, runtime};
