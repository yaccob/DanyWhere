//! DanyWhere: inserting through an input method of DanyWhere's own on macOS
//! (user's decision, 2026-11-23; ROADMAP "Inserting on macOS: an input method
//! of DanyWhere's own"). Names, link and protocol:
//! `src-tauri/macos/input-method/PROTOCOL.md`.
//!
//! One rule by what the Mac can do: (1) once the user has added the DanyWhere
//! input source, DanyWhere inserts through it, with or without Accessibility,
//! without the clipboard; (2) else, with Accessibility, it pastes with ⌘V;
//! (3) else the text waits for the "Insert Last Dictation" service.
//!
//! Everything else asks the input method through [`InputMethod`], got with
//! [`current`]. The app installs its macOS implementation (`platform`) at
//! startup; until then, in tests, on Windows and Linux, and in builds that
//! carry no input method, [`NotAvailable`] answers: never added, so rule 1
//! never applies and everything stays as before.

#[cfg(any(target_os = "macos", test))]
pub mod app_caches;
#[cfg(target_os = "macos")]
pub mod platform;

use std::sync::{Arc, OnceLock};

#[cfg(any(test, feature = "test-support"))]
pub use crate::insertion::testing;
/// DanyWhere: the port and its values live in the core since the dictation
/// ports were cleaned (`insertion`); kept here so their old paths hold.
pub use crate::insertion::{
    app_to_restart, FieldSelection, InputMethod, InputMethodStatus, NotAvailable,
};
// Named through this module only by the macOS input method and by tests,
// the app's among them.
#[cfg(any(target_os = "macos", test, feature = "test-support"))]
pub use crate::insertion::{InsertFailure, Inserted};

static INSTALLED: OnceLock<Arc<dyn InputMethod>> = OnceLock::new();

/// Makes `input_method` the one [`current`] answers with, once, at startup.
#[cfg(target_os = "macos")]
pub fn install(input_method: Arc<dyn InputMethod>) {
    if INSTALLED.set(input_method).is_err() {
        log::warn!("The input method was installed twice; keeping the first");
    }
}

/// The input method the app installed, else [`NotAvailable`].
pub fn current() -> Arc<dyn InputMethod> {
    INSTALLED
        .get()
        .cloned()
        .unwrap_or_else(|| Arc::new(NotAvailable))
}
